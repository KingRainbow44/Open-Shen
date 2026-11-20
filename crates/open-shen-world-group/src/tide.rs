use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_types::ConfigId;
use tracing::warn;

use crate::consts::EventType;
use crate::error::GroupError;
use crate::event::{GroupEvent, GroupTarget, raise};
use crate::group::{Group, GroupMembers, MemberKind};
use crate::spawn::{RemoveMode, SpawnSource, remove_member, spawn_member};

/// Official `checkAndAddTideMonster` caps one refill at this many spawns.
const MAX_SPAWNS_PER_FILL: usize = 100;

/// By tide index.
#[derive(Component, Debug, Default)]
pub struct MonsterTides(pub(crate) BTreeMap<u32, MonsterTide>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonsterTide {
    pub configs: Vec<ConfigId>,
    pub total: u32,
    pub min_alive: u32,
    pub max_alive: u32,
    pub created: u32,
    pub killed: u32,
    pub alive: BTreeMap<ConfigId, Entity>,
    pub next: usize,
    pub state: TideState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TideState {
    Running,
    Paused,
    Finished,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TidePlan {
    pub configs: Vec<ConfigId>,
    pub next: usize,
    /// Official finishes once the total has spawned and the live count is below `min_alive`.
    pub finish: bool,
}

/// Official `checkAndAddTideMonster`: round robin past ids live monsters hold; total 0 is endless.
pub(crate) fn tide_spawn_plan(tide: &MonsterTide, taken: &BTreeSet<ConfigId>) -> TidePlan {
    let mut plan = TidePlan {
        configs: Vec::new(),
        next: tide.next,
        finish: false,
    };
    let below_min = tide.alive.len() < usize::try_from(tide.min_alive).unwrap_or(usize::MAX);
    if tide.state != TideState::Running || !below_min || tide.configs.is_empty() {
        return plan;
    }

    let max_alive = usize::try_from(tide.max_alive).unwrap_or(usize::MAX);
    let (mut alive, mut created) = (tide.alive.len(), tide.created);
    while alive < max_alive && plan.configs.len() < MAX_SPAWNS_PER_FILL {
        if tide.total != 0 && created >= tide.total {
            plan.finish = true;
            break;
        }
        let Some(index) = next_free_config(tide, &plan, taken) else {
            break;
        };
        plan.configs.push(tide.configs[index]);
        plan.next = (index + 1) % tide.configs.len();
        alive += 1;
        created += 1;
    }

    plan
}

fn next_free_config(
    tide: &MonsterTide,
    plan: &TidePlan,
    taken: &BTreeSet<ConfigId>,
) -> Option<usize> {
    (0..tide.configs.len())
        .map(|delta| (plan.next + delta) % tide.configs.len())
        .find(|index| {
            let config = tide.configs[*index];
            !tide.alive.contains_key(&config)
                && !taken.contains(&config)
                && !plan.configs.contains(&config)
        })
}

/// Official `addMonsterTide`; official deletes a finished tide once its last monster is gone.
pub fn start_tide(
    world: &mut World,
    group: Entity,
    index: u32,
    configs: Vec<ConfigId>,
    total: u32,
    min_alive: u32,
    max_alive: u32,
) -> Result<(), GroupError> {
    let mut tides = world
        .get_mut::<MonsterTides>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    if tides.0.get(&index).is_some_and(held) {
        return Err(GroupError::TideExists(group, index));
    }

    let tide = MonsterTide {
        configs,
        total,
        min_alive,
        max_alive,
        created: 0,
        killed: 0,
        alive: BTreeMap::new(),
        next: 0,
        state: TideState::Running,
    };
    tides.0.insert(index, tide);
    fill(world, group, index);

    Ok(())
}

pub fn pause_tide(world: &mut World, group: Entity, index: u32) -> bool {
    set_state(world, group, index, TideState::Running, TideState::Paused)
}

pub fn resume_tide(world: &mut World, group: Entity, index: u32) -> bool {
    let resumed = set_state(world, group, index, TideState::Paused, TideState::Running);
    if resumed {
        fill(world, group, index);
    }
    resumed
}

/// Official `finishMonsterTide`: false for no held tide or one already finished.
pub fn finish_tide(world: &mut World, group: Entity, index: u32, end_type: i32) -> bool {
    let Some(mut tides) = world.get_mut::<MonsterTides>(group) else {
        return false;
    };
    let Some(tide) = tides.0.get_mut(&index) else {
        return false;
    };
    if tide.state == TideState::Finished {
        return false;
    }

    tide.state = TideState::Finished;
    let gone = tide.created.saturating_sub(tide.alive.len() as u32);
    let evt = ScriptEvent {
        source_name: index.to_string(),
        param1: end_type.into(),
        param2: gone.into(),
        ..ScriptEvent::default()
    };
    let over = GroupEvent::new(EventType::MonsterTideOver, GroupTarget::Group(group), evt);
    raise(world, over);

    true
}

/// Official `delMonsterTide`: false for no held tide; live members leave with `VISION_MISS`.
pub fn kill_tide(world: &mut World, group: Entity, index: u32) -> bool {
    let Some(mut tides) = world.get_mut::<MonsterTides>(group) else {
        return false;
    };
    if !tides.0.get(&index).is_some_and(held) {
        return false;
    }

    let tide = tides.0.remove(&index).expect("checked above");
    for member in tide.alive.into_values() {
        remove_member(world, member, RemoveMode::Silent);
    }
    true
}

/// Official deletes a finished tide once its last member is gone.
fn held(tide: &MonsterTide) -> bool {
    tide.state != TideState::Finished || !tide.alive.is_empty()
}

fn set_state(world: &mut World, group: Entity, index: u32, from: TideState, to: TideState) -> bool {
    let Some(mut tides) = world.get_mut::<MonsterTides>(group) else {
        return false;
    };
    match tides.0.get_mut(&index) {
        Some(tide) if tide.state == from => {
            tide.state = to;
            true
        }
        _ => false,
    }
}

/// A tide member's death raises `MONSTER_TIDE_DIE`, then a running tide refills or finishes.
pub(crate) fn on_tide_member_died(world: &mut World, group: Entity, member: Entity) {
    let Some(mut tides) = world.get_mut::<MonsterTides>(group) else {
        return;
    };
    let found = tides.0.iter_mut().find_map(|(index, tide)| {
        let config = tide
            .alive
            .iter()
            .find(|(_, entity)| **entity == member)
            .map(|(config, _)| *config)?;
        tide.alive.remove(&config);
        tide.killed += 1;
        Some((*index, tide.killed, tide.state))
    });
    let Some((index, killed, state)) = found else {
        return;
    };
    let source_name = index.to_string();
    raise_tide(
        world,
        group,
        EventType::MonsterTideDie,
        &source_name,
        killed.into(),
    );
    if state == TideState::Running {
        fill(world, group, index);
    }
}

fn fill(world: &mut World, group: Entity, index: u32) {
    let Some(tide) = world
        .get::<MonsterTides>(group)
        .and_then(|tides| tides.0.get(&index))
    else {
        return;
    };
    let plan = tide_spawn_plan(tide, &live_monster_configs(world, group));
    let Some(group_ref) = world.get::<Group>(group) else {
        return;
    };
    let script = group_ref.script.clone();
    let (scene, group_id) = (group_ref.key.scene, group_ref.key.group);
    let vision_type = group_ref.entry.vision_type.unwrap_or_default();
    if let Some(mut tides) = world.get_mut::<MonsterTides>(group)
        && let Some(tide) = tides.0.get_mut(&index)
    {
        tide.next = plan.next;
    }
    let mut spawned_all = true;
    for config in plan.configs {
        let Some(monster) = script
            .monsters
            .iter()
            .find(|monster| monster.config_id == config)
        else {
            warn!("group {group_id}: tide {index} names missing monster {config}");
            spawned_all = false;
            continue;
        };
        let source = SpawnSource::TideMonster {
            script: monster,
            tide: index,
        };
        let spawned = spawn_member(
            world,
            scene,
            group,
            group_id,
            monster.level,
            vision_type,
            source,
        );
        let entity = match spawned {
            Ok(entity) => entity,
            Err(error) => {
                warn!("tide {index}: {error}");
                spawned_all = false;
                continue;
            }
        };
        if let Some(mut tides) = world.get_mut::<MonsterTides>(group)
            && let Some(tide) = tides.0.get_mut(&index)
        {
            tide.alive.insert(config, entity);
            tide.created += 1;
        }
        let source_name = index.to_string();
        raise_tide(
            world,
            group,
            EventType::MonsterTideCreate,
            &source_name,
            config.0.into(),
        );
    }

    if plan.finish && spawned_all {
        finish_tide(world, group, index, 0);
    }
}

/// Official `findEntityByConfigId<Monster>`: ids a live monster member holds, a tide's own too.
pub(crate) fn live_monster_configs(world: &World, group: Entity) -> BTreeSet<ConfigId> {
    world
        .get::<GroupMembers>(group)
        .map(|members| {
            members
                .of_kind(MemberKind::Monster)
                .map(|(config, _)| config)
                .collect()
        })
        .unwrap_or_default()
}

fn raise_tide(world: &mut World, group: Entity, kind: EventType, source_name: &str, param1: i64) {
    let evt = ScriptEvent {
        source_name: source_name.to_owned(),
        param1,
        ..ScriptEvent::default()
    };
    raise(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tide(configs: &[u32], total: u32, min_alive: u32, max_alive: u32) -> MonsterTide {
        MonsterTide {
            configs: configs.iter().copied().map(ConfigId).collect(),
            total,
            min_alive,
            max_alive,
            created: 0,
            killed: 0,
            alive: BTreeMap::new(),
            next: 0,
            state: TideState::Running,
        }
    }

    fn ids(plan: &TidePlan) -> Vec<u32> {
        plan.configs.iter().map(|config| config.0).collect()
    }

    #[test]
    fn tide_spawn_plan_fills_up_to_max_alive_when_below_min() {
        let mut running = tide(&[1, 2, 3, 4], 10, 2, 3);
        let plan = tide_spawn_plan(&running, &BTreeSet::new());
        assert_eq!(ids(&plan), [1, 2, 3]);
        assert_eq!(plan.next, 3);

        running.alive.insert(ConfigId(1), Entity::PLACEHOLDER);
        running.alive.insert(ConfigId(2), Entity::PLACEHOLDER);
        assert!(
            tide_spawn_plan(&running, &BTreeSet::new())
                .configs
                .is_empty()
        );
    }

    #[test]
    fn tide_spawn_plan_skips_config_ids_already_alive() {
        let mut running = tide(&[1, 2, 3], 10, 3, 3);
        running.alive.insert(ConfigId(2), Entity::PLACEHOLDER);
        running.next = 1;
        let plan = tide_spawn_plan(&running, &BTreeSet::new());
        assert_eq!(ids(&plan), [3, 1]);
        assert_eq!(plan.next, 1);
    }

    #[test]
    fn tide_spawn_plan_skips_config_ids_another_live_monster_holds() {
        let running = tide(&[1, 2, 3], 10, 2, 2);
        let taken = BTreeSet::from([ConfigId(1)]);
        let plan = tide_spawn_plan(&running, &taken);
        assert_eq!(ids(&plan), [2, 3]);
        assert_eq!(plan.next, 0);
    }

    #[test]
    fn tide_spawn_plan_stops_at_the_total() {
        let mut running = tide(&[1, 2, 3], 5, 3, 3);
        running.created = 4;
        assert_eq!(ids(&tide_spawn_plan(&running, &BTreeSet::new())), [1]);
        running.state = TideState::Paused;
        assert!(
            tide_spawn_plan(&running, &BTreeSet::new())
                .configs
                .is_empty()
        );
    }

    #[test]
    fn tide_spawn_plan_finishes_once_the_total_spawned_and_the_live_count_is_below_min() {
        let mut running = tide(&[1, 2, 3], 3, 2, 2);
        running.created = 2;
        running.alive.insert(ConfigId(1), Entity::PLACEHOLDER);
        let refill = tide_spawn_plan(&running, &BTreeSet::new());
        assert_eq!((ids(&refill), refill.finish), (vec![2], false));

        running.created = 3;
        assert!(tide_spawn_plan(&running, &BTreeSet::new()).finish);
        assert!(
            tide_spawn_plan(&running, &BTreeSet::new())
                .configs
                .is_empty()
        );

        running.alive.insert(ConfigId(2), Entity::PLACEHOLDER);
        assert!(!tide_spawn_plan(&running, &BTreeSet::new()).finish);
    }

    #[test]
    fn tide_spawn_plan_has_no_cap_when_the_total_is_zero() {
        let mut infinite = tide(&[1, 2], 0, 1, 1);
        infinite.created = 1000;
        assert_eq!(ids(&tide_spawn_plan(&infinite, &BTreeSet::new())), [1]);
    }

    const GROUP: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 2, monster_id = 1, pos = { x = 155, y = 0, z = 150 }, level = 1 },
}
triggers = {
    { config_id = 11, name = "over", event = EventType.EVENT_MONSTER_TIDE_OVER, source = "1", action = "action_over", trigger_count = 0 },
    { config_id = 12, name = "died", event = EventType.EVENT_MONSTER_TIDE_DIE, source = "1", action = "action_died", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "over", "died" }, rand_weight = 100 } }
function action_over(context, evt) Record(context, "over") end
function action_died(context, evt) Record(context, "died " .. evt.param1) end
"#;

    fn tide_group() -> (crate::testing::Harness, Entity) {
        use crate::testing::{Harness, Setup};
        use open_shen_types::Vec3;

        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        (harness, group)
    }

    #[test]
    fn a_tide_index_still_running_or_paused_cannot_start_again() {
        let (mut harness, group) = tide_group();
        let world = &mut harness.world;
        start_tide(world, group, 1, vec![ConfigId(1)], 3, 1, 1).unwrap();

        let again = start_tide(world, group, 1, vec![ConfigId(2)], 3, 1, 1);
        pause_tide(world, group, 1);
        let paused = start_tide(world, group, 1, vec![ConfigId(2)], 3, 1, 1);

        assert!(matches!(again, Err(GroupError::TideExists(_, 1))));
        assert!(matches!(paused, Err(GroupError::TideExists(_, 1))));
        let tide = &world.get::<MonsterTides>(group).unwrap().0[&1];
        assert_eq!(tide.configs, [ConfigId(1)]);
    }

    #[test]
    fn a_finished_tide_index_with_monsters_alive_cannot_start_again() {
        let (mut harness, group) = tide_group();
        let world = &mut harness.world;
        start_tide(world, group, 1, vec![ConfigId(1)], 3, 1, 1).unwrap();
        world
            .get_mut::<MonsterTides>(group)
            .unwrap()
            .0
            .get_mut(&1)
            .unwrap()
            .state = TideState::Finished;

        let again = start_tide(world, group, 1, vec![ConfigId(2)], 3, 1, 1);

        assert!(matches!(again, Err(GroupError::TideExists(_, 1))));
        let tide = &world.get::<MonsterTides>(group).unwrap().0[&1];
        assert_eq!(tide.configs, [ConfigId(1)]);
    }

    #[test]
    fn a_tide_with_a_zero_total_refills_forever() {
        use crate::records::group_cleared;

        let (mut harness, group) = tide_group();
        let configs = vec![ConfigId(1), ConfigId(2)];
        start_tide(&mut harness.world, group, 1, configs, 0, 1, 1).unwrap();
        harness.settle();
        for _ in 0..3 {
            let alive = harness.world.get::<MonsterTides>(group).unwrap().0[&1]
                .alive
                .clone();
            assert_eq!(alive.len(), 1);
            harness.kill(*alive.values().next().unwrap());
        }

        let tide = &harness.world.get::<MonsterTides>(group).unwrap().0[&1];
        assert_eq!(
            (tide.state, tide.killed, tide.alive.len()),
            (TideState::Running, 3, 1)
        );
        let log: Vec<String> = harness
            .log()
            .into_iter()
            .filter(|line| line.starts_with("7"))
            .collect();
        assert_eq!(log, ["7 died 1", "7 died 2", "7 died 3"]);
        assert!(!group_cleared(&harness.world, group));
    }

    #[test]
    fn a_finished_tide_index_starts_afresh() {
        let (mut harness, group) = tide_group();
        start_tide(&mut harness.world, group, 1, vec![ConfigId(1)], 1, 1, 1).unwrap();
        harness.settle();
        let member = harness.world.get::<MonsterTides>(group).unwrap().0[&1].alive[&ConfigId(1)];
        harness.kill(member);

        start_tide(&mut harness.world, group, 1, vec![ConfigId(2)], 1, 1, 1).unwrap();

        let tide = &harness.world.get::<MonsterTides>(group).unwrap().0[&1];
        assert_eq!((tide.state, tide.killed), (TideState::Running, 0));
        assert!(tide.alive.contains_key(&ConfigId(2)));
    }

    const ENDED: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 2, monster_id = 1, pos = { x = 155, y = 0, z = 150 }, level = 1 },
}
triggers = {
    { config_id = 11, name = "over", event = EventType.EVENT_MONSTER_TIDE_OVER, source = "1", action = "action_over", trigger_count = 0 },
    { config_id = 12, name = "died", event = EventType.EVENT_MONSTER_TIDE_DIE, source = "1", action = "action_died", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "over", "died" }, rand_weight = 100 } }
