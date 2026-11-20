//! Pure co-op checks on a world: who may apply, how a host answers, who may kick or go back.

use open_shen_ecs::prelude::{Entity, GameData, PlayerIndex, PlayerUid, World};
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::{is_open, prop};
use open_shen_player_quest::state::{QuestBook, QuestState, SubQuest};
use open_shen_proto::game::MpSettingType;
use open_shen_proto::game::player_apply_enter_mp_result_notify::Reason;
use open_shen_resources::{SubQuestRow, Table};
use open_shen_types::{Retcode, Uid, UnixMillis};
use open_shen_world_dungeon::def::DungeonKind;
use open_shen_world_dungeon::{DungeonScene, dungeon_of};
use open_shen_world_scene::enter::{LeavingWorld, in_dungeon, in_own_main_world, is_entering};
use open_shen_world_scene::world::{WorldMode, WorldState};

use super::admit::AllowedGuests;
use super::apply::Applying;

/// Official `OPEN_STATE_MULTIPLAYER`.
pub(crate) const OPEN_STATE_MULTIPLAYER: OpenStateId = OpenStateId(49);
/// Official `getMaxPlayerCount`.
pub(crate) const MAX_WORLD_PLAYERS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InFlight {
    Refused,
    Ignored,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Judgement {
    Refuse(Reason),
    Accept,
    AskHost,
}

/// What `BackMyWorldReq` does for a player allowed to send it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Back {
    Home,
    /// The host alone in its own world: nothing to do.
    Stay,
}

