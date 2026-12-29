//! The co-op directory publish: each player's `MpListingBin` on multi's `mp.status` topics.

use std::future::Future;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::{
    Clock, Component, Disconnected, Entity, Fired, GameData, IntoScheduleConfigs, Phase,
    PlayerCard, PlayerIndex, PlayerPhase, PlayerUid, Registrar, Repeat, Resource, TimerSpec, With,
    World, WorldKind, WorldOwner, schedule,
};
use open_shen_feature_match::draft::invite::ActiveInvite;
use open_shen_player_core::basic::is_open;
use open_shen_player_quest::exec::co_op::is_open_to_co_op;
use open_shen_proto::game::MpSettingType;
use open_shen_protobuf::Message;
use open_shen_resources::SceneMpType;
use open_shen_transport::PartitionTopic;
use open_shen_transport::catalogue::multi;
use open_shen_transport::proto::{
    MpListingBin, MpSettingKind, MpStatusVersion, RemoveMpStatusNotify, UpdateMpStatusNotify,
};
use open_shen_types::{Retcode, SceneId, Uid};
#[cfg(feature = "world-play")]
use open_shen_world_play::gallery::{SceneGalleries, any_running};
#[cfg(feature = "world-play")]
use open_shen_world_play::multistage::{MultistageKind, MultistagePlay, SceneMultistagePlays};
#[cfg(feature = "world-play")]
use open_shen_world_play::scene_play;
use open_shen_world_scene::enter::transfer::guard::guard_unlists;
use open_shen_world_scene::enter::{Entering, LeavingWorld, ScenePresence, in_dungeon};
use open_shen_world_scene::events::CrossWorldTransfer;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::{WorldMode, WorldState};
use tokio::sync::oneshot;
use tracing::warn;

use super::ServerCalls;
use crate::coop::judge::{
    MAX_WORLD_PLAYERS, OPEN_STATE_MULTIPLAYER, mp_block_end, mp_mode_available,
};
use crate::login::LoginEpoch;

/// Well inside multi's 180 s listing expiry.
const REFRESH: Duration = Duration::from_secs(60);

static FAILURES: AtomicU32 = AtomicU32::new(0);

/// Runtime only: the listing this player last published.
#[derive(Component)]
struct LastListing(MpListingBin);

/// Runtime only: `NO_ENTER` left the last listing up unrefreshed, so the next pass republishes.
#[derive(Component)]
struct Held;

/// Runtime only: the owner of the world a `LeavingWorld` player is bound for.
#[derive(Component)]
struct LeavingFor(Uid);

/// Runtime only: a rebind reruns the `Login` hooks, which must not start a second refresh.
#[derive(Component)]
struct RefreshTimer;

/// Runtime only: the world's last mp status publish, which the next one waits for.
#[derive(Resource, Default)]
struct LastPublish(Option<oneshot::Receiver<()>>);

/// Runtime only: the session's login epoch and the last status sequence stamped under it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct StatusVersion {
    login_epoch: u64,
    sequence: u64,
}

/// What a listing update leaves on the directory for a player.
#[derive(Debug, PartialEq)]
enum Verdict {
    List(MpListingBin),
    /// `MP_PLAYER_NOT_ENTERABLE`: nothing is sent, so the last listing stays up.
    Hold,
    Unlist,
}

pub(crate) fn register(r: &mut Registrar) {
    r.on_player(PlayerPhase::Login, on_login);
    r.on_event(on_cross_world_transfer);
    r.react(|schedule| {
        schedule.add_systems(publish_changed.in_set(Phase::Player));
    });
}

fn verdict(world: &World, player: Entity) -> Verdict {
    match enterable(world, player) {
        Ok(()) => listing(world, player).map_or(Verdict::Unlist, Verdict::List),
        Err(Retcode::MP_PLAYER_NOT_ENTERABLE) => Verdict::Hold,
        Err(_) => Verdict::Unlist,
    }
}

/// From `PlayerCard`, the owner's guests and blacklist.
fn listing(world: &World, player: Entity) -> Option<MpListingBin> {
    let PlayerUid(uid) = *world.get::<PlayerUid>(player)?;
    let card = &world.get::<PlayerCard>(player)?.0;
    let picture = card.profile_picture.clone().unwrap_or_default();

    Some(MpListingBin {
        uid: uid.0,
        nickname: card.nickname.clone(),
        level: card.player_level,
        world_level: card.world_level,
        head_avatar_id: picture.avatar_id,
        head_costume_id: picture.costume_id,
        head_picture_id: picture.picture_id,
        name_card_id: card.name_card_id,
        signature: card.signature.clone(),
        setting: setting(card.mp_setting_type),
        guests: guests(world, uid),
        blacklist: blacklist(world, player),
        ..MpListingBin::default()
    })
}

