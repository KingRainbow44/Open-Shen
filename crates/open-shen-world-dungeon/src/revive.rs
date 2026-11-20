//! The all-dead prompt and its three options: revive at a way point, replay, give up.

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{DungeonPlayerDieNotify, PlayerDieType as ProtoDieType};
use open_shen_types::{EntityId, LifeState, PlayerDieType, Retcode, Uid, UnixMillis};
use open_shen_world_combat::{HpReason, Life, ReviveHp, ReviveRules, revive};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_scene::enter::{TransferDest, TransferReason, begin_transfer, can_transfer};
use open_shen_world_scene::team::on_field;
use tracing::debug;

use crate::def::PlayType;
use crate::enter::{QuitReason, RestartReason, quit, restart, team_dead};
use crate::error::DungeonError;
use crate::instance::{DungeonPhase, DungeonScene, dungeon_of};

const REVIVE_WAIT_TIME: &str = "CONST_VALUE_DUNGEON_REVIVE_WAIT_TIME";
/// The 7.2 value, for a pack without the row.
const DEFAULT_REVIVE_WAIT_SECS: u32 = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReviveState {
    pub used: u32,
    /// Set while the whole team lies dead.
    pub dead_since: Option<UnixMillis>,
}

/// From the all-dead death; named apart from world-combat's `DieInfo`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DungeonDeath {
    pub die_type: PlayerDieType,
    pub murderer: Option<EntityId>,
}

/// Base `PlayerDieOption`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DieOption {
    Revive,
    Replay,
    Cancel,
}

impl DieOption {
    pub const fn from_code(code: i32) -> Option<Self> {
        match code {
            1 => Some(Self::Replay),
            2 => Some(Self::Cancel),
            3 => Some(Self::Revive),
            _ => None,
        }
    }
}

/// Official `getAllPlayerReviveCount`, what the die prompt shows.
pub fn revives_used(instance: &DungeonScene) -> u32 {
    instance.revive.values().map(|state| state.used).sum()
}

/// Official `getLeftReviveCount`: one pool for the whole instance.
pub fn revives_left(instance: &DungeonScene) -> u32 {
    instance
        .def
        .revive
        .max
        .saturating_sub(revives_used(instance))
}

/// Official `getDungeonReviveWaitTime`, the prompt's wait; the row's interval is the real cooldown.
fn revive_wait_secs(world: &World) -> u32 {
    world
        .resource::<GameData>()
        .0
        .item()
        .const_values
        .u32(REVIVE_WAIT_TIME)
        .unwrap_or(DEFAULT_REVIVE_WAIT_SECS)
}

/// The seam calls it when a player's whole team died; a repeat before the revive is ignored.
pub fn on_all_dead(world: &mut World, scene: Entity, uid: Uid, death: DungeonDeath) {
    let now = world.resource::<WallClock>().now();
    let wait_time = revive_wait_secs(world);
    let Some(mut instance) = world.get_mut::<DungeonScene>(scene) else {
        return;
    };
    if instance.phase != DungeonPhase::Running {
        return;
    }
    let state = instance.revive.entry(uid).or_default();
    if state.dead_since.is_some() {
        return;
    }
    state.dead_since = Some(now);
    let notify = DungeonPlayerDieNotify {
        revive_count: revives_used(&instance),
        wait_time,
        dungeon_id: instance.def.id.0,
        die_type: ProtoDieType(death.die_type.code() as i32),
        murderer_entity_id: death.murderer.map_or(0, EntityId::raw),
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
    send(world, Recipient::Player(uid), notify);
}

/// `Replay` restarts and `Cancel` gives up; `Revive` is refused with no revive left or too early.
pub fn die_option(
    world: &mut World,
    player: Entity,
    option: DieOption,
) -> Result<(), DungeonError> {
    match option {
        DieOption::Revive => revive_on_way_point(world, player),
        DieOption::Replay => restart(world, player, RestartReason::DieRetry).map(|_| ()),
        DieOption::Cancel => quit(world, player, QuitReason::DieOption),
    }
}

fn revive_on_way_point(world: &mut World, player: Entity) -> Result<(), DungeonError> {
    let scene = dungeon_of(world, player).ok_or(DungeonError::NotInDungeon)?;
    let uid = world
        .get::<PlayerUid>(player)
        .ok_or(DungeonError::NotInDungeon)?
        .0;
    let now = world.resource::<WallClock>().now();
    let instance = world
        .get::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    let id = instance.def.id;
    let refuse = |retcode| Err(DungeonError::Refused(id, retcode));
    if revives_left(instance) == 0 {
        return refuse(Retcode::DUNGEON_REVIVE_EXCEED_MAX_COUNT);
    }
    if !team_dead(world, player) {
        return refuse(Retcode::FAIL);
    }
    let state = instance.revive.get(&uid).copied().unwrap_or_default();
    let cooling = state
        .dead_since
        .is_none_or(|since| now < since.saturating_add(instance.def.revive.interval));
    if cooling {
        return refuse(Retcode::DUNGEON_REVIVE_FAIL);
    }
    if let Err(retcode) = can_transfer(world, player) {
        return refuse(retcode);
    }
    let dest = match instance.way_points.last() {
        Some(point_id) => TransferDest::Point {
            scene_id: instance.def.scene_id,
            point_id: *point_id,
        },
        None => TransferDest::Born {
            scene_id: instance.def.scene_id,
        },
    };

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

/// Official `getReviveHpPercent`: full in a trial avatar dungeon, else the hurt revive percent.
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
    use std::time::Duration;

    use open_shen_proto::game::{
        DungeonDieOptionReq, DungeonDieOptionRsp, DungeonWayPointActivateReq,
        DungeonWayPointActivateRsp, PlayerDieOption,
    };

    use open_shen_types::Vec3;

    use super::*;
    use crate::events::DungeonLeft;
    use crate::instance::pass_input;
    use crate::pass::PassInput;
    use crate::settle::{DungeonOutcome, DungeonSettled, FailReason};
    use crate::testing::*;

    fn all_dead(harness: &mut Harness, uid: Uid) {
        harness.kill_team(uid);
        let scene = harness.dungeon_scene().unwrap();
        let death = DungeonDeath {
            die_type: PlayerDieType::KillByMonster,
            murderer: None,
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
    fn a_refused_transfer_spends_no_revive() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        all_dead(&mut harness, OWNER);
        harness.advance(Duration::from_secs(10));
        let player = harness.player(OWNER);
        let born = TransferDest::Born {
            scene_id: DUNGEON_SCENE,
        };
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
    fn giving_up_fails_the_dungeon_and_quits() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        all_dead(&mut harness, OWNER);

        let req = DungeonDieOptionReq {
            die_option: PlayerDieOption::OPT_CANCEL,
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
        assert_eq!(harness.instance().phase, DungeonPhase::Created);
        assert!(field_hp(&harness).iter().all(|hp| *hp > 0.0));
    }
}