function action_over(context, evt) Record(context, "over " .. evt.param1 .. " " .. evt.param2) end
function action_died(context, evt) Record(context, "died " .. evt.param1) end
"#;

    fn ended_group() -> (crate::testing::Harness, Entity) {
        use crate::testing::{Harness, Setup};
        use open_shen_types::Vec3;

        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), ENDED)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        (harness, group)
    }

    fn group_log(harness: &mut crate::testing::Harness) -> Vec<String> {
        harness
            .log()
            .into_iter()
            .filter(|line| line.starts_with("7 ") || line.starts_with("remove"))
            .collect()
    }

    #[test]
    fn a_finished_tide_raises_its_end_type_and_never_finishes_again() {
        let (mut harness, group) = ended_group();
        let configs = vec![ConfigId(1), ConfigId(2)];
        start_tide(&mut harness.world, group, 1, configs, 2, 2, 2).unwrap();
        harness.settle();
        harness.log();

        assert!(finish_tide(&mut harness.world, group, 1, 4));
        assert!(!finish_tide(&mut harness.world, group, 1, 4));
        assert!(!finish_tide(&mut harness.world, group, 2, 4));
        harness.settle();
        let alive: Vec<Entity> = harness.world.get::<MonsterTides>(group).unwrap().0[&1]
            .alive
            .values()
            .copied()
            .collect();
        for member in alive {
            harness.kill(member);
        }

        assert_eq!(
            group_log(&mut harness),
            ["7 over 4 0", "7 died 1", "7 died 2"]
        );
        let tide = &harness.world.get::<MonsterTides>(group).unwrap().0[&1];
        assert_eq!((tide.state, tide.created), (TideState::Finished, 2));
        assert!(!kill_tide(&mut harness.world, group, 1));
    }

    #[test]
    fn a_tide_finishes_once_its_total_spawned_and_the_live_count_drops_below_min() {
        let (mut harness, group) = ended_group();
        let configs = vec![ConfigId(1), ConfigId(2)];
        start_tide(&mut harness.world, group, 1, configs, 3, 2, 2).unwrap();
        harness.settle();
        harness.log();
        for _ in 0..3 {
            let alive = harness.world.get::<MonsterTides>(group).unwrap().0[&1]
                .alive
                .clone();
            harness.kill(*alive.values().next().unwrap());
        }

        assert_eq!(
            group_log(&mut harness),
            ["7 died 1", "7 died 2", "7 over 0 2", "7 died 3"]
        );
        let tides = &harness.world.get::<MonsterTides>(group).unwrap().0;
        assert!(!tides.get(&1).is_some_and(held));
    }

    #[test]
    fn a_killed_tide_removes_its_members_without_a_death() {
        let (mut harness, group) = ended_group();
        let configs = vec![ConfigId(1), ConfigId(2)];
        start_tide(&mut harness.world, group, 1, configs, 0, 2, 2).unwrap();
        harness.settle();
        harness.log();

        assert!(kill_tide(&mut harness.world, group, 1));
        assert!(!kill_tide(&mut harness.world, group, 1));
        harness.settle();

        let log = group_log(&mut harness);
        assert_eq!(log.len(), 2);
        assert!(log.iter().all(|line| line.starts_with("remove Silent")));
        assert!(
            harness
                .member(group, crate::group::MemberKind::Monster, 1)
                .is_none()
        );
        assert!(
            !harness
                .world
                .get::<MonsterTides>(group)
                .unwrap()
                .0
                .contains_key(&1)
        );
        assert!(!finish_tide(&mut harness.world, group, 1, 0));
    }

    #[test]
    fn a_tide_finishes_when_every_monster_is_killed() {
        use crate::group::MemberKind;
        use crate::records::group_cleared;
        use crate::testing::{Harness, Setup};
        use open_shen_types::Vec3;

        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let configs = vec![ConfigId(1), ConfigId(2)];
        start_tide(&mut harness.world, group, 1, configs, 3, 1, 1).unwrap();
        harness.settle();
        for _ in 0..3 {
            assert!(!group_cleared(&harness.world, group));
            let alive = harness.world.get::<MonsterTides>(group).unwrap().0[&1]
                .alive
                .clone();
            assert_eq!(alive.len(), 1);
            let member = *alive.values().next().unwrap();
            assert!(
                harness
                    .member(group, MemberKind::Monster, 1)
                    .or(harness.member(group, MemberKind::Monster, 2))
                    .is_some()
            );
            harness.kill(member);
        }
        let tide = &harness.world.get::<MonsterTides>(group).unwrap().0[&1];
        assert_eq!(
            (tide.state, tide.killed, tide.created),
            (TideState::Finished, 3, 3)
        );
        let log: Vec<String> = harness
            .log()
            .into_iter()
            .filter(|line| line.starts_with("7"))
            .collect();
        assert_eq!(log, ["7 died 1", "7 died 2", "7 died 3", "7 over"]);
        assert!(group_cleared(&harness.world, group));
    }
}
