//! Admission: which world and role a login with a transfer target enters, and the arrival there.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::{
    Entity, Fired, PlayerCard, PlayerIndex, PlayerUid, Recipient, Registrar, Resource, WallClock,
    World, WorldKind, WorldRole, emit, send,
};
use open_shen_proto::game::PlayerPreEnterMpNotify;
use open_shen_proto::game::player_pre_enter_mp_notify::State;
use open_shen_types::{Retcode, SceneId, Uid, UnixMillis};
use open_shen_world_scene::enter::{
    Arrival, ArrivalFrom, Destination, EnterState, Entering, Origin, ScenePresence, TransferDest,
    TransferReason, jump_in_place,
};
use open_shen_world_scene::events::{SceneEnterDone, TransferFinished};
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::movement::location::{PlayerLocation, SavedPresence};
use open_shen_world_scene::scene::{SceneRoot, scene_entity};
use open_shen_world_scene::team::Unentered;
use open_shen_world_scene::world::{
    WorldMode, WorldState, notify_mp_mode, notify_world_players, set_mode,
};
use tracing::{debug, warn};

use super::apply::after;
use super::chat::{Hint, hint};
use super::judge::{MAX_WORLD_PLAYERS, host_takes_guests};
use super::{CoopTimes, PlayerJoinedWorld, Target};
use crate::multi::mp::in_closed_scene;
use crate::runtime::{RuntimeEnv, WorldHandle, WorldKey, defer};
use crate::save::{LeaveReason, leave_world};

/// A slot nobody entered is erased this long after its pre-enter.
const SLOT_TTL: Duration = Duration::from_secs(300);

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.resource_mut::<InfoHooks>().joined.push(entered);
    });
    r.on_event(deliver_lines::<SceneEnterDone>);
    r.on_event(deliver_lines::<TransferFinished>);
}

/// The guests allowed to enter, plus the arrivals `host_admits` let in.
#[derive(Resource, Debug, Default)]
pub struct AllowedGuests {
    allowed: BTreeMap<Uid, UnixMillis>,
    arriving: BTreeMap<Uid, UnixMillis>,
}

impl AllowedGuests {
    /// Valid while `now` is before `until`.
    pub fn allow(&mut self, uid: Uid, until: UnixMillis) {
        self.allowed.insert(uid, until);
    }

    /// Valid allowances plus arrivals not in yet.
    pub fn reserved(&self, now: UnixMillis) -> usize {
        let allowed = self.allowed.values().filter(|until| now < **until).count();
        allowed + self.arriving(now)
    }

    pub fn arriving(&self, now: UnixMillis) -> usize {
        self.arriving.values().filter(|until| now < **until).count()
    }

    /// Turns `uid`'s valid allowance into an arrival until `until`, or false without one.
    pub fn reserve(&mut self, uid: Uid, now: UnixMillis, until: UnixMillis) -> bool {
        self.allowed.retain(|_, allowed| now < *allowed);
        if self.allowed.remove(&uid).is_none() {
            return false;
        }

        self.arriving.insert(uid, until);

        true
    }

    /// Uids with a valid allowance or an arrival not in yet, as a home visitor's admission counts.
    #[cfg_attr(
        not(all(feature = "world-home", feature = "feature-home")),
        expect(dead_code)
    )]
    pub fn uids(&self, now: UnixMillis) -> BTreeSet<Uid> {
        let allowed = self.allowed.iter().chain(&self.arriving);
        let valid = allowed.filter(|(_, until)| now < **until);

        valid.map(|(uid, _)| *uid).collect()
    }

    fn has_allowance(&self, uid: Uid, now: UnixMillis) -> bool {
        self.allowed.get(&uid).is_some_and(|until| now < *until)
    }
}

/// A guest `arrived` announced and no world enter took yet.
#[derive(Debug)]
struct Slot {
    nickname: String,
    until: UnixMillis,
    /// The timer ran while the guest was still here, so its leave ends the slot.
    timed_out: bool,
}

/// An unentered guest's slot outlives its leave until the timer.
#[derive(Resource, Debug, Default)]
struct PreEntered(BTreeMap<Uid, Slot>);

/// Whether a guest is still pre-entered, and a timed-out slot no longer counts.
pub(crate) fn has_pre_entered(world: &World) -> bool {
    world
        .get_resource::<PreEntered>()
        .is_some_and(|pre_entered| pre_entered.0.values().any(|slot| !slot.timed_out))
}

/// Takes `guest`'s slot at its world enter, or false without one or once it timed out.
fn take_slot(world: &mut World, guest: Uid) -> bool {
    let Some(mut pre_entered) = world.get_resource_mut::<PreEntered>() else {
        return false;
    };

    let open = pre_entered
        .0
        .get(&guest)
        .is_some_and(|slot| !slot.timed_out);
    if open {
        pre_entered.0.remove(&guest);
    }

    open
}

/// Whether `guest` left without a world enter.
///
/// Ends a slot whose timer already ran.
pub(super) fn left_unentered(world: &mut World, guest: Uid) -> bool {
    let Some(mut pre_entered) = world.get_resource_mut::<PreEntered>() else {
        return false;
    };

    let Some(slot) = pre_entered.0.get(&guest) else {
        return false;
    };

    if slot.timed_out {
        pre_entered.0.remove(&guest);
    }

    true
}

/// The slot times out, and a guest still here is sent home.
fn slot_expired(world: &mut World, fired: Fired) {
    let Ok(guest) = u32::try_from(fired.payload).map(Uid) else {
        return;
    };

    let now = world.resource::<WallClock>().now();
    let here = world.resource::<PlayerIndex>().get(guest).is_some();
    let Some(nickname) = expire(world, guest, now, here) else {
        return;
    };

    let others = Recipient::World { except: Some(guest) };
    send(world, others, pre_enter(guest, nickname, State::TIMEOUT));
    if here {
        debug!("{guest} never entered the world within its slot, sent home");
        let home = LeaveReason::Transfer(Target::Player(guest));
        defer(world, move |cx| leave_world(cx, guest, home));
    }
}

/// The nickname of `guest`'s due slot, which ends now, or at the leave of a guest still here.
fn expire(world: &mut World, guest: Uid, now: UnixMillis, here: bool) -> Option<String> {
    let mut pre_entered = world.get_resource_mut::<PreEntered>()?;
    let slot = pre_entered.0.get_mut(&guest)?;
    if slot.timed_out || now < slot.until {
        return None;
    }

    let nickname = slot.nickname.clone();
    if here {
        slot.timed_out = true;
    } else {
        pre_entered.0.remove(&guest);
    }

    Some(nickname)
}

/// Enter lines owed as (guest, recipient), held while either is still entering.
#[derive(Resource, Debug, Default)]
struct OwedLines(BTreeSet<(Uid, Uid)>);

