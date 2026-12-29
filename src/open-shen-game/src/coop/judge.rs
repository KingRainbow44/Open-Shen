//! Pure co-op checks on a world: who may apply, how a host answers, who may kick or go back.

use open_shen_ecs::prelude::{
    Component, Entity, PersistEntry, PersistScope, PlayerIndex, PlayerUid, SchemaVersion,
    WallClock, World, WorldKind, WorldOwner, changed_on_root,
};
use open_shen_feature_match::match_state::MatchState;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::{is_open, prop};
use open_shen_player_quest::state::{QuestBook, QuestState, SubQuest};
use open_shen_proto::game::player_apply_enter_mp_result_notify::Reason;
use open_shen_proto::game::{MpSettingType, OnlinePlayerInfo};
use open_shen_protobuf::Message;
use open_shen_types::{Retcode, Uid, UnixMillis};
use open_shen_world_dungeon::def::DungeonKind;
use open_shen_world_dungeon::{DungeonScene, dungeon_of};
use open_shen_world_gadget::chest::reward_point::latest_reserved_time;
use open_shen_world_scene::enter::{LeavingWorld, in_dungeon, in_own_main_world, is_entering};
use open_shen_world_scene::world::{WorldMode, WorldState};

use super::admit::AllowedGuests;
use super::apply::{Applying, times};
use super::availability::QuestBlockUnlocked;
use crate::multi::mp::{blacklist, in_closed_scene, own_scene_open, scenes_enterable};
use crate::proto::MpBlockBin;

/// The open state that gates multiplayer.
pub(crate) const OPEN_STATE_MULTIPLAYER: OpenStateId = OpenStateId(49);
/// Players a world holds, the host included.
pub(crate) const MAX_WORLD_PLAYERS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InFlight {
    Refused,
    Ignored,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Judgement {
    Refuse(Reason),
    Accept,
    AskHost,
}

/// What `BackMyWorldReq` and `ChangeWorldToSingleModeReq` do for a player allowed to send them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Back {
    Home,
    /// The host alone in its own single-player world: nothing to do.
    Stay,
    /// The host of a multiplayer world.
    ToSingle,
    /// Anyone in a home world, its owner included.
    QuitHome,
}

/// How a host's switch to single mode goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum QuitMp {
    Now,
    /// Kicked home first, and the quit finishes when the last of them has left.
    AfterKicking(Vec<Uid>),
}

/// The applicant's side checks, in order.
pub(crate) fn guest_can_apply(world: &World, guest: Entity, host: Uid) -> Result<(), Retcode> {
    targets_another(world, guest, host)?;
    if blacklist(world, guest).contains(&host.0) {
        return Err(Retcode::MP_PLAYER_IN_BLACKLIST);
    }

    guest_is_free(world, guest, InFlight::Refused)
}

/// The matched recheck, reading neither the blacklist nor the apply timer.
pub(crate) fn guest_can_still_join(world: &World, guest: Entity, host: Uid) -> Result<(), Retcode> {
    targets_another(world, guest, host)?;
    guest_is_free(world, guest, InFlight::Ignored)
}

fn targets_another(world: &World, guest: Entity, host: Uid) -> Result<(), Retcode> {
    if !is_open(world, guest, OPEN_STATE_MULTIPLAYER) {
        return Err(Retcode::MP_OPEN_STATE_FAIL);
    }

    if world.get::<PlayerUid>(guest).map(|uid| uid.0) == Some(host) {
        return Err(Retcode::FAIL);
    }

    if mp_block_end(world, guest).is_some() {
        return Err(Retcode::MP_IS_BLOCK);
    }

    Ok(())
}

/// Official `mp_block_end_time_` in unix seconds, set by the `mpblock` command; 0 is none.
#[derive(Component, Clone, Copy, Debug, Default)]
pub(crate) struct MpBlock(pub u32);

/// Saved, so the block follows the player into another world and past a relogin.
pub(crate) const MP_BLOCK: PersistEntry = PersistEntry {
    tag: "game/mp-block",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<MpBlock>,
    save: |cx, out| {
        let block = cx.root().get::<MpBlock>().copied().unwrap_or_default();
        MpBlockBin { end_time: block.0, ..MpBlockBin::default() }.encode(out);

        Ok(())
    },
    load: |cx, bytes| {
        let end = MpBlockBin::decode(bytes)?.end_time;
        if end != 0 {
            let root = cx.root();
            cx.world().entity_mut(root).insert(MpBlock(end));
        }

        Ok(())
    },
};

/// Official `getMpBlockEndTime`, while it is still ahead.
pub(crate) fn mp_block_end(world: &World, player: Entity) -> Option<u32> {
    let end = world.get::<MpBlock>(player)?.0;
    let now = world.resource::<WallClock>().now().as_secs();

    (u64::from(end) > now).then_some(end)
}

fn guest_is_free(world: &World, guest: Entity, in_flight: InFlight) -> Result<(), Retcode> {
    mp_mode_available(world, guest).map_err(|refusal| refusal.retcode)?;
    if times(world).refuse_quest_banned_apply && client_bans_join(world, guest) {
        return Err(Retcode::MP_QUEST_BLOCK_MP);
    }

    if !in_own_main_world(world, guest) {
        return Err(if in_dungeon(world, guest) {
            Retcode::MP_PLAYER_IN_DUNGEON
        } else {
            Retcode::MP_NOT_IN_MY_WORLD
        });
    }

    if in_mp_mode(world) {
        return Err(Retcode::MP_IN_MP_MODE);
    }

    if in_flight == InFlight::Refused && world.get::<Applying>(guest).is_some() {
        return Err(Retcode::MP_OTHER_ENTERING);
    }

    if is_entering(world, guest) {
        return Err(Retcode::MP_TARGET_ENTERING_OTHER);
    }

    Ok(())
}