/// The player's own blacklist, sorted, empty without the social feature or before its cache fills.
pub(crate) fn blacklist(world: &World, player: Entity) -> Vec<u32> {
    #[cfg(feature = "feature-social")]
    {
        let blocked = open_shen_feature_social::friends::cache::blacklist(world, player);
        let mut uids: Vec<u32> = blocked.into_iter().map(|uid| uid.0).collect();
        uids.sort_unstable();
        uids
    }
    #[cfg(not(feature = "feature-social"))]
    {
        let _ = (world, player);
        Vec::new()
    }
}

/// Checks entry in order, and the transfer awaiter has no fact here.
pub(crate) fn enterable(world: &World, player: Entity) -> Result<(), Retcode> {
    scenes_enterable(world, player)?;
    let scene = play_scene(world, player);
    if scene.is_some_and(|scene| in_multistage(world, scene)) {
        return Err(Retcode::MP_IS_IN_MULTISTAGE);
    }

    if scene.is_some_and(|scene| guard_unlists(world, scene)) {
        return Err(Retcode::MP_IS_NOT_IN_TRANSFER_GUARD);
    }

    my_world_enterable(world, player)
}

/// The current scene, else the destination's, which holds no play until it spawns.
fn play_scene(world: &World, player: Entity) -> Option<Entity> {
    if let Some(presence) = world.get::<ScenePresence>(player) {
        return Some(presence.scene);
    }
    let entering = world.get::<Entering>(player)?;

    scene_entity(world, entering.dest.scene_id)
}

/// Uid 0 is in no team.
#[cfg(feature = "world-play")]
fn in_multistage(world: &World, scene: Entity) -> bool {
    let Some(plays) = world.get::<SceneMultistagePlays>(scene) else {
        return false;
    };
    plays
        .0
        .values()
        .filter_map(|play| world.get::<MultistagePlay>(*play))
        .any(|play| {
            matches!(
                play.kind,
                MultistageKind::HideAndSeek | MultistageKind::CharAmusement
            )
        })
}

#[cfg(not(feature = "world-play"))]
fn in_multistage(_: &World, _: Entity) -> bool {
    false
}

/// A gallery running in any scene of the world.
#[cfg(feature = "world-play")]
fn gallery_running(world: &World) -> bool {
    let Some(mut scenes) = world.try_query_filtered::<Entity, With<SceneGalleries>>() else {
        return false;
    };
    scenes.iter(world).any(|scene| any_running(world, scene))
}

#[cfg(not(feature = "world-play"))]
fn gallery_running(_: &World) -> bool {
    false
}

/// The owner's battles all run on its main world scene.
#[cfg(feature = "world-play")]
fn direct_battle_running(world: &World) -> bool {
    scene_entity(world, SceneId(3))
        .is_some_and(|scene| scene_play::direct_battle_running(world, scene))
}

#[cfg(not(feature = "world-play"))]
fn direct_battle_running(_: &World) -> bool {
    false
}