/// The others' enter lines, sent once the guest's avatar is in their view.
fn deliver_lines<E>(world: &mut World, _: &E) {
    let Some(mut owed) = world.remove_resource::<OwedLines>() else {
        return;
    };

    owed.0.retain(|&(guest, to)| {
        let index = world.resource::<PlayerIndex>();
        let (Some(from), Some(player)) = (index.get(guest), index.get(to)) else {
            return false;
        };
        // 7.2 drops the line's toast while the recipient's loading screen is up.
        if mid_entry(world, from) || world.get::<Entering>(player).is_some() {
            return true;
        }

        let line = hint(world, guest, Hint::EnterWorld);
        send(world, Recipient::Player(to), line);
        false
    });

    world.insert_resource(owed);
}

fn mid_entry(world: &World, player: Entity) -> bool {
    world
        .get::<Entering>(player)
        .is_some_and(|entering| entering.state != EnterState::Done)
}

pub(crate) enum Admission {
    /// `arrival` is what the login hands to world-scene's `begin_arrival`.
    Join {
        world: WorldHandle,
        role: WorldRole,
        arrival: Arrival,
    },
    /// The player's own world.
    ///
    /// The login sends `JoinPlayerFailNotify` with `retcode`.
    Fallback {
        world: WorldHandle,
        retcode: Retcode,
    },
}

/// Match joins, kicks and a host leaving do not raise their variants yet.
#[cfg_attr(not(test), expect(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoopReason {
    Apply,
    MatchJoin,
    Back,
    Kicked,
    HostLeft,
    EnterHome,
    CrossWorld,
}

/// Picks the world for a login with a transfer target, starting the own world on a fallback.
pub(crate) async fn admit(env: &RuntimeEnv, uid: Uid, target: Target) -> Admission {
    let own = || env.directory.get_or_start(big(uid), env);
    let fallback = |retcode| Admission::Fallback { world: own(), retcode };
    let host = match target {
        Target::Player(host) if host == uid => {
            let reason = coop_reason(CoopReason::Back, None);
            return join_own(own(), reason, ArrivalFrom::Elsewhere);
        }
        Target::Own(back) => {
            let reason = coop_reason(CoopReason::CrossWorld, Some(back.reason));
            return join_own(own(), reason, back.from);
        }
        Target::Player(host) => host,
        Target::Home(owner) => return admit_home(env, uid, owner, fallback).await,
    };

    let Some(world) = env.directory.get(big(host)) else {
        return fallback(Retcode::MP_OWNER_NOT_ENTER);
    };

    match world.run(move |cx| host_admits(cx.world, uid)).await {
        Ok(Ok(arrival)) => Admission::Join { world, role: WorldRole::Guest, arrival },
        Ok(Err(retcode)) => fallback(retcode),
        Err(error) => {
            debug!("{uid} could not reach the world of {host}: {error}");
            fallback(Retcode::MP_OWNER_NOT_ENTER)
        }
    }
}

fn join_own(world: WorldHandle, reason: TransferReason, from: ArrivalFrom) -> Admission {
    let arrival = Arrival { dest: TransferDest::Resume, reason, from };
    Admission::Join { world, role: WorldRole::Owner, arrival }
}

#[cfg(all(feature = "world-home", feature = "feature-home"))]
async fn admit_home(
    env: &RuntimeEnv,
    uid: Uid,
    owner: Uid,
    fallback: impl FnOnce(Retcode) -> Admission,
) -> Admission {
    match super::home::entry::admit_home(env, uid, owner).await {
        Ok((world, arrival)) => Admission::Join { world, role: WorldRole::Guest, arrival },
        Err(retcode) => fallback(retcode),
    }
}

#[cfg(not(all(feature = "world-home", feature = "feature-home")))]
async fn admit_home(
    _: &RuntimeEnv,
    uid: Uid,
    owner: Uid,
    fallback: impl FnOnce(Retcode) -> Admission,
) -> Admission {
    warn!("{uid} was sent to the home of {owner}, which this build cannot host");
    fallback(Retcode::FAIL)
}

/// On the host's world: consumes the guest's allowance and holds its slot in one step.
pub(crate) fn host_admits(world: &mut World, guest: Uid) -> Result<Arrival, Retcode> {
    let now = world.resource::<WallClock>().now();
    let host = world.resource::<WorldState>().owner;
    let Some(player) = world.resource::<PlayerIndex>().get(host) else {
        return Err(Retcode::MP_OWNER_NOT_ENTER);
    };

    host_takes_guests(world, player)?;

    let dest = match char_amusement_dest(world, player, guest) {
        Some(dest) => dest?,
        None => join_dest(world, player).ok_or(Retcode::FAIL)?,
    };

    let allowed = world.get_resource_or_init::<AllowedGuests>();
    if !allowed.has_allowance(guest, now) {
        return Err(Retcode::MP_PLAYER_NOT_ALLOW_ENTER);
    }

    let players = world.resource::<PlayerIndex>().len();
    if players + world.resource::<AllowedGuests>().arriving(now) >= MAX_WORLD_PLAYERS {
        return Err(Retcode::MP_WORLD_IS_FULL);
    }

    let ttl = world
        .get_resource::<CoopTimes>()
        .copied()
        .unwrap_or_default();
    let until = now.saturating_add(ttl.enter_ttl);
    world
        .resource_mut::<AllowedGuests>()
        .reserve(guest, now, until);

    Ok(Arrival {
        dest,
        reason: coop_reason(CoopReason::Apply, None),
        from: ArrivalFrom::Elsewhere,
    })
}

/// A guest's relogin re-enters its unfinished entry, where it stands, else the host's join.
pub(crate) fn rejoin(world: &mut World, player: Entity) -> Option<Arrival> {
    let owner = world.get_resource::<WorldState>()?.owner;
    if world.get::<PlayerUid>(player)?.0 == owner {
        return None;
    }

    if let Some(entering) = world.get::<Entering>(player).copied() {
        // `begin_arrival` refuses a player mid-entry, so the relogin's arrival replaces it.
        world.entity_mut(player).remove::<Entering>();
        return Some(Arrival {
            dest: dest_of(entering.dest),
            reason: entering.reason,
            from: ArrivalFrom::Relogin,
        });
    }

    if let Some(presence) = world.get::<ScenePresence>(player).copied() {
        let location = world.get::<PlayerLocation>(player).copied();
        let location = location.unwrap_or_default();
        let dest = TransferDest::Pos {
            scene_id: presence.scene_id,
            pos: location.last_valid_pos,
            rot: Some(location.last_valid_rot),
        };

        return Some(Arrival {
            dest,
            reason: TransferReason::Login,
            from: ArrivalFrom::Relogin,
        });
    }

    let host = world.resource::<PlayerIndex>().get(owner)?;
    if in_closed_scene(world, host) {
        return None;
    }

    let guest = world.get::<PlayerUid>(player)?.0;
    let dest = match char_amusement_dest(world, host, guest) {
        Some(dest) => dest.ok()?,
        None => join_dest(world, host)?,
    };

    Some(Arrival {
        dest,
        reason: coop_reason(CoopReason::Apply, None),
        from: ArrivalFrom::Relogin,
    })
}

