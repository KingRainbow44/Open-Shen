//! The all-dead prompt and its three options: revive at a way point, replay, give up.

pub mod points;

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::dungeon_player_die_notify::Entity as NotifyKiller;
use open_shen_proto::game::{
    DungeonDieOptionReq, DungeonPlayerDieNotify, PlayerDieType as ProtoDieType,
};
use open_shen_types::{
    EntityId, GadgetId, LifeState, MonsterId, PlayerDieType, PointId, Retcode, Uid, UnixMillis,
};
use open_shen_world_combat::{HpReason, Life, ReviveHp, ReviveRules, all_avatars_dead, revive};
use open_shen_world_group::challenge::strengthen_advice;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::{GroupMembers, MemberKind};
use open_shen_world_group::suite::{ChestRecords, RefreshRequest, SuiteRef, SuiteState};
use open_shen_world_group::{find_group, refresh};
use open_shen_world_scene::enter::{TransferDest, TransferReason, begin_transfer, can_transfer};
use open_shen_world_scene::team::on_field;
use tracing::{debug, warn};

use crate::def::PlayType;
use crate::enter::{Departure, QuitReason, RestartReason, quit, quit_request, restart};
use crate::error::DungeonError;
use crate::instance::{DungeonPhase, DungeonScene, dungeon_of, start_dest};
use crate::revive::points::{StepReviveHook, StoryRevive};

const REVIVE_WAIT_TIME: &str = "CONST_VALUE_DUNGEON_REVIVE_WAIT_TIME";
/// The 7.2 value, for a pack without the row.
const DEFAULT_REVIVE_WAIT_SECS: u32 = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReviveState {
    pub used: u32,
    /// Set while the whole team lies dead.
    pub dead_since: Option<UnixMillis>,
}

/// From the all-dead death.
///
/// Named apart from world-combat's `DieInfo`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DungeonDeath {
    pub die_type: PlayerDieType,
    pub murderer: Option<EntityId>,
    pub killer: Option<Killer>,
}

/// The murderer's config id, which the die prompt names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Killer {
    Monster(MonsterId),
    Gadget(GadgetId),
}

impl Killer {
    const fn notify_entity(self) -> NotifyKiller {
        match self {
            Self::Monster(id) => NotifyKiller::MonsterId(id.0),
            Self::Gadget(id) => NotifyKiller::GadgetId(id.0),
        }
    }
}

/// Base `PlayerDieOption`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DieOption {
    Revive,
    Replay,
    Cancel(Departure),
}

impl DieOption {
    pub const fn from_req(req: &DungeonDieOptionReq) -> Option<Self> {
        match req.die_option.0 {
            1 => Some(Self::Replay),
            2 => Some(Self::Cancel(Departure::from_flag(req.is_quit_immediately))),
            3 => Some(Self::Revive),
            _ => None,
        }
    }
}

/// What the die prompt shows.
pub fn revives_used(instance: &DungeonScene) -> u32 {
    instance.revive.values().map(|state| state.used).sum()
}

/// One pool for the whole instance.
pub fn revives_left(instance: &DungeonScene) -> u32 {
    instance
        .def
        .revive
        .max
        .saturating_sub(revives_used(instance))
}

/// Seconds the revive prompt waits.
///
/// The row's interval is the real cooldown.
fn revive_wait_secs(world: &World) -> u32 {
    world
        .resource::<GameData>()
        .0
        .item()
        .const_values
        .u32(REVIVE_WAIT_TIME)
        .unwrap_or(DEFAULT_REVIVE_WAIT_SECS)
}

/// The seam calls it when a player's whole team died.
///
/// A repeat before the revive is ignored.
pub fn on_all_dead(world: &mut World, scene: Entity, uid: Uid, death: DungeonDeath) {
    let now = world.resource::<WallClock>().now();
    let wait_time = revive_wait_secs(world);
    let Some(mut instance) = world.get_mut::<DungeonScene>(scene) else {
        return;
    };

    if matches!(
        instance.phase,
        DungeonPhase::Settled(_) | DungeonPhase::Closing(_)
    ) {
        quit_all_died(world, uid);
        return;
    }

    if instance.phase != DungeonPhase::Running {
        return;
    }

    let state = instance.revive.entry(uid).or_default();
    if state.dead_since.is_some() {
        return;
    }

    state.dead_since = Some(now);
    let mut notify = DungeonPlayerDieNotify {
        revive_count: revives_used(&instance),
        wait_time,
        dungeon_id: instance.def.id.0,
        die_type: ProtoDieType(death.die_type.code() as i32),
        murderer_entity_id: death.murderer.map_or(0, EntityId::raw),
        entity: death.killer.map(Killer::notify_entity),
        ..DungeonPlayerDieNotify::default()
    };

    let source_name = instance.def.id.0.to_string();

    let evt = ScriptEvent {
        uid: Some(uid),
        source_name,
        ..ScriptEvent::default()
    };

    let event = GroupEvent::new(
        EventType::DungeonAllAvatarDie,
        GroupTarget::Scene(scene),
        evt,
    );
    raise(world, event);
    notify.strengthen_point_data_map = strengthen_advice(world, scene, uid);
    send(world, Recipient::Player(uid), notify);
}

/// Quits the dungeon with `ALL_DIED` once the run is settled.
fn quit_all_died(world: &mut World, uid: Uid) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    if let Err(error) = quit(world, player, QuitReason::AllDied) {
        warn!("{uid}'s all-dead quit failed: {error}");
    }
}

/// For a team with HP left: no prompt, no revive spent, no HP restored.
pub fn revive_by_slip(
    world: &mut World,
    player: Entity,
    die_type: PlayerDieType,
) -> Result<(), DungeonError> {
    let scene = dungeon_of(world, player).ok_or(DungeonError::NotInDungeon)?;
    let uid = world
        .get::<PlayerUid>(player)
        .ok_or(DungeonError::NotInDungeon)?
        .0;
    let instance = world
        .get::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    let id = instance.def.id;
    let dest = revive_dest(world, player, scene, instance, slip_revive_point(instance));
    let point = match dest {
        TransferDest::Point { point_id, .. } => Some(point_id),
        _ => None,
    };

    let peer = instance
        .players
        .iter()
        .position(|other| *other == uid)
        .unwrap_or_default();
    if let Some(point_id) = point {
        refresh_point_groups(world, scene, point_id);
    }

    let evt = ScriptEvent {
        uid: Some(uid),
        source_name: id.0.to_string(),
        param1: i64::try_from(peer).unwrap_or_default(),
        param2: point.map_or(0, |point| i64::from(point.0)),
        param3: i64::from(die_type.code()),
        ..ScriptEvent::default()
    };

    let event = GroupEvent::new(
        EventType::DungeonAvatarSlipDie,
        GroupTarget::Scene(scene),
        evt,
    );
    raise(world, event);
    begin_transfer(world, player, dest, TransferReason::Revival)
        .map_err(|retcode| DungeonError::Refused(id, retcode))?;
    debug!("{uid} slipped back in dungeon {id} at {point:?}");

    Ok(())
}