/// Co-op by the world flag, which outlives the last guest, or by a second player here.
pub(crate) fn in_mp_mode(world: &World) -> bool {
    let multi = world.resource::<WorldState>().mode == WorldMode::Multi;

    multi || world.resource::<PlayerIndex>().len() > 1
}

/// The dungeon types that refuse co-op, by name.
const BAN_MP_MODE_DUNGEONS: [&str; 3] = [
    "DUNGEON_ROGUELIKE",
    "DUNGEON_ROGUE_DIARY",
    "DUNGEON_MIST_TRIAL",
];

/// A co-op availability refusal: the retcode and its `param_list`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MpRefusal {
    pub retcode: Retcode,
    pub params: Vec<u32>,
}

/// Refuses co-op while an operator block, a quest, or the player's scene or dungeon does.
pub(crate) fn mp_mode_available(world: &World, player: Entity) -> Result<(), MpRefusal> {
    if let Some(end) = mp_block_end(world, player) {
        return Err(MpRefusal { retcode: Retcode::MP_IS_BLOCK, params: vec![end] });
    }

    let unlocked = world.get::<QuestBlockUnlocked>(player).is_some();
    let blocking = if unlocked {
        Vec::new()
    } else {
        blocking_quests(world, player)
    };

    if !blocking.is_empty() {
        return Err(MpRefusal {
            retcode: Retcode::MP_QUEST_BLOCK_MP,
            params: blocking,
        });
    }

    own_scene_open(world, player).map_err(|retcode| MpRefusal { retcode, params: Vec::new() })?;

    let dungeon = dungeon_of(world, player).and_then(|scene| world.get::<DungeonScene>(scene));
    let refusal = dungeon.and_then(dungeon_refusal);

    refusal.map_or(Ok(()), Err)
}

/// Started `isMpBlock` quests, which both the co-op and the home checks refuse on.
pub(crate) fn blocking_quests(world: &World, player: Entity) -> Vec<u32> {
    world
        .get::<QuestBook>(player)
        .map(|book| mp_block_quests(book.quests()))
        .unwrap_or_default()
}

/// The started `isMpBlock` sub quests.
fn mp_block_quests<'q>(quests: impl IntoIterator<Item = &'q SubQuest>) -> Vec<u32> {
    quests
        .into_iter()
        .filter(|quest| quest.state == QuestState::Unfinished && quest.mp_block)
        .map(|quest| quest.id.0)
        .collect()
}

/// The 7.2 client's `BAN_GOTO_MULTIPLAYER`: it drops an agreed join while a `banType` step runs.
fn client_bans_join(world: &World, player: Entity) -> bool {
    world
        .get::<QuestBook>(player)
        .is_some_and(|book| book.quests().any(runs_client_ban))
}

fn runs_client_ban(quest: &SubQuest) -> bool {
    quest.state == QuestState::Unfinished && quest.client_mp_ban
}

/// The refusal the current dungeon gives, if any.
fn dungeon_refusal(dungeon: &DungeonScene) -> Option<MpRefusal> {
    let retcode = match &dungeon.def.kind {
        DungeonKind::Plot | DungeonKind::Dreamland => Retcode::MP_ENTER_MAIN_PLAYER_IN_PLOT,
        DungeonKind::Other(name) if BAN_MP_MODE_DUNGEONS.contains(&name.as_str()) => {
            Retcode::MP_PLAYER_IN_DUNGEON
        }
        _ => return None,
    };

    Some(MpRefusal { retcode, params: vec![dungeon.def.id.0] })
}

/// The host's side of an apply, the applicant's blacklist and world level read off its card.
pub(crate) fn host_judges(
    world: &World,
    host: Uid,
    applicant: Uid,
    card: &OnlinePlayerInfo,
    now: UnixMillis,
) -> Judgement {
    let player = world.resource::<PlayerIndex>().get(host);
    let owner = world.resource::<WorldState>().owner;
    let Some(player) = player.filter(|_| owner == host) else {
        return Judgement::Refuse(Reason::PLAYER_NOT_IN_PLAYER_WORLD);
    };

    if blocked(world, applicant, &card.blacklist_uid_list) {
        return Judgement::Refuse(Reason::PLAYER_IN_BLACKLIST);
    }

    if mp_block_end(world, player).is_some() {
        return Judgement::Refuse(Reason::HOST_IS_BLOCKED);
    }

    if !in_own_main_world(world, player) || in_closed_scene(world, player) {
        return Judgement::Refuse(Reason::SCENE_CANNOT_ENTER);
    }

    if prop(world, player, PlayerProp::WorldLevel) > i64::from(card.world_level) {
        return Judgement::Refuse(Reason::WORLD_LEVEL_LOWER_THAN_HOST);
    }

    if in_match(world, player) {
        return Judgement::Refuse(Reason::HOST_IN_MATCH);
    }

    let full = players(world) + reserved(world, now) >= MAX_WORLD_PLAYERS;
    let setting = prop(world, player, PlayerProp::MpSettingType);

    match MpSettingType(i32::try_from(setting).unwrap_or_default()) {
        MpSettingType::ENTER_FREELY if full => Judgement::Refuse(Reason::ALLOW_ENTER_PLAYER_FULL),
        MpSettingType::ENTER_FREELY => Judgement::Accept,
        // A `NO_ENTER` host is asked too, and only `ENTER_FREELY` skips the prompt.
        _ => Judgement::AskHost,
    }
}

/// Anything but idle counts, a confirm prompt included.
pub(crate) fn in_match(world: &World, player: Entity) -> bool {
    world
        .get::<MatchState>(player)
        .is_some_and(|state| !state.is_idle())
}