fn dest_of(dest: Destination) -> TransferDest {
    match dest.dungeon {
        Some(dungeon_id) => TransferDest::Dungeon {
            scene_id: dest.scene_id,
            dungeon_id,
            at: Some((dest.pos, dest.rot)),
        },
        None => TransferDest::Pos {
            scene_id: dest.scene_id,
            pos: dest.pos,
            rot: Some(dest.rot),
        },
    }
}

/// A char amusement dungeon's team joins inside it, nobody else joins.
#[cfg(feature = "world-play")]
fn char_amusement_dest(
    world: &World,
    host: Entity,
    guest: Uid,
) -> Option<Result<TransferDest, Retcode>> {
    use open_shen_world_dungeon::DungeonScene;
    use open_shen_world_play::multistage::char_amusement::CharAmusementContext;

    let (scene, scene_id) = match world.get::<Entering>(host) {
        Some(entering) => (
            scene_entity(world, entering.dest.scene_id)?,
            entering.dest.scene_id,
        ),
        None => {
            let presence = world.get::<ScenePresence>(host)?;
            (presence.scene, presence.scene_id)
        }
    };

    let dungeon = world.get::<DungeonScene>(scene)?;
    let context = world.get::<CharAmusementContext>(scene)?;
    if !context.slots.contains_key(&guest) {
        return Some(Err(Retcode::MP_CUR_WORLD_NOT_ENTERABLE));
    }

    Some(Ok(TransferDest::Dungeon {
        scene_id,
        dungeon_id: dungeon.def.id,
        at: None,
    }))
}

#[cfg(not(feature = "world-play"))]
fn char_amusement_dest(_: &World, _: Entity, _: Uid) -> Option<Result<TransferDest, Retcode>> {
    None
}

/// The host's destination, else its scene, and no other dungeon is joined.
fn join_dest(world: &World, host: Entity) -> Option<TransferDest> {
    let entering = world.get::<Entering>(host).copied();
    if let Some(dest) = entering.map(|entering| entering.dest)
        && dest.kind != SceneKind::Dungeon
    {
        return Some(TransferDest::Pos {
            scene_id: dest.scene_id,
            pos: dest.pos,
            rot: Some(dest.rot),
        });
    }

    let location = world.get::<PlayerLocation>(host).copied();
    let location = location.unwrap_or_default();

    match standing_in(world, host) {
        Some((scene_id, kind)) if kind != SceneKind::Dungeon => Some(TransferDest::Pos {
            scene_id,
            pos: location.pos,
            rot: Some(location.rot),
        }),
        Some(_) => left_big_world(world, host),
        None => entering.and_then(|_| left_big_world(world, host)),
    }
}

/// The host's scene, or between `EnterSceneReadyReq` and `SceneInitFinishReq` the one it left.
fn standing_in(world: &World, host: Entity) -> Option<(SceneId, SceneKind)> {
    if let Some(presence) = world.get::<ScenePresence>(host) {
        return Some((presence.scene_id, presence.kind));
    }

    let Origin::InWorld { scene_id, .. } = world.get::<Entering>(host)?.origin else {
        return None;
    };

    let scene = scene_entity(world, scene_id)?;
    let root = world.get::<SceneRoot>(scene)?;

    Some((scene_id, root.kind))
}

/// The spot saved as the host went from the big world into a dungeon.
fn left_big_world(world: &World, host: Entity) -> Option<TransferDest> {
    let saved = world
        .get::<SavedPresence>(host)
        .copied()
        .unwrap_or_default();
    let main_scene = world.resource::<WorldState>().main_scene;
    let scene_id = saved.prev_scene.or(main_scene)?;

    Some(TransferDest::Pos {
        scene_id,
        pos: saved.prev_pos,
        rot: Some(saved.prev_rot),
    })
}

/// The enter reason of a co-op move.
///
/// `started` is what a cross-world move began with.
pub(crate) fn coop_reason(reason: CoopReason, started: Option<TransferReason>) -> TransferReason {
    match reason {
        CoopReason::EnterHome => TransferReason::EnterHome,
        CoopReason::Apply | CoopReason::MatchJoin => TransferReason::TeamJoin,
        CoopReason::Kicked => TransferReason::TeamKick,
        CoopReason::Back | CoopReason::HostLeft => TransferReason::TeamBack,
        CoopReason::CrossWorld => started.unwrap_or(TransferReason::TransPoint),
    }
}

/// A guest arrived: its slot is filled and the others are told it is on its way in.
pub(crate) fn arrived(world: &mut World, guest: Uid) {
    if let Some(mut allowed) = world.get_resource_mut::<AllowedGuests>() {
        allowed.arriving.remove(&guest);
    }

    let player = world.resource::<PlayerIndex>().get(guest);
    let nickname = player
        .and_then(|player| world.get::<PlayerCard>(player))
        .map(|card| card.0.nickname.clone())
        .unwrap_or_default();
    if let Some(player) = player {
        world.entity_mut(player).insert(Unentered);
    }

    let until = world.resource::<WallClock>().now().saturating_add(SLOT_TTL);
    let slot = Slot {
        nickname: nickname.clone(),
        until,
        timed_out: false,
    };

    world
        .get_resource_or_init::<PreEntered>()
        .0
        .insert(guest, slot);
    let root = world.resource::<WorldState>().root;
    after(world, root, SLOT_TTL, u64::from(guest.0), slot_expired);

    // Not to the guest: unattached, it would read this ahead of its `PlayerLoginRsp`.
    let others = Recipient::World { except: Some(guest) };
    send(world, others, pre_enter(guest, nickname, State::START));
}

/// A home visitor's arrival slot freed, so a home visitor's admission stops counting it.
pub(crate) fn arrived_home(world: &mut World, visitor: Uid) {
    if let Some(mut allowed) = world.get_resource_mut::<AllowedGuests>() {
        allowed.arriving.remove(&visitor);
    }
}