/// The newest way or slip point by activation second, the slip point on a tie.
///
/// A quest's spot goes before it, and none sends the player back to the run's start.
pub(crate) fn slip_revive_point(instance: &DungeonScene) -> Option<PointId> {
    let way = instance.way_points.last();
    let slip = instance.slip_points.last();
    if way.is_some() && slip.is_some() && instance.way_stamp > instance.slip_stamp {
        return way.copied();
    }

    slip.or(way).copied()
}

/// `Replay` restarts and `Cancel` gives up.
///
/// `Revive` is refused with no revive left or too early.
pub fn die_option(
    world: &mut World,
    player: Entity,
    option: DieOption,
) -> Result<(), DungeonError> {
    match option {
        DieOption::Revive => revive_on_way_point(world, player),
        DieOption::Replay => restart(world, player, RestartReason::DieRetry).map(|_| ()),
        DieOption::Cancel(departure) => {
            quit_request(world, player, departure, QuitReason::DieOption)
        }
    }
}

fn revive_on_way_point(world: &mut World, player: Entity) -> Result<(), DungeonError> {
    let scene = dungeon_of(world, player).ok_or(DungeonError::NotInDungeon)?;
    let uid = world
        .get::<PlayerUid>(player)
        .ok_or(DungeonError::NotInDungeon)?
        .0;
    check_revive(world, player, scene, uid)?;

    let instance = world
        .get::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    let id = instance.def.id;
    let newest = instance.way_points.last().copied();
    let dest = revive_dest(world, player, scene, instance, newest);
    if let TransferDest::Point { point_id, .. } = &dest {
        refresh_point_groups(world, scene, *point_id);
    }

    revive_dead_avatars(world, player);
    if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
        let state = instance.revive.entry(uid).or_default();
        state.used += 1;
        state.dead_since = None;
    }

    begin_transfer(world, player, dest, TransferReason::DungeonReviveOnWaypoint)
        .map_err(|retcode| DungeonError::Refused(id, retcode))?;
    let evt = ScriptEvent {
        uid: Some(uid),
        source_name: id.0.to_string(),
        ..ScriptEvent::default()
    };

    raise(
        world,
        GroupEvent::new(EventType::DungeonRevive, GroupTarget::Scene(scene), evt),
    );
    debug!("{uid} revived in dungeon {id}");

    Ok(())
}

fn check_revive(
    world: &World,
    player: Entity,
    scene: Entity,
    uid: Uid,
) -> Result<(), DungeonError> {
    let now = world.resource::<WallClock>().now();
    let instance = world
        .get::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    let id = instance.def.id;
    let refuse = |retcode| Err(DungeonError::Refused(id, retcode));
    let settled = matches!(
        instance.phase,
        DungeonPhase::Settled(_) | DungeonPhase::Closing(_)
    );
    if settled && instance.def.revive.ban_after_settle {
        return refuse(Retcode::CUR_DUNGEON_SETTLED);
    }

    if revives_left(instance) == 0 {
        return refuse(Retcode::DUNGEON_REVIVE_EXCEED_MAX_COUNT);
    }

    if !all_avatars_dead(world, player) {
        return refuse(Retcode::FAIL);
    }

    let state = instance.revive.get(&uid).copied().unwrap_or_default();
    let cooling = state
        .dead_since
        .is_none_or(|since| now < since.saturating_add(instance.def.revive.interval));
    if cooling {
        return refuse(Retcode::DUNGEON_REVIVE_FAIL);
    }

    can_transfer(world, player).or_else(refuse)
}

/// The running step's spot, else the story's, else the newest point, else the run's start.
fn revive_dest(
    world: &World,
    player: Entity,
    scene: Entity,
    instance: &DungeonScene,
    newest: Option<PointId>,
) -> TransferDest {
    let scene_id = instance.def.scene_id;
    let step = world
        .get_resource::<StepReviveHook>()
        .and_then(|hook| hook.0)
        .and_then(|step_revive| step_revive(world, player, instance.def.id));
    if let Some(StoryRevive { pos, rot }) = step.or(instance.story_revive) {
        return TransferDest::Pos { scene_id, pos, rot: Some(rot) };
    }

    match newest {
        Some(point_id) => TransferDest::Point { scene_id, point_id },
        None => start_dest(world, scene, scene_id),
    }
}

/// Each loaded group of the point still holding a monster.
fn refresh_point_groups(world: &mut World, scene: Entity, point_id: PointId) {
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return;
    };

    if instance.multi_player {
        return;
    }

    let scene_id = instance.def.scene_id;
    let group_ids = world
        .resource::<GameData>()
        .0
        .scene()
        .points
        .get(&scene_id)
        .and_then(|points| points.get(point_id))
        .map(|point| point.group_ids.clone())
        .unwrap_or_default();

    for group_id in group_ids {
        let Some(group) = find_group(world, scene, group_id) else {
            debug!("revive point {point_id:?} names group {group_id:?}, not loaded");
            continue;
        };

        let has_monster = world
            .get::<GroupMembers>(group)
            .is_some_and(|members| members.of_kind(MemberKind::Monster).next().is_some());
        if !has_monster {
            continue;
        }

        let suite = match world.get::<SuiteState>(group).map_or(0, |state| state.main) {
            0 => SuiteRef::Next,
            main => SuiteRef::Index(main),
        };

        let request = RefreshRequest {
            suite,
            exclude_current: false,
            chest_records: ChestRecords::Keep,
        };

        if let Err(error) = refresh(world, group, request) {
            warn!("revive point {point_id:?} refresh of group {group_id:?} refused: {error}");
        }
    }
}