/// Anyone here blocks the applicant, or it them.
fn blocked(world: &World, applicant: Uid, applicant_blacklist: &[u32]) -> bool {
    world.resource::<PlayerIndex>().iter().any(|(uid, player)| {
        applicant_blacklist.contains(&uid.0) || blacklist(world, player).contains(&applicant.0)
    })
}

/// An agreed apply on the host: present players and arrivals first, then the allowances too.
pub(crate) fn agree_slots(world: &World, now: UnixMillis) -> Result<(), Retcode> {
    let allowed = world.get_resource::<AllowedGuests>();
    let arriving = allowed.map_or(0, |allowed| allowed.arriving(now));
    if players(world) + arriving >= MAX_WORLD_PLAYERS {
        return Err(Retcode::MP_WORLD_IS_FULL);
    }

    if players(world) + reserved(world, now) >= MAX_WORLD_PLAYERS {
        return Err(Retcode::MP_ALLOW_ENTER_PLAYER_FULL);
    }

    Ok(())
}

/// Whether the host's scenes and its world are open to guests.
pub(crate) fn host_takes_guests(world: &World, host: Entity) -> Result<(), Retcode> {
    scenes_enterable(world, host)?;
    if mp_mode_available(world, host).is_err() {
        return Err(Retcode::MP_MODE_NOT_AVAILABLE);
    }

    if world.get::<LeavingWorld>(host).is_some() {
        return Err(Retcode::MP_TARGET_ENTERING_OTHER);
    }

    // Reads the current scene only, never the transfer's destination.
    if in_dungeon(world, host) && world.resource::<WorldState>().mode == WorldMode::Single {
        return Err(Retcode::MP_PLAYER_IN_DUNGEON);
    }

    Ok(())
}

/// The target's entity when the kick may go ahead.
pub(crate) fn can_kick(world: &World, kicker: Uid, target: Uid) -> Result<Entity, Retcode> {
    let owner = world.resource::<WorldState>().owner;
    if kicker != owner || target == owner {
        return Err(Retcode::FAIL);
    }

    let player = world.resource::<PlayerIndex>().get(target);
    let player = player.ok_or(Retcode::FAIL)?;
    if is_entering(world, player) {
        return Err(Retcode::MP_TARGET_PLAYER_IN_TRANSFER);
    }

    if in_dungeon(world, player) {
        return Err(Retcode::DUNGEON_CANNOT_KICK);
    }

    if latest_reserved_time(world, target) != 0 {
        return Err(Retcode::MP_GUEST_HAS_REWARD_REMAINED);
    }

    Ok(player)
}

/// For the host in co-op: when its guests' last reward point ends.
pub(crate) fn quit_mp_valid_time(world: &World, uid: Uid) -> u32 {
    let state = world.resource::<WorldState>();
    if uid != state.owner || state.mode != WorldMode::Multi || players(world) <= 1 {
        return 0;
    }

    world
        .resource::<PlayerIndex>()
        .iter()
        .filter(|(guest, _)| *guest != state.owner)
        .map(|(guest, _)| latest_reserved_time(world, guest))
        .max()
        .unwrap_or(0)
}

pub(crate) fn can_back(world: &World, player: Entity) -> Result<Back, Retcode> {
    let home = world.get_resource::<WorldOwner>();
    if home.is_some_and(|home| home.kind == WorldKind::Home) {
        if is_entering(world, player) {
            return Err(Retcode::MP_QUIT_MP_INVALID);
        }
        return Ok(Back::QuitHome);
    }

    let owner = world.resource::<WorldState>().owner;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) == Some(owner) {
        return match world.resource::<WorldState>().mode {
            WorldMode::Single if players(world) == 1 => Ok(Back::Stay),
            WorldMode::Multi if !is_entering(world, player) => Ok(Back::ToSingle),
            _ => Err(Retcode::MP_QUIT_MP_INVALID),
        };
    }

    if is_entering(world, player) {
        return Err(Retcode::MP_QUIT_MP_INVALID);
    }

    Ok(Back::Home)
}

/// Decides how the host leaves co-op: kicking the guests first, or refusing while some arrive.
pub(crate) fn quit_mp(world: &World, now: UnixMillis) -> Result<QuitMp, Retcode> {
    let owner = world.resource::<WorldState>().owner;
    let guests: Vec<Uid> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .filter(|uid| *uid != owner)
        .collect();
    if !guests.is_empty() {
        for guest in &guests {
            can_kick(world, owner, *guest)?;
        }

        return Ok(QuitMp::AfterKicking(guests));
    }

    let arriving = world
        .get_resource::<AllowedGuests>()
        .map_or(0, |allowed| allowed.arriving(now));
    if arriving > 0 {
        return Err(Retcode::MP_QUIT_MP_INVALID);
    }

    Ok(QuitMp::Now)
}

fn players(world: &World) -> usize {
    world.resource::<PlayerIndex>().len()
}