/// Reads the current and the destination scene.
pub(crate) fn scenes_enterable(world: &World, player: Entity) -> Result<(), Retcode> {
    let scenes = current_scenes(world, player);
    let single = scenes
        .into_iter()
        .flatten()
        .any(|id| mp_type(world, id) == SceneMpType::SinglePlayerSingleMode);
    if single {
        return Err(Retcode::MP_OWNER_IN_SINGLE_SCENE);
    }

    if in_closed_scene(world, player) {
        return Err(Retcode::MP_HOST_SCENE_MP_IS_LOCKED_FIRMAMENT);
    }

    if scenes == [None, None] {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// The scene the player is in, then the one it is bound for.
fn current_scenes(world: &World, player: Entity) -> [Option<SceneId>; 2] {
    let current = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id);
    let dest = world
        .get::<Entering>(player)
        .map(|entering| entering.dest.scene_id);

    [current, dest]
}

fn mp_type(world: &World, scene_id: SceneId) -> SceneMpType {
    let scenes = &world.resource::<GameData>().0.scene().scenes;

    scenes
        .get(scene_id)
        .map_or(SceneMpType::Default, |row| row.mp_type)
}

/// Is the host in, or bound for, a scene its quests haven't opened to co-op?
///
/// Never true for a guest: the host's quests decide for its whole world.
pub(crate) fn in_closed_scene(world: &World, player: Entity) -> bool {
    let owner = world.resource::<WorldState>().owner;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(owner) {
        return false;
    }

    let mut scenes = current_scenes(world, player).into_iter().flatten();

    scenes.any(|id| {
        mp_type(world, id) == SceneMpType::SingleUntilUnlocked
            && !is_open_to_co_op(world, player, id)
    })
}

/// Refuses a player whose own scene is closed to co-op.
pub(crate) fn own_scene_open(world: &World, player: Entity) -> Result<(), Retcode> {
    if in_closed_scene(world, player) {
        return Err(Retcode::MP_SCENE_MP_IS_LOCKED_FIRMAMENT);
    }

    Ok(())
}

/// Whether the own world is enterable.
fn my_world_enterable(world: &World, player: Entity) -> Result<(), Retcode> {
    let owner = *world.resource::<WorldOwner>();
    let owns = world
        .get::<PlayerUid>(player)
        .is_some_and(|uid| uid.0 == owner.uid);
    if owner.kind != WorldKind::Big || !owns {
        return Err(Retcode::FAIL);
    }

    if mp_block_end(world, player).is_some() {
        return Err(Retcode::MP_IS_BLOCK);
    }

    if !is_open(world, player, OPEN_STATE_MULTIPLAYER) {
        return Err(Retcode::MP_OPEN_STATE_FAIL);
    }

    if mp_mode_available(world, player).is_err() {
        return Err(Retcode::MP_MODE_NOT_AVAILABLE);
    }

    let card = world.get::<PlayerCard>(player);
    if card.is_some_and(|card| card.0.mp_setting_type == MpSettingType::NO_ENTER) {
        return Err(Retcode::MP_PLAYER_NOT_ENTERABLE);
    }

    if world.resource::<PlayerIndex>().len() >= MAX_WORLD_PLAYERS {
        return Err(Retcode::MP_WORLD_IS_FULL);
    }

    if world.get::<Disconnected>(player).is_some() {
        return Err(Retcode::MP_PLAYER_DISCONNECTED);
    }

    let bound_for = world.get::<LeavingFor>(player).map(|leaving| leaving.0);
    let leaving = world.get::<LeavingWorld>(player).is_some();
    if leaving && bound_for.is_some_and(|dest| dest != owner.uid) {
        return Err(Retcode::MP_TARGET_ENTERING_OTHER);
    }

    if direct_battle_running(world) {
        return Err(Retcode::MP_ENTER_MAIN_PLAYER_IN_MP_PLAY);
    }

    if world.get::<ActiveInvite>(player).is_some() {
        return Err(Retcode::MP_HAS_ACTIVE_DRAFT);
    }

    let single = world.resource::<WorldState>().mode == WorldMode::Single;
    if single && in_dungeon(world, player) {
        return Err(Retcode::MP_PLAYER_IN_DUNGEON);
    }

    if gallery_running(world) {
        return Err(Retcode::MP_CUR_WORLD_NOT_ENTERABLE);
    }

    Ok(())
}

fn on_cross_world_transfer(world: &mut World, event: &CrossWorldTransfer) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        world
            .entity_mut(player)
            .insert(LeavingFor(event.dest.owner));
    }
}

fn guests(world: &World, owner: Uid) -> Vec<u32> {
    let players = world.resource::<PlayerIndex>().iter();
    players
        .map(|(uid, _)| uid.0)
        .filter(|&uid| uid != owner.0)
        .collect()
}

fn setting(setting: MpSettingType) -> MpSettingKind {
    match setting {
        MpSettingType::ENTER_FREELY => MpSettingKind::FREE,
        MpSettingType::ENTER_AFTER_APPLY => MpSettingKind::ASK,
        _ => MpSettingKind::REFUSE,
    }
}

fn on_login(world: &mut World, player: Entity) {
    world.entity_mut(player).remove::<Disconnected>();

    if let Verdict::List(listing) = verdict(world, player) {
        publish(world, player, listing);
    }

    if world.get::<RefreshTimer>(player).is_some() {
        return;
    }

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: REFRESH,
        repeat: Repeat::Every(REFRESH),
        owner: player,
        callback: refresh,
        payload: 0,
    };

    match schedule(world, spec) {
        Ok(_) => {
            world.entity_mut(player).insert(RefreshTimer);
        }
        Err(error) => warn!("mp status refresh not scheduled: {error}"),
    }
}

/// Only a listable player is refreshed, so a held listing expires.
fn refresh(world: &mut World, fired: Fired) {
    if let Verdict::List(listing) = verdict(world, fired.owner) {
        publish(world, fired.owner, listing);
    }
}

/// The player's session is gone but the player stays held, and a rebind's `Login` hook clears it.
pub(crate) fn on_detach(world: &mut World, uid: Uid) {
    if let Some(player) = world.resource::<PlayerIndex>().get(uid) {
        world.entity_mut(player).insert(Disconnected);
    }
}

