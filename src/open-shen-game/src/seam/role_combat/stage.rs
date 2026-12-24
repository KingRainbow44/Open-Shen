//! A Theater act's opponents and the challenge that judges it, from its fight.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_role_combat::{
    ActFight, ActMonster, ActRule, act_fight, act_under_way, count_kill,
};
use open_shen_lua::MonsterScript;
use open_shen_proto::game::MonsterBornType;
use open_shen_types::{ConfigId, Vec3};
use open_shen_world_combat::{FightProps, HpReason, ReviveHp, revive, set_hp_ratio};
use open_shen_world_dungeon::{
    DungeonOutcome, DungeonPhase, DungeonScene, FailReason, dungeon_of, settle,
};
use open_shen_world_gadget::MonsterDied;
use open_shen_world_group::challenge::{
    self, ChallengeFinished, ChallengeId, ChallengeIndex, ChallengeResult,
};
use open_shen_world_group::find_or_load_group;
use open_shen_world_group::group::{Group, GroupMembers, MemberKind};
use open_shen_world_group::spawn::{
    RemoveMode, SpawnSource, remove_member, spawn_member_with_values,
};
use open_shen_world_scene::events::TransferFinished;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::team::on_field;
use tracing::{debug, warn};

use super::{ROLE_COMBAT_DUNGEON, is_of_type};
use crate::seam::quest::exec::fill_energy;

/// The one challenge an act runs in its group.
pub(super) const ACT_CHALLENGE: ChallengeIndex = ChallengeIndex(1);
/// `DungeonChallengeConfigData` rows.
const KILL_ALL: ChallengeId = ChallengeId(1);
const KILL_ALL_IN_TIME: ChallengeId = ChallengeId(2);
const SURVIVE: ChallengeId = ChallengeId(3);
const GUARD: ChallengeId = ChallengeId(251);
/// The monolith a defence act guards, in every act group.
const MONOLITH: ConfigId = ConfigId(1900);

/// Scene entity of an act until it settles: its fight, and how its challenge ended.
#[derive(Component, Debug)]
pub(super) struct ActStage {
    pub(super) player: Entity,
    pub(super) group: Entity,
    pub(super) fight: ActFight,
    pub(super) result: Option<ActResult>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ActResult {
    pub(super) use_time: u32,
    pub(super) guard_hp: u32,
}

pub(super) fn register(r: &mut Registrar) {
    r.on_event(on_arrived);
    r.on_event(on_monster_died);
    r.on_event(on_challenge_finished);
}

/// On arriving with the fight under way: its first opponents stand before the player loads in.
///
/// A rejoin keeps the act's stage until a restart.
pub(super) fn stage_act(world: &mut World, player: Entity, scene: Entity) {
    let restarted = is_restarting(world, scene);
    let staged = world
        .get::<ActStage>(scene)
        .is_some_and(|stage| stage.player == player);
    if staged && !restarted {
        return;
    }

    world.entity_mut(scene).remove::<ActStage>();

    let Some(mut fight) = act_fight(world, player) else {
        warn!("the Theater act has no fight, so nothing is staged");
        return;
    };
    let Some(group) = find_or_load_group(world, scene, fight.group) else {
        warn!("the Theater act scene has no group {}", fight.group);
        return;
    };

    if fight.rule == ActRule::Guard {
        spawn_monolith(world, group, fight.monster_level);
    }

    let opening = fight.waves.open();
    let level = fight.monster_level;
    let stage = ActStage { player, group, fight, result: None };
    world.entity_mut(scene).insert(stage);
    bring_in(world, group, level, &opening);
}

/// A restart stays in its scene, which raises no `EnteredScene`.
fn on_arrived(world: &mut World, event: &TransferFinished) {
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };
    let Some(stage) = world.get::<ActStage>(scene) else {
        return;
    };

    let (player, group) = (stage.player, stage.group);
    if challenge::is_running(world, group, ACT_CHALLENGE) {
        return;
    }

    let (id, params) = act_challenge(&stage.fight);
    refill_team(world, player);
    if let Err(error) = challenge::begin(world, group, ACT_CHALLENGE, id, params) {
        warn!("the Theater act's challenge {id:?} did not begin: {error}");
    }
}