fn reserved(world: &World, now: UnixMillis) -> usize {
    world
        .get_resource::<AllowedGuests>()
        .map_or(0, |allowed| allowed.reserved(now))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_ecs::prelude::Registry;
    use open_shen_feature_match::match_state::MatchTarget;
    use open_shen_resources::SceneMpType;
    use open_shen_types::{ConfigId, GroupId, QuestId, SceneId, Vec3};
    use open_shen_world_gadget::chest::reward_point::RewardPoints;
    use open_shen_world_scene::enter::{Destination, LeavingWorld, ScenePresence};
    use open_shen_world_scene::kind::SceneKind;

    use open_shen_world_scene::world::set_mode;

    use open_shen_player_core::basic::set_prop;

    use super::*;
    use crate::coop::testing::{self, GUEST, HOST, NOW, into_dungeon, set_mp_setting};

    const NOW_S: u32 = (NOW.0 / 1000) as u32;

    fn host_world() -> (std::sync::Arc<Registry>, World, Entity) {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);

        (registry, world, host)
    }

    fn apply(world: &World, player: Entity, host: Uid) -> Result<(), Retcode> {
        guest_can_apply(world, player, host)
    }

    #[test]
    fn an_operator_block_refuses_co_op_with_its_end_until_it_passes() {
        let (_registry, mut world, host) = host_world();
        world.entity_mut(host).insert(MpBlock(NOW_S + 60));
        let blocked = MpRefusal {
            retcode: Retcode::MP_IS_BLOCK,
            params: vec![NOW_S + 60],
        };

        assert_eq!(mp_mode_available(&world, host), Err(blocked));
        assert_eq!(apply(&world, host, GUEST), Err(Retcode::MP_IS_BLOCK));

        world.entity_mut(host).insert(MpBlock(NOW_S));
        assert_eq!(mp_mode_available(&world, host), Ok(()));
    }

    #[test]
    fn an_operator_block_survives_a_save_and_restore() {
        let (registry, mut world, host) = host_world();
        world.entity_mut(host).insert(MpBlock(NOW_S + 60));

        let envelope = registry.extract_player(&mut world, HOST).unwrap();
        let mut world = testing::world(&registry, HOST);
        let role = open_shen_ecs::prelude::WorldRole::Owner;
        let host = registry
            .restore_player(&mut world, HOST, &envelope, role)
            .unwrap();

        assert_eq!(mp_block_end(&world, host), Some(NOW_S + 60));
    }

    #[test]
    fn a_blocked_host_refuses_an_apply_as_host_is_blocked_after_the_blacklist() {
        let (_, mut world, host) = host_world();
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_FREELY);
        world.entity_mut(host).insert(MpBlock(NOW_S + 60));

        let judged = host_judges(&world, HOST, GUEST, &card(&[]), NOW);
        assert_eq!(judged, Judgement::Refuse(Reason::HOST_IS_BLOCKED));
        let judged = host_judges(&world, HOST, GUEST, &card(&[HOST.0]), NOW);
        assert_eq!(judged, BLACKLISTED);

        world.entity_mut(host).insert(MpBlock(NOW_S));
        let judged = host_judges(&world, HOST, GUEST, &card(&[]), NOW);
        assert_eq!(judged, Judgement::Accept);
    }

    #[test]
    fn mp_mode_stays_available_before_a_scene_in_co_op_and_in_another_world() {
        let (registry, mut world, host) = host_world();
        world.entity_mut(host).remove::<ScenePresence>();
        assert_eq!(mp_mode_available(&world, host), Ok(()));

        world.entity_mut(host).insert(LeavingWorld);
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        assert_eq!(mp_mode_available(&world, host), Ok(()));
        assert_eq!(mp_mode_available(&world, guest), Ok(()));
    }

    #[test]
    fn a_plot_dreamland_or_banned_dungeon_makes_mp_mode_unavailable() {
        let (_, mut world, host) = host_world();
        into_dungeon(&mut world, host, DungeonKind::Fight);
        assert_eq!(mp_mode_available(&world, host), Ok(()));

        let refused = |retcode| Err(MpRefusal { retcode, params: vec![1] });
        let plot = Retcode::MP_ENTER_MAIN_PLAYER_IN_PLOT;
        let banned = Retcode::MP_PLAYER_IN_DUNGEON;
        let cases = [
            (DungeonKind::Plot, plot),
            (DungeonKind::Dreamland, plot),
            (DungeonKind::Other("DUNGEON_ROGUELIKE".to_owned()), banned),
            (DungeonKind::Other("DUNGEON_ROGUE_DIARY".to_owned()), banned),
            (DungeonKind::Other("DUNGEON_MIST_TRIAL".to_owned()), banned),
        ];
        for (kind, retcode) in cases {
            into_dungeon(&mut world, host, kind.clone());
            assert_eq!(
                mp_mode_available(&world, host),
                refused(retcode),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn a_started_mp_block_quest_makes_mp_mode_unavailable() {
        let quest = |id: u32, state: QuestState| SubQuest {
            id: QuestId(id),
            state,
            mp_block: id != 2,
            ..SubQuest::default()
        };

        assert!(mp_block_quests([]).is_empty());
        assert!(mp_block_quests(&[quest(2, QuestState::Unfinished)]).is_empty());
        for state in [
            QuestState::Unstarted,
            QuestState::Finished,
            QuestState::Failed,
        ] {
            assert!(mp_block_quests(&[quest(1, state)]).is_empty(), "{state:?}");
        }

        let running = [1, 2, 4].map(|id| quest(id, QuestState::Unfinished));
        assert_eq!(mp_block_quests(&running), [1, 4]);
    }

    #[test]
    fn only_an_unfinished_step_with_a_ban_group_bans_the_clients_join() {
        let quest = |state: QuestState, client_mp_ban: bool| SubQuest {
            state,
            client_mp_ban,
            ..SubQuest::default()
        };

        assert!(runs_client_ban(&quest(QuestState::Unfinished, true)));
        assert!(!runs_client_ban(&quest(QuestState::Unfinished, false)));
        for state in [
            QuestState::Unstarted,
            QuestState::Finished,
            QuestState::Failed,
        ] {
            assert!(!runs_client_ban(&quest(state, true)), "{state:?}");
        }
    }

    #[test]
    fn applying_from_a_plot_dungeon_is_refused_as_mp_mode_unavailable() {
        let (_, mut world, host) = host_world();
        into_dungeon(&mut world, host, DungeonKind::Plot);
        let refused = Err(Retcode::MP_ENTER_MAIN_PLAYER_IN_PLOT);
        assert_eq!(apply(&world, host, GUEST), refused);
        assert_eq!(apply(&world, host, HOST), Err(Retcode::FAIL));
    }

    #[test]
    fn applying_to_yourself_is_refused() {
        let (_, world, host) = host_world();
        assert_eq!(apply(&world, host, HOST), Err(Retcode::FAIL));
        assert_eq!(apply(&world, host, GUEST), Ok(()));
    }

    #[test]
    fn applying_from_a_dungeon_is_refused() {
        let (_, mut world, host) = host_world();
        let presence = world.get_mut::<open_shen_world_scene::enter::ScenePresence>(host);
        presence.unwrap().kind = SceneKind::Dungeon;
        assert_eq!(
            apply(&world, host, GUEST),
            Err(Retcode::MP_PLAYER_IN_DUNGEON)
        );
    }

    #[test]
    fn applying_from_another_players_world_is_refused() {
        let (registry, mut world, _) = host_world();
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        assert_eq!(
            apply(&world, guest, Uid(40001)),
            Err(Retcode::MP_NOT_IN_MY_WORLD)
        );
    }

    #[test]
    fn applying_with_a_guest_in_your_world_is_refused() {
        let (registry, mut world, host) = host_world();
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        assert_eq!(apply(&world, host, Uid(40001)), Err(Retcode::MP_IN_MP_MODE));
    }

    #[test]
    fn applying_alone_from_your_own_multiplayer_world_is_refused() {
        let (_, mut world, host) = host_world();
        set_mode(&mut world, WorldMode::Multi);
        assert_eq!(apply(&world, host, GUEST), Err(Retcode::MP_IN_MP_MODE));
    }

    #[test]
    fn a_second_apply_in_flight_is_refused() {
        let (_, mut world, host) = host_world();
        let applying = Applying { host: GUEST, since: NOW };
        world.entity_mut(host).insert(applying);
        assert_eq!(apply(&world, host, GUEST), Err(Retcode::MP_OTHER_ENTERING));
        let ignored = guest_can_still_join(&world, host, GUEST);
        assert_eq!(ignored, Ok(()));
    }

    #[test]
    fn applying_while_entering_a_scene_is_refused() {
        let (_, mut world, host) = host_world();
        world.entity_mut(host).insert(LeavingWorld);
        assert_eq!(
            apply(&world, host, GUEST),
            Err(Retcode::MP_TARGET_ENTERING_OTHER)
        );
    }

    #[test]
    fn enter_freely_accepts_and_every_other_setting_asks_the_host() {
        let (_, mut world, _) = host_world();
        let cases = [
            (MpSettingType::NO_ENTER, Judgement::AskHost),
            (MpSettingType::ENTER_FREELY, Judgement::Accept),
            (MpSettingType::ENTER_AFTER_APPLY, Judgement::AskHost),
        ];
        for (setting, judged) in cases {
            set_mp_setting(&mut world, HOST, setting);
            assert_eq!(
                host_judges(&world, HOST, GUEST, &card(&[]), NOW),
                judged,
                "{setting:?}"
            );
        }
    }

    #[test]
    fn a_host_outside_its_world_or_in_a_dungeon_refuses() {
        let (_, mut world, host) = host_world();
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_FREELY);
        assert_eq!(
            host_judges(&world, Uid(40001), GUEST, &card(&[]), NOW),
            Judgement::Refuse(Reason::PLAYER_NOT_IN_PLAYER_WORLD)
        );
        let presence = world.get_mut::<open_shen_world_scene::enter::ScenePresence>(host);
        presence.unwrap().kind = SceneKind::Dungeon;
        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[]), NOW),
            Judgement::Refuse(Reason::SCENE_CANNOT_ENTER)
        );
    }

    #[test]
    fn a_host_in_a_closed_scene_refuses_an_apply_until_its_quest_opens_the_scene() {
        let (_, mut world, host) = host_world();
        testing::into_firmament(&mut world, host);
        let closed = Judgement::Refuse(Reason::SCENE_CANNOT_ENTER);

        for setting in [
            MpSettingType::ENTER_FREELY,
            MpSettingType::ENTER_AFTER_APPLY,
        ] {
            set_mp_setting(&mut world, HOST, setting);
            let judged = host_judges(&world, HOST, GUEST, &card(&[]), NOW);
            assert_eq!(judged, closed, "{setting:?}");
        }

        testing::open_firmament(&mut world, host);
        let judged = host_judges(&world, HOST, GUEST, &card(&[]), NOW);
        assert_eq!(judged, Judgement::AskHost);
    }

    #[test]
    fn a_host_bound_for_a_closed_scene_refuses_an_apply() {
        let (_, mut world, host) = host_world();
        testing::into_firmament(&mut world, host);
        let dest = Destination {
            scene_id: testing::FIRMAMENT,
            kind: SceneKind::BigWorld,
            pos: Vec3::default(),
            rot: Vec3::default(),
            dungeon: None,
        };
        world.get_mut::<ScenePresence>(host).unwrap().scene_id = SceneId(3);
        testing::bound_for(&mut world, host, dest);

        let judged = host_judges(&world, HOST, GUEST, &card(&[]), NOW);

        assert_eq!(judged, Judgement::Refuse(Reason::SCENE_CANNOT_ENTER));
    }

    #[test]
    fn a_scene_of_any_other_mp_type_leaves_the_apply_and_the_mp_mode_alone() {
        let (_, mut world, host) = host_world();
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_FREELY);

        for mp_type in [
            SceneMpType::Default,
            SceneMpType::SinglePlayerSingleMode,
            SceneMpType::Unknown,
        ] {
            testing::into_scene(&mut world, host, testing::SINGLE_PLAYER_ROOM, mp_type);
            let judged = host_judges(&world, HOST, GUEST, &card(&[]), NOW);
            assert_eq!(judged, Judgement::Accept, "{mp_type:?}");
            assert_eq!(mp_mode_available(&world, host), Ok(()), "{mp_type:?}");
        }
    }

    #[test]
    fn a_closed_scene_makes_the_mp_mode_of_its_worlds_host_unavailable() {
        let (registry, mut world, host) = host_world();
        testing::into_firmament(&mut world, host);
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        world.get_mut::<ScenePresence>(guest).unwrap().scene_id = testing::FIRMAMENT;
        let locked = Retcode::MP_SCENE_MP_IS_LOCKED_FIRMAMENT;
        let closed = MpRefusal { retcode: locked, params: Vec::new() };

        assert_eq!(mp_mode_available(&world, host), Err(closed));
        assert_eq!(apply(&world, host, GUEST), Err(locked));
        assert_eq!(mp_mode_available(&world, guest), Ok(()));

        testing::open_firmament(&mut world, host);
        assert_eq!(mp_mode_available(&world, host), Ok(()));
    }

    #[test]
    fn a_full_world_refuses_only_an_enter_freely_host_with_allow_enter_player_full() {
        let (registry, mut world, _) = host_world();
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_FREELY);
        for uid in [30001, 30002] {
            testing::player(&mut world, &registry, Uid(uid), SceneKind::BigWorld);
        }

        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[]), NOW),
            Judgement::Accept
        );
        let until = UnixMillis(NOW.0 + 1);
        world
            .get_resource_or_init::<AllowedGuests>()
            .allow(Uid(30003), until);
        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[]), NOW),
            Judgement::Refuse(Reason::ALLOW_ENTER_PLAYER_FULL)
        );
        let later = UnixMillis(NOW.0 + 1);
        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[]), later),
            Judgement::Accept
        );

        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_AFTER_APPLY);
        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[]), NOW),
            Judgement::AskHost
        );
    }

    #[test]
    fn a_host_in_a_match_refuses_with_host_in_match_before_the_full_world_and_its_setting() {
        let (registry, mut world, host) = host_world();
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_FREELY);
        world
            .entity_mut(host)
            .insert(MatchState::Starting { target: MatchTarget::MpPlay(1), params: Vec::new() });
        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[]), NOW),
            Judgement::Refuse(Reason::HOST_IN_MATCH)
        );
        for uid in [30001, 30002, 30003] {
            testing::player(&mut world, &registry, Uid(uid), SceneKind::BigWorld);
        }

        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[]), NOW),
            Judgement::Refuse(Reason::HOST_IN_MATCH)
        );

        world.entity_mut(host).insert(MatchState::Idle);
        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[]), NOW),
            Judgement::Refuse(Reason::ALLOW_ENTER_PLAYER_FULL)
        );
    }

    #[test]
    fn a_host_above_the_cards_world_level_refuses_after_the_scene_and_before_the_match() {
        let (_, mut world, host) = host_world();
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_FREELY);
        set_prop(&mut world, host, PlayerProp::WorldLevel, 5);
        let lower = OnlinePlayerInfo { world_level: 4, ..OnlinePlayerInfo::default() };
        let level = OnlinePlayerInfo { world_level: 5, ..OnlinePlayerInfo::default() };
        let world_level_lower = Judgement::Refuse(Reason::WORLD_LEVEL_LOWER_THAN_HOST);
        assert_eq!(
            host_judges(&world, HOST, GUEST, &lower, NOW),
            world_level_lower
        );
        assert_eq!(
            host_judges(&world, HOST, GUEST, &level, NOW),
            Judgement::Accept
        );

        world
            .entity_mut(host)
            .insert(MatchState::Starting { target: MatchTarget::MpPlay(1), params: Vec::new() });
        assert_eq!(
            host_judges(&world, HOST, GUEST, &lower, NOW),
            world_level_lower
        );

        world.get_mut::<ScenePresence>(host).unwrap().kind = SceneKind::Dungeon;
        assert_eq!(
            host_judges(&world, HOST, GUEST, &lower, NOW),
            Judgement::Refuse(Reason::SCENE_CANNOT_ENTER)
        );
    }

    /// An applicant card blocking `blacklist`, at world level 0 like the test host.
    fn card(blacklist: &[u32]) -> OnlinePlayerInfo {
        OnlinePlayerInfo {
            blacklist_uid_list: blacklist.to_vec(),
            ..OnlinePlayerInfo::default()
        }
    }

    const BLACKLISTED: Judgement = Judgement::Refuse(Reason::PLAYER_IN_BLACKLIST);

    #[test]
    fn an_applicant_whose_card_blocks_anyone_in_the_world_is_refused() {
        let (registry, mut world, _) = host_world();
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_FREELY);
        testing::player(&mut world, &registry, Uid(30001), SceneKind::BigWorld);

        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[HOST.0]), NOW),
            BLACKLISTED
        );
        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[30001]), NOW),
            BLACKLISTED
        );
        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[30002]), NOW),
            Judgement::Accept
        );
    }

    #[test]
    fn the_blacklist_refuses_after_the_host_lookup_and_before_the_scene_and_slots() {
        let (_, mut world, host) = host_world();
        let blocks_host = [HOST.0];
        assert_eq!(
            host_judges(&world, Uid(40001), GUEST, &card(&blocks_host), NOW),
            Judgement::Refuse(Reason::PLAYER_NOT_IN_PLAYER_WORLD)
        );

        world.get_mut::<ScenePresence>(host).unwrap().kind = SceneKind::Dungeon;
        let until = UnixMillis(NOW.0 + 1);
        let mut allowed = world.get_resource_or_init::<AllowedGuests>();
        for uid in [30001, 30002, 30003] {
            allowed.allow(Uid(uid), until);
        }

        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&blocks_host), NOW),
            BLACKLISTED
        );
    }

    #[cfg(feature = "feature-social")]
    #[test]
    fn a_host_who_blocks_the_applicant_refuses_with_blacklist() {
        let (_, mut world, host) = host_world();
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_FREELY);
        testing::block(&mut world, host, &[GUEST.0]);

        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[]), NOW),
            BLACKLISTED
        );
        assert_eq!(
            host_judges(&world, HOST, Uid(40001), &card(&[]), NOW),
            Judgement::Accept
        );
    }

    #[cfg(feature = "feature-social")]
    #[test]
    fn a_player_in_the_hosts_world_who_blocks_the_applicant_refuses_it() {
        let (registry, mut world, _) = host_world();
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_AFTER_APPLY);
        let member = testing::player(&mut world, &registry, Uid(30001), SceneKind::BigWorld);
        testing::block(&mut world, member, &[GUEST.0]);

        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[]), NOW),
            BLACKLISTED
        );
        assert_eq!(
            host_judges(&world, HOST, Uid(40001), &card(&[]), NOW),
            Judgement::AskHost
        );
    }

    #[cfg(feature = "feature-social")]
    #[test]
    fn applying_to_a_player_you_block_is_refused_after_the_self_check() {
        let (_, mut world, host) = host_world();
        testing::block(&mut world, host, &[GUEST.0, HOST.0]);
        assert_eq!(apply(&world, host, HOST), Err(Retcode::FAIL));

        into_dungeon(&mut world, host, DungeonKind::Plot);
        let blacklisted = Err(Retcode::MP_PLAYER_IN_BLACKLIST);
        assert_eq!(apply(&world, host, GUEST), blacklisted);
        let matched = guest_can_still_join(&world, host, GUEST);
        assert_eq!(matched, Err(Retcode::MP_ENTER_MAIN_PLAYER_IN_PLOT));
        assert_eq!(
            apply(&world, host, Uid(40001)),
            Err(Retcode::MP_ENTER_MAIN_PLAYER_IN_PLOT)
        );
    }

    #[cfg(feature = "feature-social")]
    #[test]
    fn applying_to_a_player_you_block_is_refused_after_the_open_state_check() {
        let (_, mut world, host) = host_world();
        testing::block(&mut world, host, &[GUEST.0]);
        testing::close_co_op(&mut world);
        assert_eq!(apply(&world, host, GUEST), Err(Retcode::MP_OPEN_STATE_FAIL));

        open_shen_player_core::basic::open_state::set(&mut world, host, OPEN_STATE_MULTIPLAYER, 1);
        let blacklisted = Err(Retcode::MP_PLAYER_IN_BLACKLIST);
        assert_eq!(apply(&world, host, GUEST), blacklisted);
    }

    #[test]
    fn a_no_enter_host_refuses_a_blocked_applicant_with_blacklist() {
        let (_, mut world, _) = host_world();
        set_mp_setting(&mut world, HOST, MpSettingType::NO_ENTER);
        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[HOST.0]), NOW),
            BLACKLISTED
        );
        assert_eq!(
            host_judges(&world, HOST, GUEST, &card(&[]), NOW),
            Judgement::AskHost
        );
    }

    #[test]
    fn an_agreed_apply_counts_arrivals_before_allowances() {
        let (registry, mut world, _) = host_world();
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        let until = UnixMillis(NOW.0 + 60_000);
        let mut allowed = AllowedGuests::default();
        allowed.allow(Uid(30002), until);
        world.insert_resource(allowed);
        assert_eq!(agree_slots(&world, NOW), Ok(()));
        world
            .resource_mut::<AllowedGuests>()
            .allow(Uid(30003), until);
        assert_eq!(
            agree_slots(&world, NOW),
            Err(Retcode::MP_ALLOW_ENTER_PLAYER_FULL)
        );
        let mut allowed = world.resource_mut::<AllowedGuests>();
        assert!(allowed.reserve(Uid(30002), NOW, until));
        assert!(allowed.reserve(Uid(30003), NOW, until));
        assert_eq!(agree_slots(&world, NOW), Err(Retcode::MP_WORLD_IS_FULL));
    }

    #[test]
    fn a_host_whose_mp_mode_is_unavailable_takes_no_guests() {
        let (_, mut world, host) = host_world();
        assert_eq!(host_takes_guests(&world, host), Ok(()));

        into_dungeon(&mut world, host, DungeonKind::Plot);
        world.entity_mut(host).insert(LeavingWorld);
        let refused = Err(Retcode::MP_MODE_NOT_AVAILABLE);
        assert_eq!(host_takes_guests(&world, host), refused);
    }

    #[test]
    fn the_host_cannot_be_kicked() {
        let (registry, mut world, _) = host_world();
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        assert_eq!(can_kick(&world, HOST, HOST), Err(Retcode::FAIL));
        assert_eq!(can_kick(&world, GUEST, HOST), Err(Retcode::FAIL));
        assert_eq!(can_kick(&world, HOST, Uid(40001)), Err(Retcode::FAIL));
        assert!(can_kick(&world, HOST, GUEST).is_ok());
    }

    #[test]
    fn a_guest_entering_a_scene_cannot_be_kicked() {
        let (registry, mut world, _) = host_world();
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        world.entity_mut(guest).insert(LeavingWorld);
        assert_eq!(
            can_kick(&world, HOST, GUEST),
            Err(Retcode::MP_TARGET_PLAYER_IN_TRANSFER)
        );
    }

    #[test]
    fn a_guest_in_a_dungeon_cannot_be_kicked() {
        let (registry, mut world, _) = host_world();
        testing::player(&mut world, &registry, GUEST, SceneKind::Dungeon);
        assert_eq!(
            can_kick(&world, HOST, GUEST),
            Err(Retcode::DUNGEON_CANNOT_KICK)
        );
    }

    /// A reward point at `created` (unix seconds) that only `uid` may still take.
    fn reward_point(world: &mut World, config_id: u32, uid: Uid, created: u32) {
        let key = (GroupId(133002369), ConfigId(config_id));
        let mut points = world.get_resource_or_init::<RewardPoints>();
        points.create(key, &BTreeSet::from([uid]), created);
    }

    #[test]
    fn a_guest_a_reward_point_still_holds_cannot_be_kicked() {
        let (registry, mut world, _) = host_world();
        set_mode(&mut world, WorldMode::Multi);
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        reward_point(&mut world, 1, GUEST, NOW_S - 30);
        assert!(can_kick(&world, HOST, GUEST).is_ok());

        reward_point(&mut world, 2, GUEST, NOW_S - 29);
        let held = Err(Retcode::MP_GUEST_HAS_REWARD_REMAINED);
        assert_eq!(can_kick(&world, HOST, GUEST).map(|_| ()), held);
        assert_eq!(quit_mp(&world, NOW).map(|_| ()), held);

        let key = (GroupId(133002369), ConfigId(2));
        world.resource_mut::<RewardPoints>().interact(key, GUEST);
        assert!(can_kick(&world, HOST, GUEST).is_ok());
    }

    #[test]
    fn only_a_host_in_co_op_waits_for_its_guests_last_reward_point() {
        let (registry, mut world, _) = host_world();
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        let second = Uid(30002);
        testing::player(&mut world, &registry, second, SceneKind::BigWorld);
        reward_point(&mut world, 1, GUEST, NOW_S - 10);
        reward_point(&mut world, 2, second, NOW_S);
        reward_point(&mut world, 3, HOST, NOW_S + 60);
        assert_eq!(quit_mp_valid_time(&world, HOST), 0);

        set_mode(&mut world, WorldMode::Multi);
        assert_eq!(quit_mp_valid_time(&world, HOST), NOW_S + 30);
        assert_eq!(quit_mp_valid_time(&world, GUEST), 0);
    }

    #[test]
    fn a_guest_goes_back_and_a_host_of_a_multiplayer_world_goes_single() {
        let (registry, mut world, host) = host_world();
        assert_eq!(can_back(&world, host), Ok(Back::Stay));
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        assert_eq!(can_back(&world, host), Err(Retcode::MP_QUIT_MP_INVALID));
        set_mode(&mut world, WorldMode::Multi);
        assert_eq!(can_back(&world, host), Ok(Back::ToSingle));
        assert_eq!(can_back(&world, guest), Ok(Back::Home));
        world.entity_mut(guest).insert(LeavingWorld);
        assert_eq!(can_back(&world, guest), Err(Retcode::MP_QUIT_MP_INVALID));
        world.entity_mut(host).insert(LeavingWorld);
        assert_eq!(can_back(&world, host), Err(Retcode::MP_QUIT_MP_INVALID));
    }

    #[test]
    fn everyone_in_a_home_quits_it_with_back_my_world_the_owner_too() {
        let registry = testing::registry();
        let init = open_shen_ecs::prelude::WorldInit {
            owner: HOST,
            kind: WorldKind::Home,
            seed: 1,
            data: std::sync::Arc::new(crate::runtime::testing::fixture_pack()),
            now: NOW,
        };

        let mut world = registry.new_world(&init, &|_| {}).world;
        let envelope = open_shen_ecs::prelude::SaveEnvelope::default();
        let mut restore = |uid, role| {
            let restored = registry.restore_player(&mut world, uid, &envelope, role);
            restored.unwrap()
        };

        let owner = restore(HOST, open_shen_ecs::prelude::WorldRole::Owner);
        let visitor = restore(GUEST, open_shen_ecs::prelude::WorldRole::Guest);

        assert_eq!(can_back(&world, owner), Ok(Back::QuitHome));
        assert_eq!(can_back(&world, visitor), Ok(Back::QuitHome));
        world.entity_mut(visitor).insert(LeavingWorld);
        assert_eq!(can_back(&world, visitor), Err(Retcode::MP_QUIT_MP_INVALID));
    }

    #[test]
    fn a_lone_host_quits_now_unless_a_guest_is_on_the_way() {
        let (_, mut world, _) = host_world();
        set_mode(&mut world, WorldMode::Multi);
        assert_eq!(quit_mp(&world, NOW), Ok(QuitMp::Now));
        let mut allowed = world.get_resource_or_init::<AllowedGuests>();
        allowed.allow(GUEST, UnixMillis(NOW.0 + 60_000));
        allowed.reserve(GUEST, NOW, UnixMillis(NOW.0 + 60_000));
        assert_eq!(quit_mp(&world, NOW), Err(Retcode::MP_QUIT_MP_INVALID));
    }

    #[test]
    fn a_host_with_guests_quits_after_kicking_them_all_if_each_can_be_kicked() {
        let (registry, mut world, _) = host_world();
        set_mode(&mut world, WorldMode::Multi);
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        let second = Uid(30002);
        testing::player(&mut world, &registry, second, SceneKind::BigWorld);
        assert_eq!(
            quit_mp(&world, NOW),
            Ok(QuitMp::AfterKicking(vec![GUEST, second]))
        );
        let player = world.resource::<PlayerIndex>().get(second).unwrap();
        world.entity_mut(player).insert(LeavingWorld);
        assert_eq!(
            quit_mp(&world, NOW),
            Err(Retcode::MP_TARGET_PLAYER_IN_TRANSFER)
        );
    }
}