/// The applicant's side, in official `onPlayerApplyEnterMpReq` order; `host` is `None` for a probe.
pub(crate) fn guest_can_apply(
    world: &World,
    guest: Entity,
    host: Option<Uid>,
    in_flight: InFlight,
) -> Result<(), Retcode> {
    if !is_open(world, guest, OPEN_STATE_MULTIPLAYER) {
        return Err(Retcode::MP_OPEN_STATE_FAIL);
    }
    let uid = world.get::<PlayerUid>(guest).map(|uid| uid.0);
    if host.is_some() && host == uid {
        return Err(Retcode::FAIL);
    }
    if !in_own_main_world(world, guest) {
        return Err(if in_dungeon(world, guest) {
            Retcode::MP_PLAYER_IN_DUNGEON
        } else {
            Retcode::MP_NOT_IN_MY_WORLD
        });
    }
    if world.resource::<PlayerIndex>().len() > 1 {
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

/// Official `isBanMpModeDungeon`, its type bit mask `0x2004040000` by name.
const BAN_MP_MODE_DUNGEONS: [&str; 3] = [
    "DUNGEON_ROGUELIKE",
    "DUNGEON_ROGUE_DIARY",
    "DUNGEON_MIST_TRIAL",
];

/// Official `checkMpModeAvailability` as far as built: the dungeon and quest checks.
pub(crate) fn mp_mode_available(world: &World, player: Entity) -> bool {
    let dungeon = dungeon_of(world, player).and_then(|scene| world.get::<DungeonScene>(scene));
    let dungeon_blocks = dungeon.is_some_and(|dungeon| match &dungeon.def.kind {
        DungeonKind::Plot | DungeonKind::Dreamland => true,
        DungeonKind::Other(name) => BAN_MP_MODE_DUNGEONS.contains(&name.as_str()),
        _ => false,
    });

    let rows = &world.resource::<GameData>().0.quest().subs;
    let quests_block = world
        .get::<QuestBook>(player)
        .is_some_and(|book| quest_blocks_mp(book.quests(), rows));

    !dungeon_blocks && !quests_block
}

/// Official `PlayerQuestComp::checkMpModeAvailability`: a started `isMpBlock` sub quest refuses.
fn quest_blocks_mp<'q>(
    quests: impl IntoIterator<Item = &'q SubQuest>,
    rows: &Table<SubQuestRow>,
) -> bool {
    quests.into_iter().any(|quest| {
        quest.state == QuestState::Unfinished
            && rows.get(quest.id).is_some_and(|row| row.is_mp_block)
    })
}

/// The host's side of an apply; the blacklist and match checks are not built yet.
pub(crate) fn host_judges(world: &World, host: Uid, now: UnixMillis) -> Judgement {
    let player = world.resource::<PlayerIndex>().get(host);
    let owner = world.resource::<WorldState>().owner;
    let Some(player) = player.filter(|_| owner == host) else {
        return Judgement::Refuse(Reason::PLAYER_NOT_IN_PLAYER_WORLD);
    };
    if !in_own_main_world(world, player) {
        return Judgement::Refuse(Reason::SCENE_CANNOT_ENTER);
    }
    if players(world) + reserved(world, now) >= MAX_WORLD_PLAYERS {
        return Judgement::Refuse(Reason::MAX_PLAYER);
    }

    let setting = prop(world, player, PlayerProp::MpSettingType);
    match MpSettingType(i32::try_from(setting).unwrap_or_default()) {
        MpSettingType::ENTER_FREELY => Judgement::Accept,
        MpSettingType::ENTER_AFTER_APPLY => Judgement::AskHost,
        _ => Judgement::Refuse(Reason::PLAYER_CANNOT_ENTER_MP),
    }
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

/// Official `checkMyWorldEnterable` on the host: not leaving the world, not alone in a dungeon.
pub(crate) fn host_takes_guests(world: &World, host: Entity) -> Result<(), Retcode> {
    if world.get::<LeavingWorld>(host).is_some() {
        return Err(Retcode::MP_TARGET_ENTERING_OTHER);
    }
    if in_dungeon(world, host) && world.resource::<WorldState>().mode == WorldMode::Single {
        return Err(Retcode::MP_PLAYER_IN_DUNGEON);
    }
    Ok(())
}

/// Official `checkKickPlayer`; the target's entity when the kick may go ahead.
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

    Ok(player)
}

pub(crate) fn can_back(world: &World, player: Entity) -> Result<Back, Retcode> {
    let owner = world.resource::<WorldState>().owner;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) == Some(owner) {
        return match players(world) {
            1 => Ok(Back::Stay),
            _ => Err(Retcode::MP_QUIT_MP_INVALID),
        };
    }
    if is_entering(world, player) {
        return Err(Retcode::MP_QUIT_MP_INVALID);
    }

    Ok(Back::Home)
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
    use open_shen_ecs::prelude::Registry;
    use open_shen_types::QuestId;
    use open_shen_world_scene::enter::{LeavingWorld, ScenePresence};
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::coop::testing::{self, GUEST, HOST, NOW, into_dungeon, set_mp_setting};

    fn host_world() -> (std::sync::Arc<Registry>, World, Entity) {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        (registry, world, host)
    }

    fn apply(world: &World, player: Entity, host: Uid) -> Result<(), Retcode> {
        guest_can_apply(world, player, Some(host), InFlight::Refused)
    }

    #[test]
    fn mp_mode_stays_available_before_a_scene_in_co_op_and_in_another_world() {
        let (registry, mut world, host) = host_world();
        world.entity_mut(host).remove::<ScenePresence>();
        assert!(mp_mode_available(&world, host));

        world.entity_mut(host).insert(LeavingWorld);
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        assert!(mp_mode_available(&world, host));
        assert!(mp_mode_available(&world, guest));
    }

    #[test]
    fn a_plot_dreamland_or_banned_dungeon_makes_mp_mode_unavailable() {
        let (_, mut world, host) = host_world();
        into_dungeon(&mut world, host, DungeonKind::Fight);
        assert!(mp_mode_available(&world, host));

        let banned = [
            "DUNGEON_ROGUELIKE",
            "DUNGEON_ROGUE_DIARY",
            "DUNGEON_MIST_TRIAL",
        ]
        .map(|name| DungeonKind::Other(name.to_owned()));
        for kind in [DungeonKind::Plot, DungeonKind::Dreamland]
            .into_iter()
            .chain(banned)
        {
            into_dungeon(&mut world, host, kind.clone());
            assert!(!mp_mode_available(&world, host), "{kind:?}");
        }
    }

    #[test]
    fn a_started_mp_block_quest_makes_mp_mode_unavailable() {
        let row = |id: u32, is_mp_block: bool| SubQuestRow {
            id: QuestId(id),
            is_mp_block,
            ..SubQuestRow::default()
        };
        let rows = Table::from_rows("subs", vec![row(1, true), row(2, false)]).unwrap();
        let quest = |id: u32, state: QuestState| SubQuest {
            id: QuestId(id),
            state,
            ..SubQuest::default()
        };

        assert!(!quest_blocks_mp([], &rows));
        assert!(!quest_blocks_mp(&[quest(2, QuestState::Unfinished)], &rows));
        for state in [
            QuestState::Unstarted,
            QuestState::Finished,
            QuestState::Failed,
        ] {
            assert!(!quest_blocks_mp(&[quest(1, state)], &rows), "{state:?}");
        }
        assert!(quest_blocks_mp(&[quest(1, QuestState::Unfinished)], &rows));
        assert!(!quest_blocks_mp(&[quest(3, QuestState::Unfinished)], &rows));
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
    fn a_second_apply_in_flight_is_refused() {
        let (_, mut world, host) = host_world();
        let applying = Applying {
            host: GUEST,
            since: NOW,
        };
        world.entity_mut(host).insert(applying);
        assert_eq!(apply(&world, host, GUEST), Err(Retcode::MP_OTHER_ENTERING));
        let ignored = guest_can_apply(&world, host, Some(GUEST), InFlight::Ignored);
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
    fn no_enter_refuses_enter_freely_accepts_and_after_apply_asks() {
        let (_, mut world, _) = host_world();
        let cases = [
            (
                MpSettingType::NO_ENTER,
                Judgement::Refuse(Reason::PLAYER_CANNOT_ENTER_MP),
            ),
            (MpSettingType::ENTER_FREELY, Judgement::Accept),
            (MpSettingType::ENTER_AFTER_APPLY, Judgement::AskHost),
        ];
        for (setting, judged) in cases {
            set_mp_setting(&mut world, HOST, setting);
            assert_eq!(host_judges(&world, HOST, NOW), judged, "{setting:?}");
        }
    }

    #[test]
    fn a_host_outside_its_world_or_in_a_dungeon_refuses() {
        let (_, mut world, host) = host_world();
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_FREELY);
        assert_eq!(
            host_judges(&world, Uid(40001), NOW),
            Judgement::Refuse(Reason::PLAYER_NOT_IN_PLAYER_WORLD)
        );
        let presence = world.get_mut::<open_shen_world_scene::enter::ScenePresence>(host);
        presence.unwrap().kind = SceneKind::Dungeon;
        assert_eq!(
            host_judges(&world, HOST, NOW),
            Judgement::Refuse(Reason::SCENE_CANNOT_ENTER)
        );
    }

    #[test]
    fn a_full_world_refuses_with_max_player() {
        let (registry, mut world, _) = host_world();
        set_mp_setting(&mut world, HOST, MpSettingType::ENTER_FREELY);
        for uid in [30001, 30002] {
            testing::player(&mut world, &registry, Uid(uid), SceneKind::BigWorld);
        }
        assert_eq!(host_judges(&world, HOST, NOW), Judgement::Accept);
        let until = UnixMillis(NOW.0 + 1);
        world
            .get_resource_or_init::<AllowedGuests>()
            .allow(Uid(30003), until);
        assert_eq!(
            host_judges(&world, HOST, NOW),
            Judgement::Refuse(Reason::MAX_PLAYER)
        );
        let later = UnixMillis(NOW.0 + 1);
        assert_eq!(host_judges(&world, HOST, later), Judgement::Accept);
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

    #[test]
    fn a_guest_goes_back_and_a_host_only_alone() {
        let (registry, mut world, host) = host_world();
        assert_eq!(can_back(&world, host), Ok(Back::Stay));
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        assert_eq!(can_back(&world, host), Err(Retcode::MP_QUIT_MP_INVALID));
        assert_eq!(can_back(&world, guest), Ok(Back::Home));
        world.entity_mut(guest).insert(LeavingWorld);
        assert_eq!(can_back(&world, guest), Err(Retcode::MP_QUIT_MP_INVALID));
    }
}