/// From the login and a rebind, before their `Login` hooks.
///
/// Only a newer epoch restarts the count.
pub(crate) fn begin_session(world: &mut World, player: Entity, epoch: LoginEpoch) {
    let login_epoch = epoch.get();
    let current = world.get::<StatusVersion>(player).copied();
    if current.is_some_and(|version| version.login_epoch >= login_epoch) {
        return;
    }

    let fresh = StatusVersion { login_epoch, sequence: 0 };
    world.entity_mut(player).insert(fresh);
}

/// 0 before the session began, which multi reads as older than any login.
#[cfg(feature = "feature-gcg")]
pub(super) fn login_epoch(world: &World, player: Entity) -> u64 {
    world
        .get::<StatusVersion>(player)
        .map_or(0, |version| version.login_epoch)
}

/// Multi drops any status or brief of this uid older than the last it saw, so this only counts up.
pub(super) fn next_version(world: &mut World, player: Entity) -> MpStatusVersion {
    let mut version = world
        .get::<StatusVersion>(player)
        .copied()
        .unwrap_or_default();
    version.sequence += 1;
    world.entity_mut(player).insert(version);

    MpStatusVersion {
        login_epoch: version.login_epoch,
        sequence: version.sequence,
        ..MpStatusVersion::default()
    }
}

fn is_listed(world: &World, player: Entity) -> bool {
    world.get::<LastListing>(player).is_some()
}

/// The version a leave unlists `player` at, `None` when unlisted.
///
/// Read before the extract.
pub(crate) fn unlisting(world: &mut World, player: Entity) -> Option<MpStatusVersion> {
    is_listed(world, player).then(|| next_version(world, player))
}

/// Every reason unlists: a transfer's target never lists a guest, nor anyone in a home.
pub(crate) fn on_leave(world: &mut World, uid: Uid, version: MpStatusVersion) {
    remove(world, uid, version);
}

/// Once per react pass: a change goes out at once, and an unlistable player not held is removed.
fn publish_changed(world: &mut World, players: &mut QueryState<Entity, With<PlayerUid>>) {
    let players: Vec<Entity> = players.iter(world).collect();
    for player in players {
        match verdict(world, player) {
            Verdict::List(listing) => publish_changed_listing(world, player, listing),
            Verdict::Hold if is_listed(world, player) => {
                world.entity_mut(player).insert(Held);
            }
            Verdict::Hold => {}
            Verdict::Unlist if world.get::<Held>(player).is_some() => {}
            Verdict::Unlist => unlist(world, player),
        }
    }
}

fn publish_changed_listing(world: &mut World, player: Entity, listing: MpListingBin) {
    let held = world.get::<Held>(player).is_some();
    let last = world.get::<LastListing>(player).map(|last| &last.0);
    if !held && last == Some(&listing) {
        return;
    }

    publish(world, player, listing);
}

fn unlist(world: &mut World, player: Entity) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    if !is_listed(world, player) {
        return;
    }

    world.entity_mut(player).remove::<(LastListing, Held)>();
    let version = next_version(world, player);
    remove(world, uid, version);
}

fn remove(world: &mut World, uid: Uid, version: MpStatusVersion) {
    let removed = RemoveMpStatusNotify {
        uid: uid.0,
        version: Some(version),
        ..RemoveMpStatusNotify::default()
    };
    send(world, uid, &multi::MP_STATUS_REMOVE, removed);
}

fn publish(world: &mut World, player: Entity, listing: MpListingBin) {
    world
        .entity_mut(player)
        .insert(LastListing(listing.clone()))
        .remove::<Held>();

    let uid = Uid(listing.uid);
    let notify = UpdateMpStatusNotify {
        listing: Some(listing),
        version: Some(next_version(world, player)),
        ..UpdateMpStatusNotify::default()
    };
    send(world, uid, &multi::MP_STATUS_UPDATE, notify);
}