/// Every act starts with full HP and energy, a restarted one too.
fn refill_team(world: &mut World, player: Entity) {
    for avatar in on_field(world, player) {
        // Refused for the living, whom the refill then heals.
        let _ = revive(world, avatar, ReviveHp::Ratio(1.0), HpReason::AddRevive);
        set_hp_ratio(world, avatar, 1.0);
        fill_energy(world, avatar);
    }
}

/// The challenge row of an act and its params, which must follow the row's own order.
fn act_challenge(fight: &ActFight) -> (ChallengeId, Vec<u32>) {
    let (group, time) = (fight.group.0, fight.time_limit);
    let count = fight.waves.total().unwrap_or(0);

    match fight.rule {
        ActRule::Clear if time == 0 => (KILL_ALL, vec![group, count]),
        ActRule::Clear | ActRule::Timed => (KILL_ALL_IN_TIME, vec![time, group, count]),
        ActRule::Guard => (GUARD, vec![time, group, MONOLITH.0, 0, fight.kill_time]),
        ActRule::Survive => (SURVIVE, vec![time, fight.kill_time]),
    }
}

fn spawn_monolith(world: &mut World, group: Entity, level: u32) {
    let script = world.get::<Group>(group).and_then(|held| {
        held.script
            .gadgets
            .iter()
            .find(|script| script.config_id == MONOLITH)
            .cloned()
    });
    let Some(script) = script else {
        warn!("the Theater act's group has no monolith {MONOLITH}");
        return;
    };

    let source = SpawnSource::Gadget(&script);
    if let Err(error) = spawn_member_with_values(world, group, level, source, &BTreeMap::new()) {
        warn!("the Theater act's monolith: {error}");
    }
}

/// An opponent that cannot spawn leaves its act to `rolecombat win`, so it is never quiet.
fn bring_in(world: &mut World, group: Entity, level: u32, monsters: &[ActMonster]) {
    for monster in monsters {
        let script = monster_script(monster, level);
        let source = SpawnSource::ScriptMonster {
            script: &script,
            born: MonsterBornType::NONE,
            level_route_id: 0,
        };
        if let Err(error) = spawn_member_with_values(world, group, level, source, &BTreeMap::new())
        {
            warn!("Theater act opponent {}: {error}", script.monster_id);
        }
    }
}

fn monster_script(monster: &ActMonster, level: u32) -> MonsterScript {
    let row = &monster.monster;
    let [x, y, z] = row.pos;

    MonsterScript {
        config_id: monster.config_id,
        monster_id: row.monster_id,
        pos: Vec3::new(x, y, z),
        rot: Vec3::new(0.0, row.yaw, 0.0),
        level,
        area_id: None,
        room: 0,
        drop_id: None,
        drop_tag: None,
        pose_id: row.pose_id,
        affix: row.affix_ids.clone(),
        is_oneoff: false,
        persistent: false,
        disable_wander: false,
        is_elite: false,
        is_light_config: false,
        title_id: row.title_id,
        special_name_id: row.special_name_id,
        ai_config_id: None,
        vision_level: None,
        tag: 0,
        kill_score: 0,
        guest_ban_drop: 0,
        ban_excel_drop: true,
        climate_area_id: 0,
        server_global_values: BTreeMap::new(),
        mark_flag: 0,
    }
}

/// Counts the kill for the act's targets and brings in who follows.
fn on_monster_died(world: &mut World, event: &MonsterDied) {
    let Some(mut stage) = world.get_mut::<ActStage>(event.scene) else {
        return;
    };
    if event.group_id != stage.fight.group || !stage.fight.waves.is_alive(event.config_id) {
        return;
    }

    let next = stage.fight.waves.gone(event.config_id);
    let (player, group) = (stage.player, stage.group);
    let level = stage.fight.monster_level;
    count_kill(world, player);
    if is_running(world, event.scene) {
        bring_in(world, group, level, &next);
    }
}