/// Full in a trial avatar dungeon, else the hurt revive percent.
fn revive_ratio(world: &World, play: PlayType) -> f32 {
    if play == PlayType::TrialAvatar {
        return 1.0;
    }
    world
        .get_resource::<ReviveRules>()
        .copied()
        .unwrap_or_default()
        .hurt_revive_hp_percent
        / 100.0
}

/// Every dead field avatar of the player back at the dungeon's revive HP.
pub(crate) fn revive_dead_avatars(world: &mut World, player: Entity) {
    let play = dungeon_of(world, player)
        .and_then(|scene| world.get::<DungeonScene>(scene))
        .map_or(PlayType::None, |instance| instance.def.play);
    let ratio = revive_ratio(world, play);

    for avatar in on_field(world, player) {
        let dead = world
            .get::<Life>(avatar)
            .is_some_and(|life| life.state == LifeState::Dead);
        if dead
            && let Err(error) = revive(world, avatar, ReviveHp::Ratio(ratio), HpReason::AddRevive)
        {
            debug!("{avatar} not revived: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use open_shen_proto::game::{
        DungeonDieOptionReq, DungeonDieOptionRsp, DungeonWayPointActivateReq,
        DungeonWayPointActivateRsp, EnterType, PlayerDieOption, PlayerEnterSceneNotify,
        PlayerQuitDungeonReq, PlayerQuitDungeonRsp, StrengthenPointData,
    };

    use open_shen_types::{AbilityHash, ConfigId, DungeonId, UnixMillis, Vec3};
    use open_shen_world_ability::{
        AppliedModifier, InstancedAbilityId, InstancedModifierId, ModifierScope, Modifiers,
        apply_modifier, dynamic_value, key_hash, set_server_global_value,
    };
    use open_shen_world_group::challenge::StrengthenAdviceHook;
    use open_shen_world_group::find_group;
    use open_shen_world_group::records::GroupRecords;
    use open_shen_world_group::remove_by_config;
    use open_shen_world_group::spawn::RemoveMode;
    use open_shen_world_group::suite::set_suite;
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::scene::tags::{SceneTagOp, TagOp, set_scene_tag};
    use open_shen_world_scene::team::entities::{mp_level, team_entity};

    use super::*;
    use crate::enter::{EnterPlan, enter};
    use crate::events::DungeonLeft;
    use crate::instance::StoryArrivalHook;
    use crate::instance::pass::PassInput;
    use crate::instance::pass_input;
    use crate::revive::points::set_story_revive;
    use crate::settle::{DungeonOutcome, DungeonSettled, FailReason};
    use crate::testing::*;

    fn all_dead(harness: &mut Harness, uid: Uid) {
        harness.kill_team(uid);
        let scene = harness.dungeon_scene().unwrap();
        let death = DungeonDeath {
            die_type: PlayerDieType::KillByMonster,
            murderer: None,
            killer: None,
        };

        on_all_dead(&mut harness.world, scene, uid, death);
        harness.settle();
    }

    fn revive_req() -> DungeonDieOptionReq {
        DungeonDieOptionReq {
            die_option: PlayerDieOption::OPT_REVIVE,
            ..DungeonDieOptionReq::default()
        }
    }

    fn revive(harness: &mut Harness) -> i32 {
        let rsp: DungeonDieOptionRsp = harness.request(OWNER, revive_req());
        rsp.retcode
    }

    fn field_hp(harness: &Harness) -> Vec<f32> {
        let player = harness.player(OWNER);
        on_field(&harness.world, player)
            .into_iter()
            .map(|avatar| harness.hp(avatar))
            .collect()
    }

    #[test]
    fn the_die_notify_and_option_count_the_revives_used_and_wait_the_const_time() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        all_dead(&mut harness, OWNER);
        harness.advance(Duration::from_secs(10));
        let rsp: DungeonDieOptionRsp = harness.request(OWNER, revive_req());
        harness.arrive(OWNER);
        all_dead(&mut harness, OWNER);

        let sent = harness.sent::<DungeonPlayerDieNotify>();
        assert_eq!(sent[0].0, Recipient::Player(OWNER));
        assert_eq!((sent[0].1.revive_count, sent[0].1.wait_time), (0, 30));
        assert_eq!(sent[0].1.dungeon_id, FIGHT.0);
        assert_eq!((rsp.retcode, rsp.revive_count), (0, 1));
        assert_eq!(sent[1].1.revive_count, 1);
    }

    #[test]
    fn the_die_notify_names_the_murderer_and_its_monster() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);
        harness.kill_team(OWNER);
        let murderer = EntityId::from_raw(0x1000_0001);
        let death = DungeonDeath {
            die_type: PlayerDieType::KillByMonster,
            murderer: Some(murderer),
            killer: Some(Killer::Monster(MonsterId(21_010_101))),
        };

        on_all_dead(&mut harness.world, scene, OWNER, death);
        harness.settle();

        let sent = harness.sent::<DungeonPlayerDieNotify>();
        assert_eq!(sent[0].1.murderer_entity_id, murderer.raw());
        assert_eq!(sent[0].1.entity, Some(NotifyKiller::MonsterId(21_010_101)));
    }

    /// One bar naming the dungeon scene and the player it was asked for.
    fn scene_advice(world: &World, scene: Entity, uid: Uid) -> BTreeMap<u32, StrengthenPointData> {
        let Some(instance) = world.get::<DungeonScene>(scene) else {
            return BTreeMap::new();
        };
        let point = StrengthenPointData {
            base_point: instance.def.id.0,
            cur_point: uid.0,
            ..StrengthenPointData::default()
        };

        [(4, point)].into()
    }

    #[test]
    fn the_die_notify_carries_the_strengthen_advice_for_its_player() {
        let mut harness = Harness::new();
        let hook = StrengthenAdviceHook(Some(scene_advice));
        harness.world.insert_resource(hook);
        harness.enter(OWNER, FIGHT);

        all_dead(&mut harness, OWNER);

        let sent = harness.sent::<DungeonPlayerDieNotify>();
        let map = &sent[0].1.strengthen_point_data_map;
        let bars: Vec<_> = map
            .iter()
            .map(|(kind, point)| (*kind, point.base_point, point.cur_point))
            .collect();
        assert_eq!(bars, [(4, FIGHT.0, OWNER.0)]);
    }

    #[test]
    fn a_repeated_all_dead_report_is_ignored() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        all_dead(&mut harness, OWNER);
        let first = harness.instance().revive[&OWNER].dead_since;
        harness.advance(Duration::from_secs(5));

        let scene = harness.dungeon_scene().unwrap();
        let death = DungeonDeath {
            die_type: PlayerDieType::KillByMonster,
            murderer: None,
            killer: None,
        };

        on_all_dead(&mut harness.world, scene, OWNER, death);
        harness.settle();

        assert_eq!(harness.sent::<DungeonPlayerDieNotify>().len(), 1);
        assert_eq!(harness.instance().revive[&OWNER].dead_since, first);
    }

    #[test]
    fn revive_is_refused_inside_the_interval() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        all_dead(&mut harness, OWNER);

        assert_eq!(revive(&mut harness), Retcode::DUNGEON_REVIVE_FAIL.0);
        harness.advance(Duration::from_secs(10));

        assert_eq!(revive(&mut harness), Retcode::SUCC.0);
    }

    fn settle_while_dead(harness: &mut Harness, dungeon: DungeonId) {
        let scene = harness.enter(OWNER, dungeon);
        all_dead(harness, OWNER);
        let failed = DungeonOutcome::Fail(FailReason::Script);
        crate::settle::settle(&mut harness.world, scene, failed);
        harness.settle();
        harness.advance(Duration::from_secs(10));
    }

    #[test]
    fn revive_after_the_settle_is_refused_where_the_row_bans_it() {
        let mut harness = Harness::new();
        settle_while_dead(&mut harness, BANNED);

        assert_eq!(revive(&mut harness), Retcode::CUR_DUNGEON_SETTLED.0);
        assert_eq!(harness.instance().revive[&OWNER].used, 0);
    }

    #[test]
    fn revive_after_the_settle_goes_through_where_the_row_allows_it() {
        let mut harness = Harness::new();
        settle_while_dead(&mut harness, FIGHT);

        assert_eq!(revive(&mut harness), Retcode::SUCC.0);
    }

    #[test]
    fn a_banned_row_still_revives_before_the_settle() {
        let mut harness = Harness::new();
        harness.enter(OWNER, BANNED);
        all_dead(&mut harness, OWNER);
        harness.advance(Duration::from_secs(10));

        assert_eq!(revive(&mut harness), Retcode::SUCC.0);
    }

    #[test]
    fn revive_is_refused_when_none_are_left() {
        let mut harness = Harness::new();
        harness.enter(OWNER, TRIAL);
        all_dead(&mut harness, OWNER);
        assert_eq!(revive(&mut harness), Retcode::SUCC.0);
        harness.arrive(OWNER);
        all_dead(&mut harness, OWNER);

        assert_eq!(
            revive(&mut harness),
            Retcode::DUNGEON_REVIVE_EXCEED_MAX_COUNT.0
        );
    }

    #[test]
    fn everyone_dead_without_revives_leaves_the_dungeon_running() {
        let mut harness = Harness::new();
        harness.enter(OWNER, DAILY);

        all_dead(&mut harness, OWNER);

        assert!(harness.events::<DungeonSettled>().is_empty());
        assert_eq!(harness.instance().phase, DungeonPhase::Running);
    }

    #[test]
    fn revive_is_refused_once_the_team_lives_again() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        all_dead(&mut harness, OWNER);
        let player = harness.player(OWNER);
        pass_input(&mut harness.world, player, PassInput::QuestFinished(QUEST));
        harness.advance(Duration::from_secs(10));

        assert_eq!(revive(&mut harness), Retcode::FAIL.0);
        assert_eq!(revives_used(harness.instance()), 0);
    }

    #[test]
    fn revive_counts_a_field_avatar_neither_alive_nor_dead_as_dead() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        all_dead(&mut harness, OWNER);
        let player = harness.player(OWNER);
        let first = on_field(&harness.world, player)[0];
        harness.world.get_mut::<Life>(first).unwrap().state = LifeState::Revive;
        harness.advance(Duration::from_secs(10));

        assert_eq!(revive(&mut harness), Retcode::SUCC.0);
    }

    #[test]
    fn a_refused_transfer_spends_no_revive() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        all_dead(&mut harness, OWNER);
        harness.advance(Duration::from_secs(10));
        let player = harness.player(OWNER);
        let born = TransferDest::Born { scene_id: DUNGEON_SCENE };
        begin_transfer(
            &mut harness.world,
            player,
            born,
            TransferReason::DungeonEnter,
        )
        .unwrap();

        assert_eq!(revive(&mut harness), Retcode::IN_TRANSFER.0);
        assert_eq!(revives_used(harness.instance()), 0);
        assert!(field_hp(&harness).iter().all(|hp| *hp == 0.0));
    }

    #[test]
    fn revive_restores_the_hurt_revive_percent_at_the_newest_way_point() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let way = DungeonWayPointActivateReq {
            way_point_id: WAY_POINT.0,
            ..DungeonWayPointActivateReq::default()
        };

        let rsp: DungeonWayPointActivateRsp = harness.request(OWNER, way);
        assert_eq!(rsp.retcode, 0);
        all_dead(&mut harness, OWNER);
        harness.advance(Duration::from_secs(10));

        assert_eq!(revive(&mut harness), Retcode::SUCC.0);

        assert_eq!(field_hp(&harness), [AVATAR_HP * 0.35, AVATAR_HP * 0.35]);
        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(entering.dest.pos, Vec3::new(40.0, 0.0, 40.0));
        assert_eq!(entering.reason, TransferReason::DungeonReviveOnWaypoint);
        assert_eq!(harness.instance().revive[&OWNER].used, 1);
    }

    #[test]
    fn a_trial_avatar_dungeon_revives_at_full_hp() {
        let mut harness = Harness::new();
        harness.enter(OWNER, TRIAL);
        all_dead(&mut harness, OWNER);

        assert_eq!(revive(&mut harness), Retcode::SUCC.0);

        assert_eq!(field_hp(&harness), [AVATAR_HP, AVATAR_HP]);
    }

    #[test]
    fn giving_up_at_once_fails_the_dungeon_and_quits() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        all_dead(&mut harness, OWNER);

        let req = DungeonDieOptionReq {
            die_option: PlayerDieOption::OPT_CANCEL,
            is_quit_immediately: true,
            ..DungeonDieOptionReq::default()
        };

        let rsp: DungeonDieOptionRsp = harness.request(OWNER, req);

        assert_eq!(rsp.retcode, 0);
        let settled = harness.events::<DungeonSettled>();
        let gave_up = DungeonOutcome::Fail(FailReason::Quit);
        assert_eq!(settled[0].result.outcome, gave_up);
        let left = harness.events::<DungeonLeft>();
        assert_eq!(left[0].reason, QuitReason::DieOption);
        assert_eq!(
            harness.entering(OWNER).unwrap().reason,
            TransferReason::DungeonQuit
        );
    }

    #[test]
    fn giving_up_not_at_once_fails_the_dungeon_and_leaves_on_the_fail_countdown() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        all_dead(&mut harness, OWNER);

        let req = DungeonDieOptionReq {
            die_option: PlayerDieOption::OPT_CANCEL,
            ..DungeonDieOptionReq::default()
        };

        let rsp: DungeonDieOptionRsp = harness.request(OWNER, req);

        assert_eq!(rsp.retcode, 0);
        let gave_up = DungeonPhase::Settled(DungeonOutcome::Fail(FailReason::Quit));
        assert_eq!(harness.instance().phase, gave_up);
        harness.advance(Duration::from_secs(3));
        assert!(harness.entering(OWNER).is_none());

        harness.advance(Duration::from_secs(17));

        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(entering.reason, TransferReason::DungeonQuit);
        let left = harness.events::<DungeonLeft>();
        assert_eq!(left[0].reason, QuitReason::CountdownElapsed);
    }

    // The 7.2 strengthen prompt's Leave Domain is this quit; it settles as a cancel.
    #[test]
    fn a_quit_request_with_the_whole_team_down_settles_as_cancelled() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        all_dead(&mut harness, OWNER);

        let req = PlayerQuitDungeonReq {
            is_quit_immediately: true,
            ..PlayerQuitDungeonReq::default()
        };

        let rsp: PlayerQuitDungeonRsp = harness.request(OWNER, req);

        assert_eq!(rsp.retcode, 0);
        let settled = harness.events::<DungeonSettled>();
        assert_eq!(settled[0].result.outcome, DungeonOutcome::Cancel);
        let left = harness.events::<DungeonLeft>();
        assert_eq!(left[0].reason, QuitReason::Client);
        assert_eq!(
            harness.entering(OWNER).unwrap().reason,
            TransferReason::DungeonQuit
        );
    }

    #[test]
    fn a_player_who_gave_up_and_came_back_gets_the_die_prompt_again() {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.enter_together(&[OWNER, GUEST], COOP);
        all_dead(&mut harness, OWNER);
        harness.advance(Duration::from_secs(10));
        let req = DungeonDieOptionReq {
            die_option: PlayerDieOption::OPT_CANCEL,
            ..DungeonDieOptionReq::default()
        };

        let rsp: DungeonDieOptionRsp = harness.request(OWNER, req);
        assert_eq!(rsp.retcode, 0);
        harness.arrive(OWNER);
        harness.enter(OWNER, COOP);

        all_dead(&mut harness, OWNER);

        assert_eq!(harness.sent::<DungeonPlayerDieNotify>().len(), 2);
        assert_eq!(revive(&mut harness), Retcode::DUNGEON_REVIVE_FAIL.0);
    }

    fn activate_by_script(harness: &mut Harness, point: PointId) {
        let scene = harness.dungeon_scene().unwrap();
        crate::revive::points::activate_check_point(&mut harness.world, scene, point).unwrap();
        harness.settle();
    }

    fn fall_into_the_void(harness: &mut Harness) -> Entity {
        let player = harness.player(OWNER);
        open_shen_world_combat::all_avatar_die(&mut harness.world, player, HpReason::SubAbyss)
            .unwrap();
        harness.settle();

        player
    }

    #[test]
    fn the_slip_revive_point_is_the_newest_of_both_lists_and_the_slip_point_on_a_tie() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        assert_eq!(slip_revive_point(harness.instance()), None);

        activate_by_script(&mut harness, WAY_POINT);
        assert_eq!(slip_revive_point(harness.instance()), Some(WAY_POINT));
        activate_by_script(&mut harness, SLIP_POINT);
        activate_by_script(&mut harness, LATER_WAY_POINT);
        assert_eq!(slip_revive_point(harness.instance()), Some(SLIP_POINT));
        harness.advance(Duration::from_secs(1));
        activate_by_script(&mut harness, WAY_POINT);

        assert_eq!(slip_revive_point(harness.instance()), Some(WAY_POINT));
    }

    #[test]
    fn a_slip_revive_moves_the_team_to_the_slip_point_without_a_prompt_or_a_revive() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        harness.load_settle_group();
        activate_by_script(&mut harness, SLIP_POINT);
        let player = fall_into_the_void(&mut harness);
        harness.sequence();

        revive_by_slip(&mut harness.world, player, PlayerDieType::Abyss).unwrap();
        harness.settle();

        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(entering.dest.pos, SLIP_TRAN_POS);
        assert_eq!(entering.reason, TransferReason::Revival);
        let slip = format!("7 slip 0 {} {}", SLIP_POINT.0, PlayerDieType::Abyss.code());
        assert_eq!(harness.sequence(), [slip]);
        assert!(harness.sent::<DungeonPlayerDieNotify>().is_empty());
        assert_eq!(revives_used(harness.instance()), 0);
    }

    #[test]
    fn a_slip_revive_arrives_alive_a_tenth_of_max_hp_down() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = fall_into_the_void(&mut harness);

        revive_by_slip(&mut harness.world, player, PlayerDieType::Abyss).unwrap();
        harness.arrive(OWNER);

        let entered = harness.world.get::<ScenePresence>(player);
        assert_eq!(entered.unwrap().scene_id, DUNGEON_SCENE);
        assert_eq!(field_hp(&harness), [AVATAR_HP * 0.9, AVATAR_HP * 0.9]);

        for avatar in on_field(&harness.world, player) {
            let life = harness.world.get::<Life>(avatar).unwrap();
            assert_eq!(life.state, LifeState::Alive);
        }
    }

    /// Enters where a quest's point put the player, off the born point.
    fn enter_at_a_quest_point(harness: &mut Harness) -> Vec3 {
        let at = Vec3::new(30.0, 1.0, 30.0);
        let plan = EnterPlan {
            dungeon_id: FIGHT,
            entry_point: Some((BIG_WORLD, ENTRANCE)),
            arrival: Some((at, Vec3::ZERO)),
            players: vec![harness.player(OWNER)],
        };
        enter(&mut harness.world, plan).unwrap();
        harness.settle();
        harness.arrive(OWNER);

        at
    }

    #[test]
    fn a_retry_starts_over_where_the_run_was_entered() {
        let mut harness = Harness::new();
        let at = enter_at_a_quest_point(&mut harness);
        let player = harness.player(OWNER);

        for _ in 0..2 {
            all_dead(&mut harness, OWNER);
            die_option(&mut harness.world, player, DieOption::Replay).unwrap();

            assert_eq!(harness.entering(OWNER).unwrap().dest.pos, at);
            harness.settle();
            harness.arrive(OWNER);
        }
    }

    const NEXT_SPOT: Vec3 = Vec3::new(60.0, 2.0, 60.0);

    /// Lets the story go on at `NEXT_SPOT` while the run entered at a quest's point still goes.
    fn story_goes_on(harness: &mut Harness) {
        enter_at_a_quest_point(harness);
        let next_spot = |_: &World, _: Entity| Some((NEXT_SPOT, Vec3::ZERO));
        let hook = StoryArrivalHook(Some(next_spot));
        harness.world.insert_resource(hook);
    }

    #[test]
    fn a_retry_starts_over_where_the_story_stands_by_then() {
        let mut harness = Harness::new();
        story_goes_on(&mut harness);
        all_dead(&mut harness, OWNER);
        let player = harness.player(OWNER);

        die_option(&mut harness.world, player, DieOption::Replay).unwrap();

        assert_eq!(harness.entering(OWNER).unwrap().dest.pos, NEXT_SPOT);
    }

    #[test]
    fn a_slip_before_any_point_goes_back_where_the_story_stands_by_then() {
        let mut harness = Harness::new();
        story_goes_on(&mut harness);
        let player = fall_into_the_void(&mut harness);

        revive_by_slip(&mut harness.world, player, PlayerDieType::Abyss).unwrap();

        assert_eq!(harness.entering(OWNER).unwrap().dest.pos, NEXT_SPOT);
    }

    #[test]
    fn a_revive_before_any_way_point_is_where_the_run_was_entered() {
        let mut harness = Harness::new();
        let at = enter_at_a_quest_point(&mut harness);
        all_dead(&mut harness, OWNER);
        harness.advance(Duration::from_secs(10));

        assert_eq!(revive(&mut harness), Retcode::SUCC.0);

        assert_eq!(harness.entering(OWNER).unwrap().dest.pos, at);
    }

    #[test]
    fn a_slip_before_any_point_goes_back_where_the_run_was_entered() {
        let mut harness = Harness::new();
        let at = enter_at_a_quest_point(&mut harness);
        let player = fall_into_the_void(&mut harness);

        revive_by_slip(&mut harness.world, player, PlayerDieType::Abyss).unwrap();

        assert_eq!(harness.entering(OWNER).unwrap().dest.pos, at);
    }

    #[test]
    fn a_slip_revive_with_no_point_activated_goes_to_the_born_point() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = fall_into_the_void(&mut harness);

        revive_by_slip(&mut harness.world, player, PlayerDieType::Abyss).unwrap();

        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(entering.dest.pos, Vec3::new(10.0, 0.0, 10.0));
    }

    fn set_story(harness: &mut Harness) {
        set_story_revive(&mut harness.world, DUNGEON_SCENE, STORY);
    }

    /// Where the revive option takes a fallen team.
    fn revived_at(harness: &mut Harness) -> (Vec3, Vec3) {
        all_dead(harness, OWNER);
        harness.advance(Duration::from_secs(10));
        assert_eq!(revive(harness), Retcode::SUCC.0);
        let dest = harness.entering(OWNER).unwrap().dest;
        assert_eq!(dest.scene_id, DUNGEON_SCENE);

        (dest.pos, dest.rot)
    }

    /// Where a team with HP left lands after the void.
    fn slipped_to(harness: &mut Harness) -> Vec3 {
        let player = fall_into_the_void(harness);
        revive_by_slip(&mut harness.world, player, PlayerDieType::Abyss).unwrap();

        harness.entering(OWNER).unwrap().dest.pos
    }

    #[test]
    fn a_story_spot_set_after_a_way_point_is_where_the_fallen_get_up() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        activate_by_script(&mut harness, WAY_POINT);
        set_story(&mut harness);

        assert_eq!(revived_at(&mut harness), (STORY.pos, STORY.rot));
    }

    #[test]
    fn a_slip_goes_back_to_the_story_spot_and_names_no_point() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        harness.load_settle_group();
        activate_by_script(&mut harness, SLIP_POINT);
        set_story(&mut harness);
        harness.sequence();

        assert_eq!(slipped_to(&mut harness), STORY.pos);

        harness.settle();
        let slip = format!("7 slip 0 0 {}", PlayerDieType::Abyss.code());
        assert_eq!(harness.sequence(), [slip]);
    }

    const STEP: StoryRevive = StoryRevive {
        pos: Vec3::new(700.0, 6.0, 700.0),
        rot: Vec3::new(0.0, 90.0, 0.0),
    };

    /// A way point is reached, then a story spot set, while a step names its own in `FIGHT`.
    fn fight_at_a_step_with_its_own_spot(harness: &mut Harness) {
        harness.enter(OWNER, FIGHT);
        activate_by_script(harness, WAY_POINT);
        set_story(harness);
        let spot = |_: &World, _: Entity, id: DungeonId| (id == FIGHT).then_some(STEP);
        harness.world.insert_resource(StepReviveHook(Some(spot)));
    }

    #[test]
    fn the_running_steps_own_spot_goes_before_the_story_spot_in_a_revive() {
        let mut harness = Harness::new();
        fight_at_a_step_with_its_own_spot(&mut harness);

        assert_eq!(revived_at(&mut harness), (STEP.pos, STEP.rot));
    }

    #[test]
    fn a_way_point_reached_while_the_step_runs_leaves_its_spot_alone() {
        let mut harness = Harness::new();
        fight_at_a_step_with_its_own_spot(&mut harness);
        activate_by_script(&mut harness, LATER_WAY_POINT);

        assert_eq!(slipped_to(&mut harness), STEP.pos);
    }

    #[test]
    fn a_way_point_reached_after_the_story_spot_takes_the_revive_over() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        set_story(&mut harness);
        let way = DungeonWayPointActivateReq {
            way_point_id: WAY_POINT.0,
            ..DungeonWayPointActivateReq::default()
        };

        let _: DungeonWayPointActivateRsp = harness.request(OWNER, way);

        let (pos, _) = revived_at(&mut harness);
        assert_eq!(pos, Vec3::new(40.0, 0.0, 40.0));
    }

    #[test]
    fn a_slip_point_reached_after_the_story_spot_takes_the_slip_over() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        set_story(&mut harness);
        activate_by_script(&mut harness, SLIP_POINT);

        assert_eq!(slipped_to(&mut harness), SLIP_TRAN_POS);
    }

    #[test]
    fn passing_a_known_way_point_again_keeps_the_story_spot() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        activate_by_script(&mut harness, WAY_POINT);
        set_story(&mut harness);
        let way = DungeonWayPointActivateReq {
            way_point_id: WAY_POINT.0,
            ..DungeonWayPointActivateReq::default()
        };

        let _: DungeonWayPointActivateRsp = harness.request(OWNER, way);

        assert_eq!(slipped_to(&mut harness), STORY.pos);
    }

    #[test]
    fn a_replay_forgets_the_story_spot_with_the_way_points() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        set_story(&mut harness);
        let player = harness.player(OWNER);
        all_dead(&mut harness, OWNER);

        die_option(&mut harness.world, player, DieOption::Replay).unwrap();
        harness.settle();
        harness.arrive(OWNER);

        assert_eq!(slipped_to(&mut harness), Vec3::new(10.0, 0.0, 10.0));
    }

    #[test]
    fn a_story_spot_in_another_scene_leaves_this_dungeon_alone() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        set_story_revive(&mut harness.world, SECOND_SCENE, STORY);

        assert_eq!(slipped_to(&mut harness), Vec3::new(10.0, 0.0, 10.0));
    }

    const OPENED_CHEST: ConfigId = ConfigId(2);

    fn refresh_group_records(harness: &mut Harness) -> Vec<String> {
        let refreshed = format!("{} refresh", REFRESH_GROUP_ID.0);
        harness
            .sequence()
            .into_iter()
            .filter(|line| line.starts_with(&refreshed))
            .collect()
    }

    /// Moves the refresh group off its init suite to 2 and records an opened chest in it.
    fn refresh_group_on_suite_two(harness: &mut Harness, scene: Entity) -> Entity {
        let group = harness.group(scene, REFRESH_GROUP_ID);
        set_suite(&mut harness.world, group, 2, ChestRecords::Keep).unwrap();
        harness.settle();

        let mut records = harness.world.get_mut::<GroupRecords>(group).unwrap();
        records.opened_chests.insert(OPENED_CHEST);

        group
    }

    fn chest_kept(harness: &Harness, group: Entity) -> bool {
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        records.opened_chests.contains(&OPENED_CHEST)
    }

    #[test]
    fn a_slip_revive_refreshes_the_points_groups_before_the_slip_event() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);
        harness.load_settle_group();
        let group = refresh_group_on_suite_two(&mut harness, scene);
        activate_by_script(&mut harness, SLIP_POINT);
        let player = fall_into_the_void(&mut harness);
        harness.sequence();

        revive_by_slip(&mut harness.world, player, PlayerDieType::Abyss).unwrap();
        harness.settle();

        let slip = format!("7 slip 0 {} {}", SLIP_POINT.0, PlayerDieType::Abyss.code());
        assert_eq!(harness.sequence(), ["9 refresh 2".to_owned(), slip]);
        assert!(chest_kept(&harness, group));
    }

    #[test]
    fn a_way_point_revive_refreshes_the_points_groups() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);
        let group = refresh_group_on_suite_two(&mut harness, scene);
        activate_by_script(&mut harness, WAY_POINT);
        all_dead(&mut harness, OWNER);
        harness.advance(Duration::from_secs(10));
        harness.sequence();

        assert_eq!(revive(&mut harness), Retcode::SUCC.0);

        assert_eq!(refresh_group_records(&mut harness), ["9 refresh 2"]);
        assert!(chest_kept(&harness, group));
    }

    #[test]
    fn a_group_with_no_monster_left_is_not_refreshed() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);
        let group = harness.group(scene, REFRESH_GROUP_ID);
        let kind = MemberKind::Monster;
        let silent = RemoveMode::Silent;
        assert!(remove_by_config(
            &mut harness.world,
            group,
            kind,
            ConfigId(1),
            silent
        ));
        activate_by_script(&mut harness, SLIP_POINT);
        let player = fall_into_the_void(&mut harness);
        harness.sequence();

        revive_by_slip(&mut harness.world, player, PlayerDieType::Abyss).unwrap();
        harness.settle();

        assert!(refresh_group_records(&mut harness).is_empty());
    }

    #[test]
    fn a_multi_player_run_refreshes_no_group() {
        let mut harness = Harness::new();
        harness.add_guest();
        let scene = harness.enter_together(&[OWNER, GUEST], COOP);
        harness.group(scene, REFRESH_GROUP_ID);
        activate_by_script(&mut harness, SLIP_POINT);
        let player = fall_into_the_void(&mut harness);
        harness.sequence();

        revive_by_slip(&mut harness.world, player, PlayerDieType::Abyss).unwrap();
        harness.settle();

        assert!(refresh_group_records(&mut harness).is_empty());
    }

    #[test]
    fn an_all_dead_team_in_a_settled_run_quits_without_a_prompt() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);
        let failed = DungeonOutcome::Fail(FailReason::Script);
        crate::settle::settle(&mut harness.world, scene, failed);
        harness.settle();

        all_dead(&mut harness, OWNER);

        assert!(harness.sent::<DungeonPlayerDieNotify>().is_empty());
        let left = harness.events::<DungeonLeft>();
        assert_eq!(left[0].reason, QuitReason::AllDied);
        assert_eq!(
            harness.entering(OWNER).unwrap().reason,
            TransferReason::DungeonQuit
        );
    }

    #[test]
    fn replay_restarts_once_the_whole_team_is_down() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        assert!(die_option(&mut harness.world, player, DieOption::Replay).is_err());
        all_dead(&mut harness, OWNER);

        die_option(&mut harness.world, player, DieOption::Replay).unwrap();
        harness.settle();

        assert_eq!(harness.dungeon_scene(), Some(scene));
        assert_eq!(harness.instance().phase, DungeonPhase::Running);
        assert!(field_hp(&harness).iter().all(|hp| *hp > 0.0));
    }

    fn modifier() -> AppliedModifier {
        AppliedModifier {
            id: InstancedModifierId(1),
            scope: ModifierScope::Ability,
            parent_entity: None,
            parent_ability: InstancedAbilityId(1),
            parent_name: AbilityHash(7),
            parent_override: key_hash("Default"),
            config_index: 0,
            state: None,
            apply_entity_id: 0,
            attached: None,
            is_attached_parent_ability: false,
            is_mute_remote: false,
            durability: None,
            is_durability_zero: false,
            server_buff_uid: 0,
            properties: Vec::new(),
            hp_threshold_ratio: None,
            ability_properties: Vec::new(),
            duration: None,
            element: None,
            applied_at: UnixMillis(0),
            added_by: None,
        }
    }

    #[test]
    fn a_replay_arrives_at_a_level_without_the_lost_run_s_values_and_modifiers() {
        const RED_SKY: &str = "SGV_Test_RedSky";
        const LATE: &str = "SGV_Test_Late";
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        let id = |harness: &Harness, level: Entity| harness.world.get::<InScene>(level).unwrap().id;
        let old = mp_level(&harness.world, scene).unwrap();
        let old_id = id(&harness, old);
        for entity in [scene, old] {
            set_server_global_value(&mut harness.world, entity, RED_SKY, 2.0);
            apply_modifier(&mut harness.world, entity, modifier()).unwrap();
        }
        all_dead(&mut harness, OWNER);

        die_option(&mut harness.world, player, DieOption::Replay).unwrap();
        harness.settle();
        // The lost run's client is still in the scene and goes on sending.
        for entity in [scene, old] {
            set_server_global_value(&mut harness.world, entity, LATE, 1.0);
        }
        harness.arrive(OWNER);

        let level = mp_level(&harness.world, scene).unwrap();
        assert_ne!(id(&harness, level), old_id);
        for entity in [scene, level] {
            for key in [RED_SKY, LATE] {
                let held = dynamic_value(&harness.world, entity, key_hash(key));
                assert_eq!(held, None, "{key}");
            }
            let modifiers = harness.world.get::<Modifiers>(entity);
            assert_eq!(modifiers.map_or(0, |held| held.iter().count()), 0);
        }
    }

    #[test]
    fn a_replay_s_groups_load_once_its_new_team_is_there() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        harness.tick();
        let is_loaded =
            |harness: &Harness| find_group(&harness.world, scene, SETTLE_GROUP_ID).is_some();
        let team_value = |harness: &Harness| {
            let team = team_entity(&harness.world, OWNER, scene).unwrap();
            dynamic_value(&harness.world, team, key_hash(RUN_VALUE))
        };
        assert_eq!(team_value(&harness), Some(1.0));
        all_dead(&mut harness, OWNER);

        die_option(&mut harness.world, player, DieOption::Replay).unwrap();
        harness.settle();
        harness.tick();
        assert!(!is_loaded(&harness));
        let token = harness.ready_scene(OWNER);
        harness.tick();
        assert!(!is_loaded(&harness));
        harness.init_ready(OWNER, token);
        harness.finish_scene(OWNER, token);
        harness.tick();

        assert!(is_loaded(&harness));
        assert_eq!(team_value(&harness), Some(1.0));
    }

    #[test]
    fn a_replay_enters_the_scene_by_its_first_look() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        for (tag, op) in [(FIRST_LOOK, TagOp::Remove), (LATER_LOOK, TagOp::Add)] {
            set_scene_tag(&mut harness.world, DUNGEON_SCENE, SceneTagOp { tag, op }).unwrap();
        }
        harness.sent::<PlayerEnterSceneNotify>();
        all_dead(&mut harness, OWNER);

        die_option(&mut harness.world, player, DieOption::Replay).unwrap();
        harness.settle();

        let (_, notify) = harness.sent::<PlayerEnterSceneNotify>().remove(0);
        assert_eq!(notify.scene_tag_id_list, [FIRST_LOOK.0]);
    }

    #[test]
    fn a_replay_of_an_activity_s_dungeon_stays_in_its_scene_with_its_team() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, TRIAL);
        let player = harness.player(OWNER);
        let team = team_entity(&harness.world, OWNER, scene);
        harness.sent::<PlayerEnterSceneNotify>();
        all_dead(&mut harness, OWNER);

        die_option(&mut harness.world, player, DieOption::Replay).unwrap();
        harness.settle();
        let (_, notify) = harness.sent::<PlayerEnterSceneNotify>().remove(0);
        harness.tick();
        assert!(find_group(&harness.world, scene, SETTLE_GROUP_ID).is_some());
        harness.arrive(OWNER);

        assert_eq!(notify.r#type, EnterType::ENTER_GOTO);
        assert_eq!(team_entity(&harness.world, OWNER, scene), team);
    }

    #[test]
    fn a_replay_leaves_no_entity_of_the_lost_run_s_team() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        let team = team_entity(&harness.world, OWNER, scene).unwrap();
        let field = on_field(&harness.world, player);
        let id =
            |harness: &Harness, avatar: Entity| harness.world.get::<InScene>(avatar).unwrap().id;
        let old: Vec<_> = field.iter().map(|avatar| id(&harness, *avatar)).collect();
        all_dead(&mut harness, OWNER);

        die_option(&mut harness.world, player, DieOption::Replay).unwrap();
        harness.settle();
        harness.arrive(OWNER);

        assert!(harness.world.get_entity(team).is_err());
        assert!(team_entity(&harness.world, OWNER, scene).is_some());
        let field = on_field(&harness.world, player);
        assert_eq!(field.len(), old.len());
        assert!(
            field
                .iter()
                .all(|avatar| !old.contains(&id(&harness, *avatar)))
        );
        assert_eq!(harness.instance().players, [OWNER]);
        assert_eq!(harness.instance().phase, DungeonPhase::Running);
        assert!(harness.events::<DungeonLeft>().is_empty());
    }
}