/// A world without `ServerCalls` is a test world with no broker, so it publishes nothing.
fn send<M>(world: &mut World, uid: Uid, topic: &'static PartitionTopic<M>, message: M)
where
    M: Message + Send + Sync + 'static,
{
    let Some(calls) = world.get_resource::<ServerCalls>().cloned() else {
        return;
    };

    let (done, finished) = oneshot::channel();
    let mut last = world.get_resource_or_insert_with(LastPublish::default);
    let previous = last.0.replace(finished);

    let sender = calls.clone();
    let publish = async move { sender.publish_region(uid, topic, &message).await };
    calls.spawn_then(in_turn(previous, publish, done), move |_, sent| {
        let Err(error) = sent else {
            return;
        };
        let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
        if count == 1 || count.is_power_of_two() {
            warn!("mp status of {uid} not published ({count} so far): {error}");
        }
    });
}

/// Runs `publish` once the one before it has finished, and `done` drops when this one has.
pub(super) async fn in_turn<T>(
    previous: Option<oneshot::Receiver<()>>,
    publish: impl Future<Output = T>,
    done: oneshot::Sender<()>,
) -> T {
    if let Some(previous) = previous {
        let _ = previous.await;
    }

    let sent = publish.await;
    drop(done);

    sent
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use open_shen_ecs::prelude::{WallClock, fire_due};
    use open_shen_feature_match::draft::invite::{InviteFlow, Stage};
    use open_shen_player_core::basic::open_state;
    use open_shen_proto::game::PlayerLogoutReq;
    use open_shen_transport::tunnel::{CloseReason, OutboundBatch};
    use open_shen_types::UnixMillis;
    use open_shen_world_dungeon::def::DungeonKind;
    use open_shen_world_scene::enter::{
        CrossWorldDest, ScenePresence, TransferDest, TransferReason,
    };
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::world::set_mode;

    use super::*;
    use crate::coop::testing::{self, Coop, GUEST, HOST, into_dungeon, set_mp_setting};
    use crate::runtime::testing::fixture_pack;

    fn react_pass(world: &mut World) {
        let mut players = world.query_filtered::<Entity, With<PlayerUid>>();
        publish_changed(world, &mut players);
    }

    #[test]
    fn an_operator_blocked_owner_is_not_enterable() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let end = u32::try_from(testing::NOW.as_secs()).unwrap() + 60;
        world
            .entity_mut(host)
            .insert(crate::coop::judge::MpBlock(end));

        assert_eq!(enterable(&world, host), Err(Retcode::MP_IS_BLOCK));
    }

    #[test]
    fn a_solo_owner_is_listed_with_its_card() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_FREELY);
        let card = world.get::<PlayerCard>(host).unwrap().0.clone();

        let listed = listing(&world, host).unwrap();
        assert_eq!(listed.uid, HOST.0);
        assert_eq!(listed.nickname, card.nickname);
        assert_eq!(listed.level, card.player_level);
        assert_eq!(listed.world_level, card.world_level);
        assert_eq!(listed.setting, MpSettingKind::FREE);
        assert!(listed.guests.is_empty());
        assert_eq!(listed.host_uid, 0);
    }

    #[test]
    fn the_owner_lists_its_guests_and_a_guest_is_unlisted_whatever_its_setting() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        set_mp_setting(&mut world, GUEST, MpSettingType::NO_ENTER);

        let Verdict::List(hosting) = verdict(&world, host) else {
            panic!("the owner is listed");
        };

        assert_eq!(hosting.guests, [GUEST.0]);
        assert_eq!(hosting.host_uid, 0);
        assert_eq!(enterable(&world, guest), Err(Retcode::FAIL));
        assert_eq!(verdict(&world, guest), Verdict::Unlist);
    }

    fn stamp(login_epoch: u64, sequence: u64) -> MpStatusVersion {
        MpStatusVersion {
            login_epoch,
            sequence,
            ..MpStatusVersion::default()
        }
    }

    fn epoch(epoch: u64) -> LoginEpoch {
        LoginEpoch::new(epoch).unwrap()
    }

    #[test]
    fn each_status_counts_up_within_the_login_epoch() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);

        begin_session(&mut world, host, epoch(7));
        assert_eq!(next_version(&mut world, host), stamp(7, 1));
        assert_eq!(next_version(&mut world, host), stamp(7, 2));
    }

    #[test]
    fn a_new_epoch_restarts_the_count_and_the_same_epoch_keeps_it() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        begin_session(&mut world, host, epoch(7));
        next_version(&mut world, host);
        next_version(&mut world, host);

        begin_session(&mut world, host, epoch(7));
        assert_eq!(next_version(&mut world, host), stamp(7, 3));
        begin_session(&mut world, host, epoch(9));
        assert_eq!(next_version(&mut world, host), stamp(9, 1));
    }

    #[test]
    fn an_older_epoch_keeps_the_newer_epochs_count() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        begin_session(&mut world, host, epoch(9));
        next_version(&mut world, host);

        begin_session(&mut world, host, epoch(7));
        assert_eq!(next_version(&mut world, host), stamp(9, 2));
    }

    #[test]
    fn a_leave_unlists_a_listed_player_after_its_last_publish() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        begin_session(&mut world, host, epoch(7));
        begin_session(&mut world, guest, epoch(8));

        react_pass(&mut world);
        assert_eq!(unlisting(&mut world, host), Some(stamp(7, 2)));
        assert_eq!(unlisting(&mut world, guest), None);
    }

    #[test]
    fn a_disconnected_owner_is_unlisted_until_it_logs_in_again() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        react_pass(&mut world);
        assert!(is_listed(&world, host));

        on_detach(&mut world, HOST);
        assert_eq!(
            enterable(&world, host),
            Err(Retcode::MP_PLAYER_DISCONNECTED)
        );
        react_pass(&mut world);
        assert!(!is_listed(&world, host));

        on_login(&mut world, host);
        assert!(is_listed(&world, host));
    }

    #[test]
    fn no_enter_keeps_a_disconnected_owners_listing_held() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        react_pass(&mut world);
        set_mp_setting(&mut world, HOST, MpSettingType::NO_ENTER);

        on_detach(&mut world, HOST);
        react_pass(&mut world);
        assert_eq!(verdict(&world, host), Verdict::Hold);
        assert!(is_listed(&world, host));
    }

    #[test]
    fn a_changed_listing_replaces_the_last_one() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_AFTER_APPLY);

        react_pass(&mut world);
        let last = &world.get::<LastListing>(host).unwrap().0;
        assert_eq!(last.setting, MpSettingKind::ASK);

        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_FREELY);
        react_pass(&mut world);
        let last = &world.get::<LastListing>(host).unwrap().0;
        assert_eq!(last.setting, MpSettingKind::FREE);
    }

    #[test]
    fn no_enter_holds_the_last_listing_until_the_player_opens_again() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_AFTER_APPLY);
        react_pass(&mut world);

        set_mp_setting(&mut world, HOST, MpSettingType::NO_ENTER);
        react_pass(&mut world);
        assert_eq!(verdict(&world, host), Verdict::Hold);
        let last = &world.get::<LastListing>(host).unwrap().0;
        assert_eq!(last.setting, MpSettingKind::ASK);
        assert!(world.get::<Held>(host).is_some());

        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_AFTER_APPLY);
        react_pass(&mut world);
        assert!(is_listed(&world, host));
        assert!(world.get::<Held>(host).is_none());
    }

    #[test]
    fn a_held_listing_stays_up_when_an_earlier_check_fails_too() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_AFTER_APPLY);
        react_pass(&mut world);
        set_mp_setting(&mut world, HOST, MpSettingType::NO_ENTER);
        react_pass(&mut world);

        testing::close_co_op(&mut world);
        react_pass(&mut world);
        assert_eq!(verdict(&world, host), Verdict::Unlist);
        assert!(is_listed(&world, host));
        assert!(world.get::<Held>(host).is_some());
    }

    #[test]
    fn a_player_logging_in_with_no_enter_is_never_listed() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        set_mp_setting(&mut world, HOST, MpSettingType::NO_ENTER);

        on_login(&mut world, host);
        react_pass(&mut world);
        assert!(!is_listed(&world, host));
    }

    #[test]
    fn a_full_world_unlists_its_host_unless_no_enter_holds_it_first() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        for uid in [GUEST, Uid(GUEST.0 + 1)] {
            testing::player(&mut world, &registry, uid, SceneKind::BigWorld);
        }

        assert_eq!(enterable(&world, host), Ok(()));

        testing::player(&mut world, &registry, Uid(GUEST.0 + 2), SceneKind::BigWorld);
        assert_eq!(enterable(&world, host), Err(Retcode::MP_WORLD_IS_FULL));
        set_mp_setting(&mut world, HOST, MpSettingType::NO_ENTER);
        assert_eq!(verdict(&world, host), Verdict::Hold);
    }

    #[test]
    fn a_player_in_a_single_player_scene_is_unlisted() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let mp_type = SceneMpType::SinglePlayerSingleMode;

        testing::into_scene(&mut world, host, testing::SINGLE_PLAYER_ROOM, mp_type);
        let single = Err(Retcode::MP_OWNER_IN_SINGLE_SCENE);
        assert_eq!(enterable(&world, host), single);
        set_mp_setting(&mut world, HOST, MpSettingType::NO_ENTER);
        assert_eq!(verdict(&world, host), Verdict::Unlist);
    }

    #[test]
    fn a_player_in_a_scene_closed_to_co_op_is_unlisted_until_a_quest_opens_it() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        testing::into_firmament(&mut world, host);

        let closed = enterable(&world, host);
        testing::open_firmament(&mut world, host);

        assert_eq!(closed, Err(Retcode::MP_HOST_SCENE_MP_IS_LOCKED_FIRMAMENT));
        assert_eq!(enterable(&world, host), Ok(()));
    }

    #[test]
    fn a_player_in_no_scene_is_unlisted() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);

        world.entity_mut(host).remove::<ScenePresence>();
        assert_eq!(enterable(&world, host), Err(Retcode::FAIL));
    }

    #[test]
    fn an_owner_with_a_draft_invite_out_is_unlisted_until_it_settles() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let invite = ActiveInvite {
            id: 1001,
            stage: Stage::Invite,
            flow: InviteFlow::new(HOST, [GUEST], testing::NOW),
        };

        world.entity_mut(host).insert(invite);
        assert_eq!(enterable(&world, host), Err(Retcode::MP_HAS_ACTIVE_DRAFT));
        world.entity_mut(host).remove::<ActiveInvite>();
        assert_eq!(enterable(&world, host), Ok(()));
    }

    #[test]
    fn an_owner_whose_scene_runs_a_transfer_guard_is_unlisted_before_its_draft_counts() {
        use open_shen_world_scene::enter::transfer::guard::{GuardParam, start_guard, stop_guard};

        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let scene = scene_entity(&world, SceneId(3)).unwrap();
        let invite = ActiveInvite {
            id: 1001,
            stage: Stage::Invite,
            flow: InviteFlow::new(HOST, [GUEST], testing::NOW),
        };

        world.entity_mut(host).insert(invite);
        let param = GuardParam {
            points: [(HOST, Default::default())].into(),
            ..GuardParam::default()
        };

        start_guard(&mut world, scene, param).unwrap();
        let guarded = enterable(&world, host);
        stop_guard(&mut world, scene);

        assert_eq!(guarded, Err(Retcode::MP_IS_NOT_IN_TRANSFER_GUARD));
        assert_eq!(enterable(&world, host), Err(Retcode::MP_HAS_ACTIVE_DRAFT));
    }

    #[cfg(feature = "world-play")]
    #[test]
    fn an_owner_running_a_direct_scene_play_battle_is_unlisted_before_its_draft_counts() {
        use open_shen_resources::{DungeonTables, MpPlayGroupRow, Table};
        use open_shen_world_play::scene_play::{BattleKind, ScenePlayRef, enable, interrupt};

        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let entry = MpPlayGroupRow {
            entry_id: 2,
            play_id: 2,
            center_pos_list: vec![0.0, 0.0, 0.0],
            ..MpPlayGroupRow::default()
        };

        let mut pack = fixture_pack();
        pack.set_dungeon(DungeonTables {
            mp_play_groups: Table::from_rows("groups", vec![entry]).unwrap(),
            ..DungeonTables::default()
        });

        world.resource_mut::<GameData>().0 = Arc::new(pack);
        let play = ScenePlayRef { play_id: 2, play_type: 2, entry_id: 2 };
        let scene = scene_entity(&world, SceneId(3)).unwrap();
        let invite = ActiveInvite {
            id: 1001,
            stage: Stage::Invite,
            flow: InviteFlow::new(HOST, [GUEST], testing::NOW),
        };

        world.entity_mut(host).insert(invite);

        enable(&mut world, scene, play, BattleKind::Direct).unwrap();
        let running = enterable(&world, host);
        interrupt(&mut world, scene, 2).unwrap();

        assert_eq!(running, Err(Retcode::MP_ENTER_MAIN_PLAYER_IN_MP_PLAY));
        assert_eq!(enterable(&world, host), Err(Retcode::MP_HAS_ACTIVE_DRAFT));
    }

    /// The host starting a move into `kind` of `owner`, as world-scene's `other_world` does.
    fn leave_for(world: &mut World, host: Entity, kind: WorldKind, owner: Uid) {
        world.entity_mut(host).insert(LeavingWorld);
        let event = CrossWorldTransfer {
            uid: HOST,
            dest: CrossWorldDest { kind, owner, dest: TransferDest::Resume },
            reason: TransferReason::TransPoint,
        };
        on_cross_world_transfer(world, &event);
    }

    #[test]
    fn an_owner_leaving_for_another_world_is_unlisted() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);

        leave_for(&mut world, host, WorldKind::Big, GUEST);
        let entering = Err(Retcode::MP_TARGET_ENTERING_OTHER);
        assert_eq!(enterable(&world, host), entering);
    }

    #[test]
    fn an_owner_leaving_for_its_own_home_stays_listed() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);

        leave_for(&mut world, host, WorldKind::Home, HOST);
        assert_eq!(enterable(&world, host), Ok(()));
    }

    #[test]
    fn co_op_unavailable_unlists_a_player_before_its_dungeon_counts() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);

        into_dungeon(&mut world, host, DungeonKind::Plot);
        let unavailable = Err(Retcode::MP_MODE_NOT_AVAILABLE);
        assert_eq!(enterable(&world, host), unavailable);
    }

    fn stand_in(world: &mut World, player: Entity, kind: SceneKind) {
        world.get_mut::<ScenePresence>(player).unwrap().kind = kind;
    }

    #[test]
    fn a_host_alone_in_a_dungeon_is_unlisted_until_it_leaves() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        react_pass(&mut world);
        assert!(is_listed(&world, host));

        stand_in(&mut world, host, SceneKind::Dungeon);
        react_pass(&mut world);
        assert!(!is_listed(&world, host));

        stand_in(&mut world, host, SceneKind::BigWorld);
        react_pass(&mut world);
        assert!(is_listed(&world, host));
    }

    #[test]
    fn a_dungeon_in_co_op_keeps_the_listing() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        set_mode(&mut world, WorldMode::Multi);

        stand_in(&mut world, host, SceneKind::Dungeon);
        react_pass(&mut world);
        assert!(is_listed(&world, host));
    }

    #[test]
    fn a_player_without_co_op_unlocked_is_unlisted_until_it_unlocks() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        react_pass(&mut world);
        assert!(is_listed(&world, host));

        testing::close_co_op(&mut world);
        react_pass(&mut world);
        assert!(!is_listed(&world, host));

        open_state::set(&mut world, host, OPEN_STATE_MULTIPLAYER, 1);
        react_pass(&mut world);
        assert!(is_listed(&world, host));
    }

    /// Timers fired one refresh after `logins` logins of a host alone in its world.
    fn fired_a_refresh_after(logins: usize) -> u32 {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        for _ in 0..logins {
            on_login(&mut world, host);
        }

        let refresh = u64::try_from(REFRESH.as_millis()).unwrap();
        let later = UnixMillis(testing::NOW.0 + refresh);
        world.resource_mut::<WallClock>().set(later);

        fire_due(&mut world, &mut |_| {})
    }

    #[test]
    fn a_second_login_keeps_the_one_refresh_timer() {
        assert_eq!(fired_a_refresh_after(2), fired_a_refresh_after(1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_publish_waits_for_the_one_before_it() {
        let order = Arc::new(Mutex::new(Vec::new()));
        let record = |step: u32, delay: Duration| {
            let order = order.clone();
            async move {
                tokio::time::sleep(delay).await;
                order.lock().unwrap().push(step);
            }
        };

        let (first_done, first_finished) = oneshot::channel();
        let (second_done, _) = oneshot::channel();

        let second = in_turn(Some(first_finished), record(2, Duration::ZERO), second_done);
        let second = tokio::spawn(second);
        let first = in_turn(None, record(1, Duration::from_millis(50)), first_done);
        let first = tokio::spawn(first);
        first.await.unwrap();
        second.await.unwrap();

        assert_eq!(*order.lock().unwrap(), [1, 2]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_logout_takes_the_player_off_the_directory() {
        let coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        let mut removals = coop.harness.mp_removals().await;

        let logout = PlayerLogoutReq::default().into();
        coop.harness.gate.send_packet(7, logout, 10);
        let (uid, version) = removals.next_stamped().await;
        assert_eq!((uid, version.login_epoch), (HOST.0, 7));
        assert!(
            version.sequence > 1,
            "the removal comes after the login's publish"
        );
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_host_disconnect_takes_it_off_the_directory_before_the_hold_ends() {
        let coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        let mut removals = coop.harness.mp_removals().await;

        let mut batch = OutboundBatch::default();
        batch.session_close(coop.harness.gate.key(7).session, CloseReason::ClientClose);
        coop.harness.gate.tx.send(batch).unwrap();
        assert_eq!(removals.next().await, HOST.0);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_host_entering_a_dungeon_alone_leaves_the_directory() {
        let coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        let mut removals = coop.harness.mp_removals().await;

        let entering = coop.on(HOST, |world| {
            let host = world.resource::<PlayerIndex>().get(HOST).unwrap();
            stand_in(world, host, SceneKind::Dungeon);
        });

        entering.await;
        assert_eq!(removals.next().await, HOST.0);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_guest_moving_to_the_host_leaves_the_directory() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        coop.mp_setting(GUEST, MpSettingType::ENTER_FREELY).await;
        let mut removals = coop.harness.mp_removals().await;

        coop.join().await;
        assert_eq!(removals.next().await, GUEST.0);
        removals.none().await;
        coop.shutdown().await;
    }
}