/// The act settles as its challenge ended: a timed act is won by its countdown too.
fn on_challenge_finished(world: &mut World, event: &ChallengeFinished) {
    if event.index != ACT_CHALLENGE || event.result == ChallengeResult::Pause {
        return;
    }

    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };
    let Some(stage) = world.get::<ActStage>(scene) else {
        return;
    };
    if stage.fight.group != event.group_id {
        return;
    }

    let (player, group, rule) = (stage.player, stage.group, stage.fight.rule);
    // Leaving the scene or restarting it fails the challenge as well, and that settles nothing.
    let stands_here = dungeon_of(world, player) == Some(scene) && !is_restarting(world, scene);
    if !stands_here || !is_running(world, scene) || !act_under_way(world, player) {
        return;
    }

    let result = ActResult {
        use_time: event.time_cost_s,
        guard_hp: guard_hp(world, group),
    };
    if let Some(mut stage) = world.get_mut::<ActStage>(scene) {
        stage.result = Some(result);
    }

    if event.result == ChallengeResult::Success || rule == ActRule::Timed {
        clear_opponents(world, group);
        settle(world, scene, DungeonOutcome::Success);
    } else {
        settle(world, scene, DungeonOutcome::Fail(FailReason::Challenge));
    }
}

/// The whole team fell in an act, which is lost: the client shows no die prompt there.
///
/// False elsewhere, where the dungeon's own prompt answers.
pub(in crate::seam) fn team_fell(world: &mut World, player: Entity) -> bool {
    let Some(scene) = dungeon_of(world, player) else {
        return false;
    };
    if !is_of_type(world, scene, ROLE_COMBAT_DUNGEON) {
        return false;
    }

    // Before its challenge stops, as a timed act would be won by that.
    settle(world, scene, DungeonOutcome::Fail(FailReason::AllDead));
    if let Some(group) = world.get::<ActStage>(scene).map(|stage| stage.group)
        && let Err(error) = challenge::stop(world, group, ACT_CHALLENGE, false)
    {
        debug!("a fallen team's act had no challenge to stop: {error}");
    }

    true
}

/// The monolith's percent left, 0 without one.
fn guard_hp(world: &World, group: Entity) -> u32 {
    let monolith = world
        .get::<GroupMembers>(group)
        .and_then(|members| members.get(MemberKind::Gadget, MONOLITH));
    let Some(props) = monolith.and_then(|monolith| world.get::<FightProps>(monolith)) else {
        return 0;
    };

    let max = props.max_hp();
    if max <= 0.0 {
        return 0;
    }

    (props.cur_hp() / max * 100.0).clamp(0.0, 100.0) as u32
}

/// Whoever still stands once a countdown wins the act leaves.
fn clear_opponents(world: &mut World, group: Entity) {
    let monsters: Vec<Entity> = world
        .get::<GroupMembers>(group)
        .map(|members| {
            members
                .of_kind(MemberKind::Monster)
                .map(|(_, member)| member)
                .collect()
        })
        .unwrap_or_default();
    for monster in monsters {
        remove_member(world, monster, RemoveMode::Silent);
    }
}

/// A restart holds until its players arrive again.
fn is_restarting(world: &World, scene: Entity) -> bool {
    world
        .get::<DungeonScene>(scene)
        .is_some_and(|instance| instance.reset_ban)
}

fn is_running(world: &World, scene: Entity) -> bool {
    world.get::<DungeonScene>(scene).is_some_and(|instance| {
        matches!(
            instance.phase,
            DungeonPhase::Created | DungeonPhase::Running
        )
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ACT_GROUP, first_fight};
    use super::*;

    fn challenge_of(rule: ActRule, time_limit: u32) -> (ChallengeId, Vec<u32>) {
        let fight = ActFight { rule, time_limit, kill_time: 15, ..first_fight() };

        act_challenge(&fight)
    }

    #[test]
    fn each_kind_of_act_begins_the_challenge_that_judges_it() {
        let group = ACT_GROUP.0;

        assert_eq!(challenge_of(ActRule::Clear, 0), (KILL_ALL, vec![group, 1]));
        assert_eq!(
            challenge_of(ActRule::Clear, 180),
            (KILL_ALL_IN_TIME, vec![180, group, 1])
        );
        assert_eq!(
            challenge_of(ActRule::Timed, 120),
            (KILL_ALL_IN_TIME, vec![120, group, 1])
        );
        assert_eq!(
            challenge_of(ActRule::Guard, 200),
            (GUARD, vec![200, group, MONOLITH.0, 0, 15])
        );
        assert_eq!(
            challenge_of(ActRule::Survive, 360),
            (SURVIVE, vec![360, 15])
        );
    }
}