/// The guest's world enter at its `SceneInitFinishReq`, and the others' enter line waits.
pub(super) fn entered(world: &mut World, player: Entity) {
    let Some(guest) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    if !take_slot(world, guest) {
        return;
    }

    notify_world_players(world, Recipient::World { except: None });
    let line = hint(world, guest, Hint::EnterWorld);
    send(world, Recipient::Player(guest), line);

    let others: Vec<(Uid, Uid)> = world
        .resource::<PlayerIndex>()
        .iter()
        .filter(|(uid, _)| *uid != guest)
        .map(|(uid, _)| (guest, uid))
        .collect();
    world.get_resource_or_init::<OwedLines>().0.extend(others);

    let host = world.resource::<WorldState>().owner;
    if world.resource::<WorldState>().mode == WorldMode::Single {
        to_multi(world, host);
    }

    emit(world, PlayerJoinedWorld { host, uid: guest });
}

/// `START` as a guest arrives, `TIMEOUT` as its slot ends.
fn pre_enter(guest: Uid, nickname: String, state: State) -> PlayerPreEnterMpNotify {
    PlayerPreEnterMpNotify {
        uid: guest.0,
        nickname,
        state,
        ..PlayerPreEnterMpNotify::default()
    }
}

/// Turns the world multiplayer, then jumps the host in place.
///
/// The jump is skipped while the host is mid-entry.
pub(crate) fn to_multi(world: &mut World, host: Uid) {
    set_mode(world, WorldMode::Multi);
    notify_mp_mode(world, Recipient::World { except: None });

    let Some(player) = world.resource::<PlayerIndex>().get(host) else {
        return;
    };

    if let Err(retcode) = jump_in_place(world, player) {
        warn!("{host} could not jump in place for multiplayer: {retcode:?}");
    }
}

pub(crate) fn big(owner: Uid) -> WorldKey {
    WorldKey { kind: WorldKind::Big, owner }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_ecs::prelude::{Entity, GameData, Registry};
    use open_shen_proto::game::chat_info::Content;
    use open_shen_proto::game::{
        EnterSceneDoneReq, EnterSceneReadyReq, MpSettingType, PlayerApplyEnterMpReq,
        PlayerChatNotify, PostEnterSceneReq, SceneInitFinishReq,
    };
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_resources::{SceneMpType, SceneRow, SceneTables, Table};
    use open_shen_transport::tunnel::TunnelEvent;
    use open_shen_types::{SceneId, SceneType, Vec3};
    use open_shen_world_scene::enter::{LeavingWorld, begin_arrival, set_return_location};
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::team::field_players;

    use super::*;
    use crate::coop::Return;
    use crate::coop::testing::{self, GUEST, HOST, NOW};
    use crate::runtime::testing::fixture_pack;

    fn host_world() -> (Arc<Registry>, World, Entity) {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);

        (registry, world, host)
    }

    fn allow(world: &mut World, uid: Uid, until_ms: u64) {
        world
            .get_resource_or_init::<AllowedGuests>()
            .allow(uid, UnixMillis(until_ms));
    }

    fn advance(world: &mut World, by_ms: u64) {
        let now = world.resource::<WallClock>().now();
        world.insert_resource(WallClock::new(UnixMillis(now.0 + by_ms)));
    }

    #[test]
    fn coop_reason_maps_joins_to_team_join_kicks_to_team_kick_and_returns_to_team_back() {
        use CoopReason::*;
        for reason in [Apply, MatchJoin] {
            assert_eq!(coop_reason(reason, None), TransferReason::TeamJoin);
        }

        assert_eq!(coop_reason(Kicked, None), TransferReason::TeamKick);
        for reason in [Back, HostLeft] {
            assert_eq!(coop_reason(reason, None), TransferReason::TeamBack);
        }

        let started = Some(TransferReason::Lua);
        assert_eq!(coop_reason(CrossWorld, started), TransferReason::Lua);
        assert_eq!(coop_reason(CrossWorld, None), TransferReason::TransPoint);
        assert_eq!(coop_reason(EnterHome, None), TransferReason::EnterHome);
    }

    #[test]
    fn a_guests_relogin_where_it_stands_arrives_as_a_relogin() {
        let (registry, mut world, _) = host_world();
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        let mut location = world.get_mut::<PlayerLocation>(guest).unwrap();
        location.last_valid_pos = Vec3::new(4.0, 5.0, 6.0);

        let arrival = rejoin(&mut world, guest).unwrap();

        assert_eq!(arrival.from, ArrivalFrom::Relogin);
        assert_eq!(arrival.reason, TransferReason::Login);
        let TransferDest::Pos { pos, .. } = arrival.dest else {
            panic!("a relogin arrives at a spot, got {:?}", arrival.dest);
        };

        assert_eq!(pos, Vec3::new(4.0, 5.0, 6.0));
    }

    #[test]
    fn a_guests_relogin_mid_entry_arrives_as_a_relogin_with_the_entrys_reason() {
        let (registry, mut world, _) = host_world();
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        let portal = Arrival {
            dest: TransferDest::Pos {
                scene_id: SceneId(3),
                pos: Vec3::new(1.0, 2.0, 3.0),
                rot: None,
            },
            reason: TransferReason::TransPoint,
            from: ArrivalFrom::Elsewhere,
        };

        begin_arrival(&mut world, guest, portal).unwrap();

        let arrival = rejoin(&mut world, guest).unwrap();

        assert_eq!(arrival.from, ArrivalFrom::Relogin);
        assert_eq!(arrival.reason, TransferReason::TransPoint);
    }

    #[test]
    fn a_guests_second_relogin_before_the_first_loads_still_arrives_as_a_relogin() {
        let (registry, mut world, _) = host_world();
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        let first = rejoin(&mut world, guest).unwrap();
        begin_arrival(&mut world, guest, first).unwrap();

        let second = rejoin(&mut world, guest).unwrap();

        assert_eq!(second.from, ArrivalFrom::Relogin);
        assert_eq!(second.reason, TransferReason::Login);
    }

    #[test]
    fn a_guests_relogin_before_its_first_entry_arrives_at_the_host_as_a_relogin() {
        let (registry, mut world, _) = host_world();
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        world.entity_mut(guest).remove::<ScenePresence>();

        let arrival = rejoin(&mut world, guest).unwrap();

        assert_eq!(arrival.from, ArrivalFrom::Relogin);
        assert_eq!(arrival.reason, TransferReason::TeamJoin);
    }

    #[test]
    fn a_host_target_arrives_at_the_hosts_position() {
        let (_, mut world, host) = host_world();
        let mut location = world.get_mut::<PlayerLocation>(host).unwrap();
        location.pos = Vec3::new(1.0, 2.0, 3.0);
        location.rot = Vec3::new(0.0, 90.0, 0.0);
        allow(&mut world, GUEST, NOW.0 + 60_000);
        let arrival = host_admits(&mut world, GUEST).unwrap();
        let dest = TransferDest::Pos {
            scene_id: SceneId(3),
            pos: Vec3::new(1.0, 2.0, 3.0),
            rot: Some(Vec3::new(0.0, 90.0, 0.0)),
        };

        assert_eq!(arrival.dest, dest);
        assert_eq!(arrival.reason, TransferReason::TeamJoin);
    }

    #[test]
    fn a_host_leaving_or_alone_in_a_dungeon_fails_the_join() {
        let (_, mut world, host) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        world.get_mut::<ScenePresence>(host).unwrap().kind = SceneKind::Dungeon;
        let in_dungeon = host_admits(&mut world, GUEST);
        assert_eq!(in_dungeon, Err(Retcode::MP_PLAYER_IN_DUNGEON));
        world.get_mut::<ScenePresence>(host).unwrap().kind = SceneKind::BigWorld;
        world.entity_mut(host).insert(LeavingWorld);
        let leaving = host_admits(&mut world, GUEST);
        assert_eq!(leaving, Err(Retcode::MP_TARGET_ENTERING_OTHER));
        world.entity_mut(host).remove::<LeavingWorld>();
        assert!(host_admits(&mut world, GUEST).is_ok());
    }

    /// The host in dungeon 1 entered for a char amusement team of `team`.
    #[cfg(feature = "world-play")]
    fn in_char_amusement(world: &mut World, host: Entity, team: &[Uid]) {
        use open_shen_resources::{CharAmusementStageRow, CharAmusementTables};
        use open_shen_world_dungeon::def::DungeonKind;
        use open_shen_world_play::multistage::char_amusement::CharAmusementContext;

        set_mode(world, WorldMode::Multi);
        testing::into_dungeon(world, host, DungeonKind::Activity);
        let stage = CharAmusementStageRow {
            stage_id: 1,
            level_list: vec![9],
            ..CharAmusementStageRow::default()
        };

        let tables = CharAmusementTables {
            stages: Table::from_rows("stages", vec![stage]).unwrap(),
            ..CharAmusementTables::default()
        };

        let team = team.iter().copied().collect();
        let context = CharAmusementContext::new(&tables, 1, &team).unwrap();
        let scene = world.get::<ScenePresence>(host).unwrap().scene;
        world.entity_mut(scene).insert(context);
    }

    #[cfg(feature = "world-play")]
    #[test]
    fn a_char_amusement_teammate_joins_inside_the_hosts_dungeon() {
        let (_, mut world, host) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        in_char_amusement(&mut world, host, &[HOST, GUEST]);

        let arrival = host_admits(&mut world, GUEST).unwrap();

        let inside = TransferDest::Dungeon {
            scene_id: testing::DUNGEON_SCENE,
            dungeon_id: open_shen_types::DungeonId(1),
            at: None,
        };

        assert_eq!(arrival.dest, inside);
    }

    #[cfg(feature = "world-play")]
    #[test]
    fn a_player_off_the_char_amusement_team_cannot_join_its_host() {
        let (_, mut world, host) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        in_char_amusement(&mut world, host, &[HOST]);

        let refused = host_admits(&mut world, GUEST).map(|_| ());

        assert_eq!(refused, Err(Retcode::MP_CUR_WORLD_NOT_ENTERABLE));
    }

    /// Swaps in a pack whose only scene is `scene_id`, a single player dungeon.
    fn single_player_scene(world: &mut World, scene_id: SceneId) {
        let row = SceneRow {
            id: scene_id,
            scene_type: SceneType::Dungeon,
            mp_type: SceneMpType::SinglePlayerSingleMode,
            ..SceneRow::default()
        };

        let scenes = SceneTables {
            scenes: Table::from_rows("scenes", vec![row]).unwrap(),
            ..SceneTables::default()
        };

        let mut pack = fixture_pack();
        pack.set_scene(scenes);
        world.resource_mut::<GameData>().0 = Arc::new(pack);
    }

    /// The host's spot in scene 3, where a guest joining it should land.
    fn stand_at(world: &mut World, host: Entity) -> TransferDest {
        let (pos, rot) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 90.0, 0.0));
        let mut location = world.get_mut::<PlayerLocation>(host).unwrap();
        (location.pos, location.rot) = (pos, rot);

        TransferDest::Pos { scene_id: SceneId(3), pos, rot: Some(rot) }
    }

    #[test]
    fn a_host_bound_for_a_dungeon_before_ready_is_joined_in_the_big_world() {
        let (_, mut world, host) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        let spot = stand_at(&mut world, host);
        testing::bound_for_dungeon(&mut world, host);
        let arrival = host_admits(&mut world, GUEST).unwrap();
        assert_eq!(arrival.dest, spot);
    }

    #[test]
    fn a_host_between_ready_and_init_finish_is_joined_where_it_left_the_big_world() {
        let (_, mut world, host) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        let spot = stand_at(&mut world, host);
        testing::bound_for_dungeon(&mut world, host);
        testing::ready(&mut world, host);
        let arrival = host_admits(&mut world, GUEST).unwrap();
        assert_eq!(arrival.dest, spot);
    }

    #[test]
    fn a_host_alone_in_the_dungeon_it_was_bound_for_fails_the_join_as_in_dungeon() {
        let (_, mut world, host) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        testing::bound_for_dungeon(&mut world, host);
        testing::ready(&mut world, host);
        let presence = ScenePresence {
            scene: Entity::PLACEHOLDER,
            scene_id: testing::DUNGEON_SCENE,
            kind: SceneKind::Dungeon,
        };

        world.entity_mut(host).insert(presence);
        let in_dungeon = Err(Retcode::MP_PLAYER_IN_DUNGEON);
        assert_eq!(host_admits(&mut world, GUEST).map(|_| ()), in_dungeon);
    }

    #[test]
    fn a_multiplayer_host_bound_for_a_dungeon_is_joined_where_it_left_the_big_world() {
        let (_, mut world, host) = host_world();
        set_mode(&mut world, WorldMode::Multi);
        allow(&mut world, GUEST, NOW.0 + 60_000);
        let spot = stand_at(&mut world, host);
        testing::bound_for_dungeon(&mut world, host);
        testing::ready(&mut world, host);
        let arrival = host_admits(&mut world, GUEST).unwrap();
        assert_eq!(arrival.dest, spot);
    }

    #[test]
    fn a_host_moving_between_big_world_spots_is_joined_at_its_destination() {
        let (_, mut world, host) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        let (pos, rot) = (Vec3::new(7.0, 8.0, 9.0), Vec3::new(0.0, 30.0, 0.0));
        let dest = Destination {
            scene_id: SceneId(3),
            kind: SceneKind::BigWorld,
            pos,
            rot,
            dungeon: None,
        };

        testing::bound_for(&mut world, host, dest);
        testing::ready(&mut world, host);
        let arrival = host_admits(&mut world, GUEST).unwrap();
        let joined = TransferDest::Pos { scene_id: SceneId(3), pos, rot: Some(rot) };
        assert_eq!(arrival.dest, joined);
    }

    #[test]
    fn a_host_in_no_scene_and_no_transfer_fails_the_join() {
        let (_, mut world, host) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        world.entity_mut(host).remove::<ScenePresence>();
        assert_eq!(
            host_admits(&mut world, GUEST).map(|_| ()),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn a_host_in_or_bound_for_a_single_player_scene_fails_the_join_as_single_scene() {
        let (_, mut world, _) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        single_player_scene(&mut world, SceneId(3));
        let single = Err(Retcode::MP_OWNER_IN_SINGLE_SCENE);
        assert_eq!(host_admits(&mut world, GUEST).map(|_| ()), single);

        let (_, mut world, host) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        testing::bound_for_dungeon(&mut world, host);
        single_player_scene(&mut world, testing::DUNGEON_SCENE);
        world.entity_mut(host).remove::<ScenePresence>();
        assert_eq!(host_admits(&mut world, GUEST).map(|_| ()), single);
    }

    #[test]
    fn a_host_that_entered_a_closed_scene_since_the_apply_fails_the_join() {
        let (_, mut world, host) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        testing::into_firmament(&mut world, host);

        let closed = host_admits(&mut world, GUEST).map(|_| ());
        testing::open_firmament(&mut world, host);

        assert_eq!(closed, Err(Retcode::MP_HOST_SCENE_MP_IS_LOCKED_FIRMAMENT));
        assert!(host_admits(&mut world, GUEST).is_ok());
    }

    #[test]
    fn a_guests_relogin_before_its_first_entry_does_not_arrive_in_a_closed_scene() {
        let (registry, mut world, host) = host_world();
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        world.entity_mut(guest).remove::<ScenePresence>();
        testing::into_firmament(&mut world, host);

        let closed = rejoin(&mut world, guest);
        testing::open_firmament(&mut world, host);

        assert_eq!(closed, None);
        assert!(rejoin(&mut world, guest).is_some());
    }

    #[test]
    fn a_host_in_a_dungeon_with_guests_is_joined_where_it_left_the_big_world() {
        let (_, mut world, host) = host_world();
        set_mode(&mut world, WorldMode::Multi);
        let (pos, rot) = (Vec3::new(4.0, 5.0, 6.0), Vec3::new(0.0, 45.0, 0.0));
        set_return_location(&mut world, host, SceneId(3), pos, rot);
        let mut presence = world.get_mut::<ScenePresence>(host).unwrap();
        (presence.scene_id, presence.kind) = (SceneId(1001), SceneKind::Dungeon);
        allow(&mut world, GUEST, NOW.0 + 60_000);
        let arrival = host_admits(&mut world, GUEST).unwrap();
        let dest = TransferDest::Pos { scene_id: SceneId(3), pos, rot: Some(rot) };
        assert_eq!(arrival.dest, dest);
    }

    #[test]
    fn an_allowed_guest_is_admitted_once() {
        let (_, mut world, _) = host_world();
        assert_eq!(
            host_admits(&mut world, GUEST),
            Err(Retcode::MP_PLAYER_NOT_ALLOW_ENTER)
        );
        allow(&mut world, GUEST, NOW.0 + 60_000);
        assert!(host_admits(&mut world, GUEST).is_ok());
        assert_eq!(
            host_admits(&mut world, GUEST),
            Err(Retcode::MP_PLAYER_NOT_ALLOW_ENTER)
        );
    }

    #[test]
    fn the_allowance_is_valid_for_sixty_seconds() {
        let (_, mut world, _) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        advance(&mut world, 59_999);
        assert!(host_admits(&mut world, GUEST).is_ok());
    }

    #[test]
    fn the_allowance_expires_after_the_enter_ttl() {
        let (_, mut world, _) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        advance(&mut world, 60_000);
        assert_eq!(
            host_admits(&mut world, GUEST),
            Err(Retcode::MP_PLAYER_NOT_ALLOW_ENTER)
        );
    }

    #[test]
    fn two_guests_for_the_last_slot_admit_only_one() {
        let (registry, mut world, _) = host_world();
        for uid in [30002, 30003] {
            testing::player(&mut world, &registry, Uid(uid), SceneKind::BigWorld);
        }

        allow(&mut world, GUEST, NOW.0 + 60_000);
        allow(&mut world, Uid(30004), NOW.0 + 60_000);
        assert!(host_admits(&mut world, GUEST).is_ok());
        assert_eq!(
            host_admits(&mut world, Uid(30004)),
            Err(Retcode::MP_WORLD_IS_FULL)
        );
    }

    #[test]
    fn an_arrival_that_never_comes_frees_its_slot_after_the_enter_ttl() {
        let mut allowed = AllowedGuests::default();
        allowed.allow(GUEST, UnixMillis(NOW.0 + 60_000));
        assert!(allowed.reserve(GUEST, NOW, UnixMillis(NOW.0 + 60_000)));
        assert_eq!(allowed.arriving(NOW), 1);
        assert_eq!(allowed.reserved(NOW), 1);
        assert_eq!(allowed.arriving(UnixMillis(NOW.0 + 60_000)), 0);
    }

    #[test]
    fn a_missing_host_is_owner_not_enter() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        allow(&mut world, GUEST, NOW.0 + 60_000);
        assert_eq!(
            host_admits(&mut world, GUEST),
            Err(Retcode::MP_OWNER_NOT_ENTER)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_missing_host_falls_back_to_the_own_world() {
        let env = testing::env();
        let admission = admit(&env, GUEST, Target::Player(HOST)).await;
        let Admission::Fallback { world, retcode } = admission else {
            panic!("a host with no world here is a fallback");
        };

        assert_eq!(world.key(), big(GUEST));
        assert_eq!(retcode, Retcode::MP_OWNER_NOT_ENTER);
    }

    #[tokio::test(start_paused = true)]
    async fn a_transfer_to_the_own_uid_is_the_own_world_as_owner() {
        let env = testing::env();
        let admission = admit(&env, GUEST, Target::Player(GUEST)).await;
        let Admission::Join { world, role, arrival } = admission else {
            panic!("the own world always admits");
        };

        assert_eq!((world.key(), role), (big(GUEST), WorldRole::Owner));
        assert_eq!(arrival.dest, TransferDest::Resume);
        assert_eq!(arrival.reason, TransferReason::TeamBack);
        assert_eq!(arrival.from, ArrivalFrom::Elsewhere);
    }

    #[tokio::test(start_paused = true)]
    async fn a_waypoint_out_of_the_own_home_keeps_its_reason_and_departure() {
        let env = testing::env();
        let back = Return {
            uid: GUEST,
            reason: TransferReason::TransPoint,
            from: ArrivalFrom::OwnHome,
        };

        let admission = admit(&env, GUEST, Target::Own(back)).await;
        let Admission::Join { world, role, arrival } = admission else {
            panic!("the own world always admits");
        };

        assert_eq!((world.key(), role), (big(GUEST), WorldRole::Owner));
        let expected = Arrival {
            dest: TransferDest::Resume,
            reason: TransferReason::TransPoint,
            from: ArrivalFrom::OwnHome,
        };

        assert_eq!(arrival, expected);
    }

    #[tokio::test(start_paused = true)]
    async fn an_allowed_guest_joins_the_hosts_world_as_a_guest() {
        let env = testing::env();
        let host_world = env.directory.get_or_start(big(HOST), &env);
        let registry = env.registry.clone();
        host_world
            .run(move |cx| {
                testing::player(cx.world, &registry, HOST, SceneKind::BigWorld);
                let now = cx.world.resource::<WallClock>().now();
                allow(cx.world, GUEST, now.0 + 60_000);
            })
            .await
            .unwrap();
        let admission = admit(&env, GUEST, Target::Player(HOST)).await;
        let Admission::Join { world, role, .. } = admission else {
            panic!("an allowed guest joins");
        };

        assert_eq!((world.key(), role), (big(HOST), WorldRole::Guest));
    }

    /// `uid` arrived and standing in scene 3, with nothing queued yet.
    fn arrive(world: &mut World, registry: &Registry, uid: Uid) -> Entity {
        let player = testing::player(world, registry, uid, SceneKind::BigWorld);
        arrived(world, uid);
        testing::sent(world);

        player
    }

    #[test]
    fn an_arriving_guest_is_left_out_of_the_field_count() {
        let (registry, mut world, _) = host_world();

        let guest = arrive(&mut world, &registry, GUEST);

        assert!(world.get::<Unentered>(guest).is_some());
        assert_eq!(field_players(&world), 1);
    }

    #[test]
    fn the_first_guest_switches_the_world_to_multi_and_jumps_the_host_in_place() {
        let (registry, mut world, _) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        host_admits(&mut world, GUEST).unwrap();
        let guest = arrive(&mut world, &registry, GUEST);
        assert_eq!(world.resource::<AllowedGuests>().arriving(NOW), 0);

        entered(&mut world, guest);

        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Multi);
        let jumped = testing::host_entering(&world);
        assert_eq!(jumped, Some(TransferReason::HostFromSingleToMp));
    }

    #[test]
    fn the_first_arrival_leaves_the_world_single_until_the_guest_enters() {
        let (registry, mut world, _) = host_world();
        arrive(&mut world, &registry, GUEST);
        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Single);
        assert_eq!(testing::host_entering(&world), None);
    }

    #[test]
    fn the_host_is_not_jumped_while_entering_a_scene() {
        let (registry, mut world, host) = host_world();
        world
            .entity_mut(host)
            .insert(open_shen_world_scene::enter::LeavingWorld);
        let guest = arrive(&mut world, &registry, GUEST);
        entered(&mut world, guest);
        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Multi);
        assert_eq!(testing::host_entering(&world), None);
    }

    #[test]
    fn the_first_guest_entering_is_announced_before_the_mode_switch_and_the_host_jump() {
        let (registry, mut world, _) = host_world();
        let guest = arrive(&mut world, &registry, GUEST);

        entered(&mut world, guest);

        let sent = testing::sent(&mut world);
        let everyone = Recipient::World { except: None };
        assert_eq!(testing::mp_flags(&sent), [(everyone, Some(1))]);

        let watched = [
            MessageKind::WorldPlayerInfoNotify,
            MessageKind::PlayerChatNotify,
            MessageKind::WorldDataNotify,
            MessageKind::PlayerEnterSceneNotify,
        ];
        let order: Vec<MessageKind> = sent
            .iter()
            .map(|(_, packet)| packet.kind())
            .filter(|kind| watched.contains(kind))
            .collect();
        assert_eq!(order, watched);
    }

    #[test]
    fn an_arrival_tells_the_others_only_who_is_entering() {
        let (registry, mut world, _) = host_world();
        set_mode(&mut world, WorldMode::Multi);
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        let second = Uid(30002);
        let player = testing::player(&mut world, &registry, second, SceneKind::BigWorld);
        world.get_mut::<PlayerCard>(player).unwrap().0.nickname = "Second".into();
        testing::sent(&mut world);

        arrived(&mut world, second);

        let sent = testing::sent(&mut world);
        let others = Recipient::World { except: Some(second) };
        let [(pre_to, Packet::PlayerPreEnterMpNotify(pre))] = sent.as_slice() else {
            panic!("an arrival sends the pre-enter alone: {sent:?}");
        };

        assert_eq!(pre_to, &others);
        assert_eq!((pre.uid, pre.nickname.as_str()), (second.0, "Second"));
        assert_eq!(pre.state, State::START);
    }

    #[test]
    fn every_world_enter_tells_everyone_who_is_here_and_the_guest_its_enter_line() {
        let (registry, mut world, _) = host_world();
        set_mode(&mut world, WorldMode::Multi);
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        let second = Uid(30002);
        let player = arrive(&mut world, &registry, second);

        entered(&mut world, player);

        let sent = testing::sent(&mut world);
        let everyone = Recipient::World { except: None };
        let [
            (info_to, Packet::WorldPlayerInfoNotify(info)),
            (chat_to, Packet::PlayerChatNotify(chat)),
        ] = sent.as_slice()
        else {
            panic!("a second guest's enter sends the player list and its own line: {sent:?}");
        };

        assert_eq!((info_to, chat_to), (&everyone, &Recipient::Player(second)));
        assert_eq!(info.player_uid_list, [HOST.0, GUEST.0, second.0]);
        assert_eq!(**chat, hint(&world, second, Hint::EnterWorld));
    }

    fn done(uid: Uid) -> SceneEnterDone {
        SceneEnterDone { uid, scene_id: SceneId(3) }
    }

    fn lines(sent: &[(Recipient, Packet)]) -> Vec<(Recipient, PlayerChatNotify)> {
        sent.iter()
            .filter_map(|(to, packet)| match packet {
                Packet::PlayerChatNotify(line) => Some((to.clone(), (**line).clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_others_get_the_enter_line_once_at_the_guests_enter_done() {
        let (registry, mut world, _) = host_world();
        set_mode(&mut world, WorldMode::Multi);
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        let second = Uid(30002);
        let player = arrive(&mut world, &registry, second);
        entered(&mut world, player);
        testing::sent(&mut world);

        deliver_lines(&mut world, &done(second));

        let line = hint(&world, second, Hint::EnterWorld);
        let expected = [
            (Recipient::Player(HOST), line.clone()),
            (Recipient::Player(GUEST), line),
        ];
        assert_eq!(lines(&testing::sent(&mut world)), expected);
        deliver_lines(&mut world, &done(second));
        assert_eq!(testing::sent(&mut world), []);
    }

    #[test]
    fn a_host_jumping_in_place_gets_the_enter_line_after_its_own_post_enter() {
        let (registry, mut world, host) = host_world();
        let guest = arrive(&mut world, &registry, GUEST);
        entered(&mut world, guest);
        testing::sent(&mut world);

        deliver_lines(&mut world, &done(GUEST));
        assert_eq!(lines(&testing::sent(&mut world)), []);

        world.get_mut::<Entering>(host).unwrap().state = EnterState::Done;
        deliver_lines(&mut world, &done(HOST));
        assert_eq!(lines(&testing::sent(&mut world)), []);

        world.entity_mut(host).remove::<Entering>();
        deliver_lines(&mut world, &done(HOST));

        let line = hint(&world, GUEST, Hint::EnterWorld);
        let sent = testing::sent(&mut world);
        assert_eq!(lines(&sent), [(Recipient::Player(HOST), line)]);
    }

    #[test]
    fn a_world_enter_is_announced_once_and_only_after_an_arrival() {
        let (registry, mut world, _) = host_world();
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        testing::sent(&mut world);

        entered(&mut world, guest);
        assert_eq!(testing::sent(&mut world), []);

        arrived(&mut world, GUEST);
        entered(&mut world, guest);
        testing::sent(&mut world);
        entered(&mut world, guest);
        assert_eq!(testing::sent(&mut world), []);
        let joined = testing::emitted::<PlayerJoinedWorld>(&mut world, &registry);
        assert_eq!(joined.len(), 1);
    }

    /// Each session and the system hint type of every chat line reaching it within a second.
    async fn chat_hints(coop: &mut testing::Coop) -> Vec<(u32, u32)> {
        let mut hints = Vec::new();
        let second = Duration::from_secs(1);
        while let Ok(Some((_, event))) =
            tokio::time::timeout(second, coop.gate(9).events.recv()).await
        {
            let (sessions, kind, body) = match event {
                TunnelEvent::Frame { session, kind, body, .. } => (vec![session.get()], kind, body),
                TunnelEvent::Fanout { sessions, kind, body, .. } => (
                    sessions.iter().map(|session| session.get()).collect(),
                    kind,
                    body,
                ),
                _ => continue,
            };

            let Ok(Packet::PlayerChatNotify(line)) = Packet::decode_base(kind, &body) else {
                continue;
            };

            if let Some(Content::SystemHint(hint)) = line.chat_info.and_then(|info| info.content) {
                hints.extend(sessions.into_iter().map(|session| (session, hint.r#type)));
            }
        }

        hints.sort_unstable();

        hints
    }

    #[tokio::test(start_paused = true)]
    async fn the_guest_gets_its_enter_line_at_init_finish_and_the_host_after_both_entries() {
        let mut coop = testing::Coop::pair(MpSettingType::ENTER_FREELY).await;
        let apply = PlayerApplyEnterMpReq {
            target_uid: HOST.0,
            ..PlayerApplyEnterMpReq::default()
        };

        coop.request(8, apply.into(), MessageKind::PlayerApplyEnterMpRsp)
            .await;
        coop.next(8, MessageKind::PlayerApplyEnterMpResultNotify)
            .await;
        coop.join_scene(8, HOST).await;
        let (target, blob, version) = coop.transferred(8, GUEST).await;
        let packets = coop.arrive(9, GUEST, target, (blob, version)).await;
        let kinds: Vec<MessageKind> = packets.iter().map(Packet::kind).collect();
        assert!(!kinds.contains(&MessageKind::PlayerChatNotify));
        assert!(chat_hints(&mut coop).await.is_empty());

        let token = packets
            .iter()
            .find_map(|packet| match packet {
                Packet::PlayerEnterSceneNotify(notify) => Some(notify.enter_scene_token),
                _ => None,
            })
            .expect("the arrival's entry");
        let ready = EnterSceneReadyReq {
            enter_scene_token: token,
            ..EnterSceneReadyReq::default()
        };

        coop.gate(9).send_packet(9, ready.into(), 3);
        let init = SceneInitFinishReq {
            enter_scene_token: token,
            ..SceneInitFinishReq::default()
        };

        coop.gate(9).send_packet(9, init.into(), 4);
        assert_eq!(chat_hints(&mut coop).await, [(9, 1)]);

        let done = EnterSceneDoneReq {
            enter_scene_token: token,
            ..EnterSceneDoneReq::default()
        };

        coop.gate(9).send_packet(9, done.into(), 5);
        assert!(chat_hints(&mut coop).await.is_empty());

        let jump = coop.on(HOST, |world| {
            let host = world.resource::<PlayerIndex>().get(HOST)?;
            world.get::<Entering>(host).map(|entering| entering.token.0)
        });

        let jump = jump.await.expect("the host jumps in place");
        let ready = EnterSceneReadyReq {
            enter_scene_token: jump,
            ..EnterSceneReadyReq::default()
        };

        let init = SceneInitFinishReq {
            enter_scene_token: jump,
            ..SceneInitFinishReq::default()
        };

        let done = EnterSceneDoneReq {
            enter_scene_token: jump,
            ..EnterSceneDoneReq::default()
        };

        coop.gate(7).send_packet(7, ready.into(), 3);
        coop.gate(7).send_packet(7, init.into(), 4);
        coop.gate(7).send_packet(7, done.into(), 5);
        assert!(chat_hints(&mut coop).await.is_empty());

        let post = PostEnterSceneReq {
            enter_scene_token: jump,
            ..PostEnterSceneReq::default()
        };

        coop.gate(7).send_packet(7, post.into(), 6);
        assert_eq!(chat_hints(&mut coop).await, [(7, 1)]);
        coop.shutdown().await;
    }

    #[test]
    fn the_world_enter_raises_player_joined_world_and_the_arrival_does_not() {
        let (registry, mut world, _) = host_world();
        let guest = arrive(&mut world, &registry, GUEST);
        assert_eq!(
            testing::emitted::<PlayerJoinedWorld>(&mut world, &registry),
            []
        );

        entered(&mut world, guest);

        let joined = testing::emitted::<PlayerJoinedWorld>(&mut world, &registry);
        assert_eq!(joined, [PlayerJoinedWorld { host: HOST, uid: GUEST }]);
    }
}
