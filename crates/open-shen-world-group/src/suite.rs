use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_lua::{
    FlowGadgetScript, GadgetScript, GroupScript, MOVING_PLATFORM_USE_CONFIG, ScriptEvent,
    SubFlowType, SuiteDiskScript, SuiteScript,
};
use open_shen_types::{ConfigId, GroupId};
use tracing::{debug, warn};

use crate::api::remove_by_config;
use crate::challenge::FinishReason;
use crate::consts::{EventType, FlowSuitePolicy};
use crate::error::GroupError;
use crate::event::trigger::{TriggerTable, add_default_trigger};
use crate::event::{GroupEvent, GroupTarget, handle_now, raise};
use crate::group::variable::{Variables, reset_variables};
use crate::group::{Group, GroupMembers, Handling, MemberKind};
use crate::load::{GroupLoadHooks, notify_suite};
use crate::records::GroupRecords;
use crate::spawn::{MemberBuilders, RemoveMode, SpawnSource, remove_member, spawn_member};
use crate::tide::MonsterTides;
use crate::tide::pool::PoolMonsterTides;

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SuiteState {
    /// 1-based, 0 = none.
    pub main: u32,
    /// Consumed once by `refresh_suite_index`.
    pub target: u32,
    pub extra: BTreeSet<u32>,
}

/// `RandomOf` is a quest's `QuestSuite::Random(list)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuiteRef {
    Next,
    Index(u32),
    /// No ban check, never excludes the current suite.
    Random,
    RandomOf(Vec<u32>),
}

#[derive(Clone, Debug)]
pub struct RefreshRequest {
    pub suite: SuiteRef,
    pub exclude_current: bool,
    pub chest_records: ChestRecords,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChestRecords {
    Keep,
    Clear,
}

/// Picks the next suite index.
pub(crate) fn refresh_suite_index(
    script: &GroupScript,
    state: &mut SuiteState,
    exclude: u32,
    rng: &mut WorldRng,
) -> u32 {
    if state.target != 0 {
        return std::mem::take(&mut state.target);
    }

    let init = script.init_config;
    if init.is_flow() {
        return init.suite;
    }

    if init.io_type != 0 {
        return 0;
    }

    if init.rand_suite {
        let all: Vec<u32> = (1..=suite_count(script)).collect();
        if let Some(suite) = pick_weighted(script, &all, exclude, rng) {
            return suite;
        }
    }

    if state.main != 0 && state.main == init.end_suite {
        return state.main;
    }

    init.suite
}

/// By `rand_weight` among `among` other than `exclude`, or among all of them if none is left.
fn pick_weighted(
    script: &GroupScript,
    among: &[u32],
    exclude: u32,
    rng: &mut WorldRng,
) -> Option<u32> {
    let weighted: Vec<(u32, u32)> = among
        .iter()
        .filter_map(|suite| Some((*suite, suite_script(script, *suite)?.rand_weight)))
        .filter(|(_, weight)| *weight > 0)
        .collect();
    let others: Vec<(u32, u32)> = weighted
        .iter()
        .copied()
        .filter(|(suite, _)| *suite != exclude)
        .collect();
    let pool = if others.is_empty() { weighted } else { others };

    rng.pick_weighted(&pool).copied()
}

pub fn refresh(
    world: &mut World,
    group: Entity,
    request: RefreshRequest,
) -> Result<u32, GroupError> {
    let (script, mut state) = script_and_state(world, group)?;
    let group_id = script.id;
    let exclude = if request.exclude_current {
        state.main
    } else {
        0
    };

    let suite = match &request.suite {
        SuiteRef::Next => {
            let mut rng = world.resource_mut::<WorldRng>();
            let suite = refresh_suite_index(&script, &mut state, exclude, &mut rng);
            if let Some(mut held) = world.get_mut::<SuiteState>(group) {
                held.target = state.target;
            }

            suite
        }
        SuiteRef::Index(suite) => *suite,
        SuiteRef::Random => {
            let all: Vec<u32> = (1..=suite_count(&script)).collect();
            let mut rng = world.resource_mut::<WorldRng>();

            pick_weighted(&script, &all, 0, &mut rng)
                .ok_or(GroupError::NoSuchSuite { group: group_id, suite: 0 })?
        }
        SuiteRef::RandomOf(list) => {
            let known: Vec<u32> = list
                .iter()
                .copied()
                .filter(|suite| suite_script(&script, *suite).is_some())
                .collect();
            let mut rng = world.resource_mut::<WorldRng>();

            pick_weighted(&script, &known, 0, &mut rng)
                .ok_or(GroupError::NoSuchSuite { group: group_id, suite: 0 })?
        }
    };

    if !script.init_config.is_flow() {
        let forced = request.suite == SuiteRef::Random;
        let deferred = !forced && defers(&script, state.main, suite, state.target);
        if let Some(mut held) = world.get_mut::<SuiteState>(group) {
            held.target = if deferred { suite } else { 0 };
        }

        if deferred {
            let now = world.resource::<WallClock>().now();
            if let Some(mut records) = world.get_mut::<GroupRecords>(group) {
                records.last_refresh = now;
            }

            return Ok(state.main);
        }
    }

    set_suite(world, group, suite, request.chest_records)?;

    Ok(suite)
}

/// Sets the suite at once even inside Lua, where the will-refresh can only queue.
pub fn set_suite(
    world: &mut World,
    group: Entity,
    suite: u32,
    chest: ChestRecords,
) -> Result<(), GroupError> {
    let (script, _) = script_and_state(world, group)?;
    if script.init_config.is_flow() {
        flow_disk(&script, suite)?;
    } else {
        check_suite(&script, suite)?;
    }

    handle_now(world, will_refresh(group));
    finish_refresh(world, group, suite, chest);

    Ok(())
}

fn will_refresh(group: Entity) -> GroupEvent {
    GroupEvent::new(
        EventType::GroupWillRefresh,
        GroupTarget::Group(group),
        ScriptEvent::default(),
    )
}

/// Steps 2 to 6 of `set_suite`: clean muted, reset variables, create, raise `GROUP_REFRESH`.
fn finish_refresh(world: &mut World, group: Entity, suite: u32, chest: ChestRecords) {
    let Some(script) = world.get::<Group>(group).map(|held| held.script.clone()) else {
        return;
    };

    set_handling(world, group, Handling::Muted);
    clean(world, group, &script, suite, chest);
    reset_variables(world, group);
    set_handling(world, group, Handling::Running);
    if let Some(mut state) = world.get_mut::<SuiteState>(group) {
        state.main = suite;
    }

    create(world, group, suite);
    let now = world.resource::<WallClock>().now();
    if let Some(mut records) = world.get_mut::<GroupRecords>(group) {
        records.last_refresh = now;
    }

    // Both set calls put the new suite in `param1`.
    let evt = ScriptEvent { param1: suite.into(), ..ScriptEvent::default() };
    let refreshed = GroupEvent::new(EventType::GroupRefresh, GroupTarget::Group(group), evt);
    raise(world, refreshed);
    notify_suite(world, group);
}

fn set_handling(world: &mut World, group: Entity, handling: Handling) {
    if let Some(mut held) = world.get_mut::<Group>(group) {
        held.handling = handling;
    }
}

/// Gadgets of the new suite revert in place, the rest leaves on `REFRESH`.
fn clean(world: &mut World, group: Entity, script: &GroupScript, suite: u32, chest: ChestRecords) {
    let kept = kept_gadgets(script, suite);
    let members: Vec<((MemberKind, ConfigId), Entity)> = world
        .get::<GroupMembers>(group)
        .map(|members| {
            members
                .0
                .iter()
                .map(|(key, entity)| (*key, *entity))
                .collect()
        })
        .unwrap_or_default();

    // Before the reverts: a kept chest reads `opened_chests` to decide its state.
    if let Some(mut records) = world.get_mut::<GroupRecords>(group) {
        records.clean_for_refresh(chest);
    }

    revert_members(world, script, &kept, members);
    clear_group_runtime(world, group);
}

/// The gadgets a suite keeps through a clean.
fn kept_gadgets(script: &GroupScript, suite: u32) -> BTreeSet<ConfigId> {
    if script.init_config.is_flow() {
        script
            .suite_disk
            .get(&suite)
            .map(|disk| disk.gadgets.iter().map(|gadget| gadget.config_id).collect())
            .unwrap_or_default()
    } else {
        suite_script(script, suite)
            .map(|suite| suite.gadgets.iter().copied().collect())
            .unwrap_or_default()
    }
}

/// Reverts the kept gadgets to their script state and removes every other member.
fn revert_members(
    world: &mut World,
    script: &GroupScript,
    kept: &BTreeSet<ConfigId>,
    members: Vec<((MemberKind, ConfigId), Entity)>,
) {
    let builders = world.get_resource::<MemberBuilders>().copied();
    for ((kind, config), entity) in members {
        let gadget = script
            .gadgets
            .iter()
            .find(|gadget| gadget.config_id == config);
        match (kind, gadget, builders) {
            (MemberKind::Gadget, Some(gadget), Some(builders)) if kept.contains(&config) => {
                // A flow gadget keeps its state.
                let mut gadget = gadget.clone();
                if script.init_config.is_flow() {
                    gadget.state = (builders.state)(world, entity).map(i64::from);
                }

                if !(builders.revert)(world, entity, &gadget) {
                    remove_member(world, entity, RemoveMode::Refresh);
                }
            }
            _ => remove_member(world, entity, RemoveMode::Refresh),
        }
    }
}

/// Empties the triggers, extra suites, challenges and tides, then runs the clean hooks.
fn clear_group_runtime(world: &mut World, group: Entity) {
    if let Some(mut table) = world.get_mut::<TriggerTable>(group) {
        table.clear();
    }

    if let Some(mut state) = world.get_mut::<SuiteState>(group) {
        state.extra.clear();
    }

    crate::challenge::clear(world, group, FinishReason::None);
    if let Some(mut tides) = world.get_mut::<MonsterTides>(group) {
        tides.0.clear();
    }

    if let Some(mut tides) = world.get_mut::<PoolMonsterTides>(group) {
        tides.0.clear();
    }

    // A clean ends with the bin clean: saved parts and boss deaths go too.
    let cleaned = world.resource::<GroupLoadHooks>().cleaned.clone();
    for hook in cleaned {
        hook(world, group);
    }
}

/// Triggers, monsters, gadgets, regions, NPCs.
pub(crate) fn create(world: &mut World, group: Entity, suite: u32) {
    let Some(held) = world.get::<Group>(group) else {
        return;
    };

    let script = held.script.clone();
    if script.init_config.is_flow() {
        if let Err(error) = enter_flow_suite(world, group, suite) {
            warn!("{error}");
        }
        return;
    }

    let kinds = [
        MemberKind::Monster,
        MemberKind::Gadget,
        MemberKind::Region,
        MemberKind::Npc,
    ];
    create_kinds(world, group, &script, suite, &kinds);
}

/// Restores an extra suite on load only: its monsters and gadgets come from the save.
pub(crate) fn restore_extra(world: &mut World, group: Entity, suite: u32) {
    let Some(script) = world.get::<Group>(group).map(|held| held.script.clone()) else {
        return;
    };
    create_kinds(
        world,
        group,
        &script,
        suite,
        &[MemberKind::Region, MemberKind::Npc],
    );
}

fn create_kinds(
    world: &mut World,
    group: Entity,
    script: &GroupScript,
    suite: u32,
    kinds: &[MemberKind],
) {
    let Some(suite_config) = suite_script(script, suite) else {
        return;
    };

    add_triggers(world, group, script, suite);

    for kind in kinds {
        let configs = match kind {
            MemberKind::Monster => &suite_config.monsters,
            MemberKind::Gadget => &suite_config.gadgets,
            MemberKind::Region => &suite_config.regions,
            MemberKind::Npc => &suite_config.npcs,
        };
        for config in configs {
            spawn_missing(world, group, script, *kind, *config, None);
        }
    }
}

/// A member neither present nor dead.
///
/// `gadget` stands in for its script entry when given.
fn spawn_missing(
    world: &mut World,
    group: Entity,
    script: &GroupScript,
    kind: MemberKind,
    config: ConfigId,
    gadget: Option<&GadgetScript>,
) {
    let Some(held) = world.get::<Group>(group) else {
        return;
    };

    let (scene, group_id) = (held.key.scene, held.key.group);
    let vision_type = held.entry.vision_type.unwrap_or_default();
    let present = world
        .get::<GroupMembers>(group)
        .is_some_and(|members| members.get(kind, config).is_some());
    let dead = world
        .get::<GroupRecords>(group)
        .is_some_and(|records| records.is_dead(kind, config));
    if present || dead {
        return;
    }

    let found = match gadget {
        Some(gadget) => Some((gadget.level, SpawnSource::Gadget(gadget))),
        None => member_source(script, kind, config),
    };

    let Some((level, source)) = found else {
        warn!("group {group_id}: a suite names missing {kind:?} {config}");
        return;
    };

    let spawned = spawn_member(world, scene, group, group_id, level, vision_type, source);
    if let Err(error) = spawned {
        warn!("{error}");
    }
}

fn add_triggers(world: &mut World, group: Entity, script: &GroupScript, suite: u32) {
    let Some(suite_config) = suite_script(script, suite) else {
        return;
    };

    for name in &suite_config.triggers {
        let Some(trigger) = script.triggers.iter().find(|trigger| &trigger.name == name) else {
            warn!(
                "group {}: suite {suite} names missing trigger {name}",
                script.id
            );
            continue;
        };

        let count = world
            .get_mut::<GroupRecords>(group)
            .and_then(|mut records| records.trigger_counts.remove(&trigger.config_id))
            .unwrap_or_default();
        if let Some(mut table) = world.get_mut::<TriggerTable>(group) {
            table.add(trigger, count);
        }
    }
}

fn member_source(
    script: &GroupScript,
    kind: MemberKind,
    config: ConfigId,
) -> Option<(u32, SpawnSource<'_>)> {
    match kind {
        MemberKind::Monster => script
            .monsters
            .iter()
            .find(|monster| monster.config_id == config)
            .map(|monster| (monster.level, SpawnSource::Monster(monster))),
        MemberKind::Gadget => script
            .gadgets
            .iter()
            .find(|gadget| gadget.config_id == config)
            .map(|gadget| (gadget.level, SpawnSource::Gadget(gadget))),
        MemberKind::Npc => script
            .npcs
            .iter()
            .find(|npc| npc.config_id == config)
            .map(|npc| (0, SpawnSource::Npc(npc))),
        MemberKind::Region => script
            .regions
            .iter()
            .find(|region| region.config_id == config)
            .map(|region| (0, SpawnSource::Region(region))),
    }
}

/// Adds a suite beside the main one.
///
/// Its dead come back, but not its one-offs.
pub fn add_extra_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError> {
    let (script, _) = script_and_state(world, group)?;
    check_suite(&script, suite)?;
    if let Some(mut state) = world.get_mut::<SuiteState>(group) {
        state.extra.insert(suite);
    }

    forget_deaths(world, group, &script, suite);
    create(world, group, suite);
    notify_suite(world, group);

    Ok(())
}

/// Forgets the deaths of a suite's monsters and gadgets, one-offs aside.
fn forget_deaths(world: &mut World, group: Entity, script: &GroupScript, suite: u32) {
    let Some(suite) = suite_script(script, suite) else {
        return;
    };
    let Some(mut records) = world.get_mut::<GroupRecords>(group) else {
        return;
    };

    records.dead.retain(|(kind, config)| match kind {
        MemberKind::Monster => !suite.monsters.contains(config),
        MemberKind::Gadget => !suite.gadgets.contains(config),
        MemberKind::Region | MemberKind::Npc => true,
    });
}

/// Removes a suite's members and triggers, the main suite too.
pub fn remove_extra_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError> {
    drop_extra_suite(world, group, suite, RemoveMode::Silent)
}

/// Kills an extra suite's monsters and gadgets.
pub fn kill_extra_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError> {
    drop_extra_suite(world, group, suite, RemoveMode::KillIfAlive)
}

/// Drops all a suite lists, whichever other suite lists it too.
///
/// Regions and NPCs go silently whatever `mode` says. The main suite keeps its rules and regions.
fn drop_extra_suite(
    world: &mut World,
    group: Entity,
    suite: u32,
    mode: RemoveMode,
) -> Result<(), GroupError> {
    let (script, state) = script_and_state(world, group)?;
    check_suite(&script, suite)?;
    if let Some(mut held) = world.get_mut::<SuiteState>(group) {
        held.extra.remove(&suite);
    }

    let Some(dropped) = suite_script(&script, suite) else {
        return Ok(());
    };

    // Official takes these too, but waves of older packs list the main suite's.
    let main = suite_script(&script, state.main).filter(|_| suite != state.main);
    let keeps_rule = |name: &String| main.is_some_and(|main| main.triggers.contains(name));
    let keeps_region = |config: &ConfigId| main.is_some_and(|main| main.regions.contains(config));

    if let Some(mut table) = world.get_mut::<TriggerTable>(group) {
        for trigger in dropped.triggers.iter().filter(|name| !keeps_rule(name)) {
            table.delete(trigger);
        }
    }

    let lists = [
        (MemberKind::Monster, &dropped.monsters, mode),
        (MemberKind::Gadget, &dropped.gadgets, mode),
        (MemberKind::Region, &dropped.regions, RemoveMode::Silent),
        (MemberKind::Npc, &dropped.npcs, RemoveMode::Silent),
    ];
    for (kind, configs, mode) in lists {
        for config in configs {
            if kind == MemberKind::Region && keeps_region(config) {
                continue;
            }

            remove_by_config(world, group, kind, *config, mode);
        }
    }

    notify_suite(world, group);

    Ok(())
}

/// Goes on to another suite, never to the current one.
///
/// What stands stays, the variables too: only the triggers change and what's missing is created.
pub fn go_to_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError> {
    let (script, state) = script_and_state(world, group)?;
    let next = suite_script(&script, suite).ok_or_else(|| no_such_suite(script.id, suite))?;
    if suite == state.main {
        return Err(GroupError::SameSuite { group: script.id, suite });
    }
    if script.init_config.rand_suite {
        return Err(GroupError::RandomSuites(script.id));
    }

    // Official 3.4 refuses here, but in play these groups swap all their members.
    if script.init_config.end_suite == 0 {
        debug!(
            "group {} has no end suite, refreshed to suite {suite}",
            script.id
        );
        finish_refresh(world, group, suite, ChestRecords::Keep);
        return Ok(());
    }

    if let Some(mut table) = world.get_mut::<TriggerTable>(group) {
        table.retain(|name| next.triggers.iter().any(|listed| listed == name));
    }

    if let Some(mut state) = world.get_mut::<SuiteState>(group) {
        state.main = suite;
        state.extra.clear();
    }

    forget_deaths(world, group, &script, suite);
    create(world, group, suite);
    notify_suite(world, group);

    Ok(())
}

/// Goes back to the init suite, with chests forgotten.
///
/// No suite history.
pub fn go_back_suite(world: &mut World, group: Entity) -> Result<(), GroupError> {
    let (script, _) = script_and_state(world, group)?;
    let init = script.init_config;
    if init.rand_suite || init.end_suite == 0 {
        return Err(GroupError::NoGoingBack(script.id));
    }

    check_suite(&script, init.suite)?;
    // Returns 0 even when `setSuite` fails, and only logs it.
    if let Err(error) = set_suite(world, group, init.suite, ChestRecords::Clear) {
        warn!("{error}");
    }

    Ok(())
}

/// Goes to a flow suite from a script, where the current suite is refused.
pub fn go_to_flow_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError> {
    let (script, state) = script_and_state(world, group)?;
    flow_disk(&script, suite)?;
    if suite == state.main {
        return Err(GroupError::SameFlowSuite { group: script.id, suite });
    }

    enter_flow_suite(world, group, suite)
}

/// Sets the suite index only, which the next load enters.
pub fn set_flow_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError> {
    let (script, _) = script_and_state(world, group)?;
    flow_disk(&script, suite)?;
    if let Some(mut state) = world.get_mut::<SuiteState>(group) {
        state.main = suite;
    }

    Ok(())
}

/// Refreshes the world quest flow suite, where `force` refreshes the current suite too.
pub fn refresh_world_quest_flow_suite(
    world: &mut World,
    group: Entity,
    suite: u32,
    force: bool,
) -> Result<(), GroupError> {
    let (script, state) = script_and_state(world, group)?;
    let init = script.init_config;
    if !init.is_flow() || init.sub_flow_type != SubFlowType::WorldQuest {
        return Err(GroupError::NotWorldQuestFlow(script.id));
    }

    flow_disk(&script, suite)?;
    if !force && state.main == suite {
        return Ok(());
    }

    // A flow set cleans with `keep_chest_record` false.
    set_suite(world, group, suite, ChestRecords::Clear)
}

/// Enters a flow suite, where `is_init` makes the triggers, monsters and gadgets the disk's.
pub(crate) fn enter_flow_suite(
    world: &mut World,
    group: Entity,
    suite: u32,
) -> Result<(), GroupError> {
    let (script, _) = script_and_state(world, group)?;
    let disk = flow_disk(&script, suite)?;
    forget_flow_deaths(world, group, disk);
    // A variable change raises no event; logic state goes to entities.
    if let Some(mut variables) = world.get_mut::<Variables>(group) {
        for (name, value) in &disk.variables {
            variables.0.insert(name.clone(), *value);
        }
    }

    if let Some(mut table) = world.get_mut::<TriggerTable>(group) {
        table.retain(|name| disk.triggers.iter().any(|kept| kept == name));
    }

    add_flow_triggers(world, group, disk);

    let monsters: BTreeSet<ConfigId> = disk.monsters.iter().copied().collect();
    remove_others(world, group, MemberKind::Monster, &monsters);
    for monster in &disk.monsters {
        spawn_missing(world, group, &script, MemberKind::Monster, *monster, None);
    }

    let gadgets: BTreeSet<ConfigId> = disk.gadgets.iter().map(|gadget| gadget.config_id).collect();
    remove_others(world, group, MemberKind::Gadget, &gadgets);
    create_flow_gadgets(world, group, &script, disk);

    for region in &disk.regions {
        spawn_missing(world, group, &script, MemberKind::Region, *region, None);
    }

    for npc in &disk.npcs {
        spawn_missing(world, group, &script, MemberKind::Npc, *npc, None);
    }

    if let Some(mut state) = world.get_mut::<SuiteState>(group) {
        state.main = suite;
    }

    notify_suite(world, group);

    Ok(())
}

/// Adds an extra flow suite: nothing goes, and `policy` picks the gadgets' states.
pub fn add_extra_flow_suite(
    world: &mut World,
    group: Entity,
    suite: u32,
    policy: FlowSuitePolicy,
) -> Result<(), GroupError> {
    let (script, _) = script_and_state(world, group)?;
    let disk = flow_disk(&script, suite)?;
    forget_flow_deaths(world, group, disk);
    add_flow_triggers(world, group, disk);
    for monster in &disk.monsters {
        spawn_missing(world, group, &script, MemberKind::Monster, *monster, None);
    }

    match policy {
        FlowSuitePolicy::Default => {
            for gadget in &disk.gadgets {
                spawn_missing(
                    world,
                    group,
                    &script,
                    MemberKind::Gadget,
                    gadget.config_id,
                    None,
                );
            }
        }
        FlowSuitePolicy::Complete => create_flow_gadgets(world, group, &script, disk),
    }

    for region in &disk.regions {
        spawn_missing(world, group, &script, MemberKind::Region, *region, None);
    }

    for npc in &disk.npcs {
        spawn_missing(world, group, &script, MemberKind::Npc, *npc, None);
    }

    Ok(())
}

/// Members by config id, whatever their kind.
pub fn remove_extra_flow_suite(
    world: &mut World,
    group: Entity,
    suite: u32,
    policy: FlowSuitePolicy,
) -> Result<(), GroupError> {
    let (script, _) = script_and_state(world, group)?;
    let disk = flow_disk(&script, suite)?;
    drop_flow_members(world, group, disk, policy, RemoveMode::Silent);
    if let Some(mut table) = world.get_mut::<TriggerTable>(group) {
        for name in &disk.triggers {
            table.delete(name);
        }
    }

    Ok(())
}

/// Triggers go first, then monsters and gadgets die.
pub fn kill_extra_flow_suite(
    world: &mut World,
    group: Entity,
    suite: u32,
    policy: FlowSuitePolicy,
) -> Result<(), GroupError> {
    let (script, _) = script_and_state(world, group)?;
    let disk = flow_disk(&script, suite)?;
    if let Some(mut table) = world.get_mut::<TriggerTable>(group) {
        for name in &disk.triggers {
            table.delete(name);
        }
    }

    drop_flow_members(world, group, disk, policy, RemoveMode::KillIfAlive);

    Ok(())
}

/// Forgets the deaths of the disk's monsters and gadgets.
fn forget_flow_deaths(world: &mut World, group: Entity, disk: &SuiteDiskScript) {
    let Some(mut records) = world.get_mut::<GroupRecords>(group) else {
        return;
    };
    records.dead.retain(|(kind, config)| match kind {
        MemberKind::Monster => !disk.monsters.contains(config),
        MemberKind::Gadget => !disk
            .gadgets
            .iter()
            .any(|gadget| gadget.config_id == *config),
        _ => true,
    });
}

/// The disk's triggers are default triggers, held by no suite.
fn add_flow_triggers(world: &mut World, group: Entity, disk: &SuiteDiskScript) {
    for name in &disk.triggers {
        let held = world
            .get::<TriggerTable>(group)
            .is_some_and(|table| table.slot(name).is_some());
        if !held && let Err(error) = add_default_trigger(world, group, name) {
            warn!("{error}");
        }
    }
}

fn remove_others(world: &mut World, group: Entity, kind: MemberKind, keep: &BTreeSet<ConfigId>) {
    let others: Vec<Entity> = world
        .get::<GroupMembers>(group)
        .map(|members| {
            members
                .0
                .iter()
                .filter(|((held, config), _)| *held == kind && !keep.contains(config))
                .map(|(_, entity)| *entity)
                .collect()
        })
        .unwrap_or_default();
    for entity in others {
        remove_member(world, entity, RemoveMode::Silent);
    }
}

/// A present gadget takes the disk state, a missing one spawns in it.
fn create_flow_gadgets(
    world: &mut World,
    group: Entity,
    script: &GroupScript,
    disk: &SuiteDiskScript,
) {
    let builders = world.get_resource::<MemberBuilders>().copied();
    for flow in &disk.gadgets {
        let present = world
            .get::<GroupMembers>(group)
            .and_then(|members| members.get(MemberKind::Gadget, flow.config_id));
        if let Some(gadget) = present {
            if let Some(builders) = builders {
                (builders.set_state)(world, gadget, flow_state(flow));
            }
            continue;
        }

        let Some(entry) = script
            .gadgets
            .iter()
            .find(|gadget| gadget.config_id == flow.config_id)
        else {
            warn!(
                "group {}: flow suite names missing gadget {}",
                script.id, flow.config_id
            );
            continue;
        };

        let gadget = flow_gadget(entry, flow);
        spawn_missing(
            world,
            group,
            script,
            MemberKind::Gadget,
            flow.config_id,
            Some(&gadget),
        );
    }
}

/// The disk's state, and its `platform_info` for a config route only.
fn flow_gadget(entry: &GadgetScript, flow: &FlowGadgetScript) -> GadgetScript {
    let mut gadget = entry.clone();
    gadget.state = Some(flow.state);
    let platform = flow
        .platform
        .filter(|platform| platform.move_type == MOVING_PLATFORM_USE_CONFIG);
    if let Some(platform) = platform {
        // A disk route 0 keeps the script's.
        if platform.route_id != 0 {
            gadget.route_id = Some(platform.route_id);
        }
        gadget.flow_platform = Some(platform);
    }

    gadget
}

fn flow_state(flow: &FlowGadgetScript) -> u32 {
    u32::try_from(flow.state).unwrap_or_default()
}

/// `Complete` spares a gadget whose state is no longer the disk's.
fn drop_flow_members(
    world: &mut World,
    group: Entity,
    disk: &SuiteDiskScript,
    policy: FlowSuitePolicy,
    mode: RemoveMode,
) {
    let builders = world.get_resource::<MemberBuilders>().copied();
    let members: Vec<((MemberKind, ConfigId), Entity)> = world
        .get::<GroupMembers>(group)
        .map(|members| {
            members
                .0
                .iter()
                .map(|(key, entity)| (*key, *entity))
                .collect()
        })
        .unwrap_or_default();
    for ((kind, config), entity) in members {
        if disk.monsters.contains(&config) {
            remove_member(world, entity, mode);
            continue;
        }

        if disk.regions.contains(&config) || disk.npcs.contains(&config) {
            remove_member(world, entity, RemoveMode::Silent);
            continue;
        }

        let Some(flow) = disk
            .gadgets
            .iter()
            .find(|gadget| gadget.config_id == config)
        else {
            continue;
        };

        if kind != MemberKind::Gadget {
            continue;
        }

        let moved_on = policy == FlowSuitePolicy::Complete
            && builders.and_then(|builders| (builders.state)(world, entity))
                != Some(flow_state(flow));
        if !moved_on {
            remove_member(world, entity, mode);
        }
    }
}

/// Whether leaving a `ban_refresh` suite waits, unless `to` is the target.
fn defers(script: &GroupScript, from: u32, to: u32, target: u32) -> bool {
    let banned = |suite| suite_script(script, suite).map(|suite| suite.ban_refresh);
    banned(from) == Some(true) && banned(to) == Some(false) && to != target
}

fn script_and_state(
    world: &World,
    group: Entity,
) -> Result<(std::sync::Arc<GroupScript>, SuiteState), GroupError> {
    let held = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    let state = world.get::<SuiteState>(group).cloned().unwrap_or_default();

    Ok((held.script.clone(), state))
}

fn check_suite(script: &GroupScript, suite: u32) -> Result<(), GroupError> {
    match suite_script(script, suite) {
        Some(_) => Ok(()),
        None => Err(no_such_suite(script.id, suite)),
    }
}

/// Finds the flow disk, where every flow call refuses a group whose `io_type` is not flow.
fn flow_disk(script: &GroupScript, suite: u32) -> Result<&SuiteDiskScript, GroupError> {
    if !script.init_config.is_flow() {
        return Err(GroupError::NotFlow(script.id));
    }

    script
        .suite_disk
        .get(&suite)
        .ok_or_else(|| no_such_suite(script.id, suite))
}

fn no_such_suite(group: GroupId, suite: u32) -> GroupError {
    GroupError::NoSuchSuite { group, suite }
}

pub fn suite_script(script: &GroupScript, suite: u32) -> Option<&SuiteScript> {
    let index = usize::try_from(suite.checked_sub(1)?).ok()?;
    script.suites.get(index)
}

fn suite_count(script: &GroupScript) -> u32 {
    u32::try_from(script.suites.len()).unwrap_or(u32::MAX)
}

#[cfg(test)]
pub(crate) mod tests {
    use open_shen_lua::{FlowPlatform, InitConfig, SuiteScript};
    use open_shen_types::{GroupId, UnixMillis, Vec3};

    use super::*;
    use crate::group::variable::variable;
    use crate::scripts::vm::run_lua_call;
    use crate::testing::{Harness, Setup, TestGadget};

    pub(crate) fn suite(weight: u32) -> SuiteScript {
        SuiteScript {
            monsters: Vec::new(),
            gadgets: Vec::new(),
            regions: Vec::new(),
            npcs: Vec::new(),
            triggers: Vec::new(),
            rand_weight: weight,
            ban_refresh: false,
        }
    }

    fn script(init: InitConfig, weights: &[u32]) -> GroupScript {
        GroupScript {
            id: GroupId(1),
            monsters: Vec::new(),
            npcs: Vec::new(),
            gadgets: Vec::new(),
            regions: Vec::new(),
            points: Vec::new(),
            triggers: Vec::new(),
            variables: Vec::new(),
            suites: weights.iter().copied().map(suite).collect(),
            suite_disk: Default::default(),
            init_config: init,
            garbage_gadgets: Vec::new(),
            monster_pools: Vec::new(),
            pos_follow: Default::default(),
        }
    }

    fn init(suite: u32, end_suite: u32, rand_suite: bool) -> InitConfig {
        InitConfig {
            suite,
            end_suite,
            rand_suite,
            ..InitConfig::default()
        }
    }

    #[test]
    fn refresh_suite_index_returns_the_target_once() {
        let script = script(init(1, 0, false), &[1, 1, 1]);
        let mut state = SuiteState { main: 1, target: 3, ..SuiteState::default() };
        let mut rng = WorldRng::from_seed(1);
        assert_eq!(refresh_suite_index(&script, &mut state, 0, &mut rng), 3);
        assert_eq!(state.target, 0);
        assert_eq!(refresh_suite_index(&script, &mut state, 0, &mut rng), 1);
    }

    #[test]
    fn refresh_suite_index_stays_on_the_end_suite() {
        let script = script(init(1, 2, false), &[1, 1]);
        let mut state = SuiteState { main: 2, ..SuiteState::default() };
        let mut rng = WorldRng::from_seed(1);
        assert_eq!(refresh_suite_index(&script, &mut state, 0, &mut rng), 2);
    }

    #[test]
    fn refresh_suite_index_falls_back_to_the_init_suite() {
        let script = script(init(2, 3, false), &[1, 1, 1]);
        let mut state = SuiteState { main: 1, ..SuiteState::default() };
        let mut rng = WorldRng::from_seed(1);
        assert_eq!(refresh_suite_index(&script, &mut state, 0, &mut rng), 2);
        state.main = 0;
        let no_end = script_with_end(0);
        assert_eq!(refresh_suite_index(&no_end, &mut state, 0, &mut rng), 2);
    }

    fn script_with_end(end_suite: u32) -> GroupScript {
        script(init(2, end_suite, false), &[1, 1, 1])
    }

    #[test]
    fn random_suites_never_pick_the_excluded_suite_when_another_exists() {
        let script = script(init(1, 0, true), &[5, 5, 0]);
        let mut rng = WorldRng::from_seed(9);
        for _ in 0..200 {
            let mut state = SuiteState { main: 1, ..SuiteState::default() };
            assert_eq!(refresh_suite_index(&script, &mut state, 1, &mut rng), 2);
        }

        let single = self::script(init(1, 0, true), &[5]);
        let mut state = SuiteState::default();
        assert_eq!(refresh_suite_index(&single, &mut state, 1, &mut rng), 1);
    }

    #[test]
    fn random_of_picks_only_listed_suites() {
        let script = script(init(1, 0, false), &[1, 1, 1, 1]);
        let mut rng = WorldRng::from_seed(3);
        let mut seen = BTreeSet::new();
        for _ in 0..200 {
            seen.insert(pick_weighted(&script, &[2, 4], 0, &mut rng).unwrap());
        }

        assert_eq!(seen, BTreeSet::from([2, 4]));
        assert_eq!(pick_weighted(&script, &[], 0, &mut rng), None);
    }

    const GROUP: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1, isOneoff = true },
    { config_id = 5, monster_id = 1, pos = { x = 155, y = 0, z = 150 }, level = 1 },
}
gadgets = {
    { config_id = 2, gadget_id = 2, pos = { x = 150, y = 0, z = 160 }, level = 1 },
    { config_id = 3, gadget_id = 3, pos = { x = 150, y = 0, z = 170 }, level = 1 },
    { config_id = 4, gadget_id = 4, pos = { x = 150, y = 0, z = 180 }, level = 1 },
}
npcs = { { config_id = 6, npc_id = 6, pos = { x = 150, y = 0, z = 190 } } }
variables = {
    { config_id = 1, name = "x", value = 1 },
    { config_id = 2, name = "kept", value = 1, no_refresh = true },
}
triggers = {
    { config_id = 11, name = "refreshed", event = EventType.EVENT_GROUP_REFRESH, source = "", action = "action_refreshed", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = {
    { monsters = { 1, 5 }, gadgets = { 2, 3 }, triggers = { "refreshed" }, rand_weight = 100 },
    { gadgets = { 3, 4 }, triggers = { "refreshed" }, rand_weight = 100, ban_refresh = true },
    { gadgets = { 4 }, npcs = { 6 }, rand_weight = 100 },
}
function action_refreshed(context, evt) Record(context, "refreshed") end
"#;

    fn loaded() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        harness.log();

        (harness, group)
    }

    #[test]
    fn set_suite_keeps_gadgets_shared_with_the_new_suite() {
        let (mut harness, group) = loaded();
        let shared = harness.member(group, MemberKind::Gadget, 3).unwrap();
        set_suite(&mut harness.world, group, 2, ChestRecords::Keep).unwrap();
        harness.settle();
        assert_eq!(harness.member(group, MemberKind::Gadget, 3), Some(shared));
        assert!(harness.member(group, MemberKind::Gadget, 2).is_none());
        assert!(harness.member(group, MemberKind::Monster, 5).is_none());
        assert!(harness.member(group, MemberKind::Gadget, 4).is_some());
        assert!(harness.log().contains(&format!("revert 3 {shared}")));
    }

    #[test]
    fn set_suite_resets_variables_except_no_refresh_ones() {
        let (mut harness, group) = loaded();
        crate::group::variable::set_variable(&mut harness.world, group, "x", 9).unwrap();
        crate::group::variable::set_variable(&mut harness.world, group, "kept", 9).unwrap();
        set_suite(&mut harness.world, group, 3, ChestRecords::Keep).unwrap();
        assert_eq!(variable(&harness.world, group, "x"), Some(1));
        assert_eq!(variable(&harness.world, group, "kept"), Some(9));
    }

    fn refresh_to(harness: &mut Harness, group: Entity, suite: SuiteRef) -> u32 {
        let request = RefreshRequest {
            suite,
            exclude_current: true,
            chest_records: ChestRecords::Clear,
        };
        refresh(&mut harness.world, group, request).unwrap()
    }

    fn main_and_target(harness: &Harness, group: Entity) -> (u32, u32) {
        let state = harness.world.get::<SuiteState>(group).unwrap();
        (state.main, state.target)
    }

    #[test]
    fn leaving_a_ban_refresh_suite_waits_as_the_target() {
        let (mut harness, group) = loaded();
        set_suite(&mut harness.world, group, 2, ChestRecords::Keep).unwrap();
        harness.settle();
        let suite_two_gadget = harness.member(group, MemberKind::Gadget, 4).unwrap();
        let mut records = harness.world.get_mut::<GroupRecords>(group).unwrap();
        records.last_refresh = UnixMillis(0);

        assert_eq!(refresh_to(&mut harness, group, SuiteRef::Next), 2);
        assert_eq!(main_and_target(&harness, group), (2, 1));
        assert_eq!(refresh_to(&mut harness, group, SuiteRef::Index(3)), 2);
        assert_eq!(main_and_target(&harness, group), (2, 3));

        harness.settle();
        let now = harness.world.resource::<WallClock>().now();
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert_eq!(records.last_refresh, now);
        let gadget = harness.member(group, MemberKind::Gadget, 4);
        assert_eq!(gadget, Some(suite_two_gadget));
        assert!(harness.member(group, MemberKind::Gadget, 2).is_none());
    }

    #[test]
    fn a_second_refresh_to_the_waiting_target_applies_at_once() {
        let (mut harness, group) = loaded();
        set_suite(&mut harness.world, group, 2, ChestRecords::Keep).unwrap();

        assert_eq!(refresh_to(&mut harness, group, SuiteRef::Index(1)), 2);
        assert_eq!(refresh_to(&mut harness, group, SuiteRef::Index(1)), 1);

        harness.settle();
        assert_eq!(main_and_target(&harness, group), (1, 0));
        assert!(harness.member(group, MemberKind::Gadget, 2).is_some());
        assert!(harness.member(group, MemberKind::Gadget, 4).is_none());
    }

    #[test]
    fn a_forced_random_refresh_leaves_a_ban_refresh_suite_at_once() {
        let (mut harness, group) = loaded();
        set_suite(&mut harness.world, group, 2, ChestRecords::Keep).unwrap();
        refresh_to(&mut harness, group, SuiteRef::Index(3));

        let picked = refresh_to(&mut harness, group, SuiteRef::Random);

        assert_eq!(main_and_target(&harness, group), (picked, 0));
    }

    #[test]
    fn a_forced_random_refresh_can_pick_the_current_suite() {
        let (mut harness, group) = loaded();

        let repeated = (0..50).any(|_| {
            let current = main_and_target(&harness, group).0;
            refresh_to(&mut harness, group, SuiteRef::Random) == current
        });

        assert!(repeated);
    }

    #[test]
    fn a_lua_refresh_reads_the_suite_queued_earlier_in_the_same_call() {
        let (mut harness, group) = loaded();
        let to = |suite| RefreshRequest {
            suite: SuiteRef::Index(suite),
            exclude_current: false,
            chest_records: ChestRecords::Clear,
        };

        let picked = run_lua_call(&mut harness.world, |_, world| {
            let banned = refresh(world, group, to(2)).unwrap();
            let left = refresh(world, group, to(1)).unwrap();

            (banned, left)
        });

        assert_eq!(picked.unwrap(), (2, 2));
        harness.settle();
        assert_eq!(main_and_target(&harness, group), (2, 1));
    }

    #[test]
    fn what_a_lua_call_adds_after_its_refresh_outlives_the_refresh() {
        let (mut harness, group) = loaded();

        run_lua_call(&mut harness.world, |_, world| {
            set_suite(world, group, 3, ChestRecords::Clear).unwrap();
            add_extra_suite(world, group, 1).unwrap();
            crate::group::variable::set_variable(world, group, "x", 9).unwrap();
        })
        .unwrap();
        harness.settle();

        assert!(harness.member(group, MemberKind::Monster, 5).is_some());
        assert!(harness.member(group, MemberKind::Gadget, 4).is_some());
        let state = harness.world.get::<SuiteState>(group).unwrap();
        assert_eq!((state.main, state.extra.clone()), (3, BTreeSet::from([1])));
        assert_eq!(variable(&harness.world, group, "x"), Some(9));
    }

    #[test]
    fn only_leaving_a_ban_refresh_suite_for_an_unbanned_one_defers() {
        let mut script = script(init(1, 0, false), &[1, 1, 1]);
        script.suites[0].ban_refresh = true;
        script.suites[2].ban_refresh = true;

        assert!(defers(&script, 1, 2, 0));
        assert!(defers(&script, 1, 2, 3));
        assert!(!defers(&script, 1, 2, 2));
        assert!(!defers(&script, 1, 3, 0));
        assert!(!defers(&script, 2, 1, 0));
        assert!(!defers(&script, 0, 2, 0));
        assert!(!defers(&script, 1, 9, 0));
    }

    #[test]
    fn group_refresh_is_raised_after_the_new_members_exist() {
        let (mut harness, group) = loaded();
        set_suite(&mut harness.world, group, 2, ChestRecords::Keep).unwrap();
        harness.settle();
        let log = harness.log();
        let spawned = log
            .iter()
            .position(|line| line == "spawn gadget 4")
            .unwrap();
        let refreshed = log.iter().position(|line| line == "7 refreshed").unwrap();
        assert!(spawned < refreshed, "{log:?}");
    }

    const READDED: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 2, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, isOneoff = true },
}
gadgets = { { config_id = 3, gadget_id = 1, pos = { x = 150, y = 0, z = 150 } } }
init_config = { suite = 1 }
suites = {
    { monsters = { 1, 2 }, gadgets = { 3 }, rand_weight = 100 },
    { gadgets = { 3 }, rand_weight = 100 },
}
"#;

    /// `READDED` with every member of its main suite killed.
    fn killed_main_suite() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), READDED)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        for (kind, config) in [
            (MemberKind::Monster, 1),
            (MemberKind::Monster, 2),
            (MemberKind::Gadget, 3),
        ] {
            let member = harness.member(group, kind, config).unwrap();
            remove_member(&mut harness.world, member, RemoveMode::KillIfAlive);
        }
        harness.settle();

        (harness, group)
    }

    #[test]
    fn adding_the_main_suite_again_brings_back_its_dead_but_not_its_one_offs() {
        let (mut harness, group) = killed_main_suite();

        add_extra_suite(&mut harness.world, group, 1).unwrap();
        harness.settle();

        assert!(harness.member(group, MemberKind::Monster, 1).is_some());
        assert!(harness.member(group, MemberKind::Monster, 2).is_none());
        assert!(harness.member(group, MemberKind::Gadget, 3).is_some());
    }

    #[test]
    fn adding_another_suite_brings_back_only_the_dead_it_lists() {
        let (mut harness, group) = killed_main_suite();
        add_extra_suite(&mut harness.world, group, 2).unwrap();
        assert!(harness.member(group, MemberKind::Gadget, 3).is_some());
        assert!(harness.member(group, MemberKind::Monster, 1).is_none());
    }

    #[test]
    fn remove_extra_suite_takes_what_the_main_suite_lists_too() {
        let (mut harness, group) = loaded();
        add_extra_suite(&mut harness.world, group, 2).unwrap();

        remove_extra_suite(&mut harness.world, group, 2).unwrap();

        assert!(harness.member(group, MemberKind::Gadget, 3).is_none());
        assert!(harness.member(group, MemberKind::Gadget, 4).is_none());
        assert!(harness.member(group, MemberKind::Gadget, 2).is_some());
    }

    /// A wave that lists the main suite's rule and region, as the waves of older packs do.
    const SHARED: &str = r#"
regions = {
    { config_id = 1, shape = RegionShape.SPHERE, radius = 5, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 2, shape = RegionShape.SPHERE, radius = 5, pos = { x = 150, y = 0, z = 150 } },
}
triggers = {
    { config_id = 11, name = "shared", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "", trigger_count = 0 },
    { config_id = 12, name = "wave", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = {
    { regions = { 1 }, triggers = { "shared" }, rand_weight = 100 },
    { regions = { 1, 2 }, triggers = { "shared", "wave" }, rand_weight = 100 },
}
"#;

    #[test]
    fn a_removed_suite_leaves_the_main_suite_its_rules_and_regions() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), SHARED)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let held = |harness: &Harness| {
            let table = harness.world.get::<TriggerTable>(group).unwrap();
            let rules = ["shared", "wave"].map(|name| table.slot(name).is_some());
            let regions = [1, 2].map(|id| harness.member(group, MemberKind::Region, id).is_some());

            (rules, regions)
        };

        add_extra_suite(&mut harness.world, group, 2).unwrap();
        assert_eq!(held(&harness), ([true, true], [true, true]));

        remove_extra_suite(&mut harness.world, group, 2).unwrap();
        assert_eq!(held(&harness), ([true, false], [true, false]));

        remove_extra_suite(&mut harness.world, group, 1).unwrap();
        assert_eq!(held(&harness), ([false, false], [false, false]));
    }

    #[test]
    fn the_main_suite_can_be_removed_and_its_members_stay_away_at_load() {
        let (mut harness, group) = loaded();

        remove_extra_suite(&mut harness.world, group, 1).unwrap();
        let present = |harness: &Harness, kind, config| harness.member(group, kind, config);

        assert_eq!(present(&harness, MemberKind::Monster, 5), None);
        assert_eq!(present(&harness, MemberKind::Gadget, 2), None);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.is_dead(MemberKind::Monster, ConfigId(5)));
        assert!(records.is_dead(MemberKind::Gadget, ConfigId(2)));
    }

    /// Suite 1's sleeping guard, whom only `woken` in suite 2 wakes, as on Dragonspine.
    const GUARDED: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 2, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
}
gadgets = { { config_id = 3, gadget_id = 1, pos = { x = 150, y = 0, z = 150 } } }
variables = { { config_id = 1, name = "x", value = 1 } }
triggers = {
    { config_id = 11, name = "opened", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "action_opened", trigger_count = 0 },
    { config_id = 12, name = "refreshed", event = EventType.EVENT_GROUP_REFRESH, source = "", action = "action_opened", trigger_count = 0 },
    { config_id = 13, name = "woken", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "action_opened", trigger_count = 0 },
}
init_config = { suite = 1, end_suite = 3, rand_suite = false }
suites = {
    { monsters = { 1 }, gadgets = { 3 }, triggers = { "opened", "refreshed" }, rand_weight = 100 },
    { monsters = { 2 }, triggers = { "woken", "refreshed" }, rand_weight = 100 },
    { monsters = { 1, 2 }, rand_weight = 100 },
}
function action_opened(context, evt) Record(context, "ran") end
"#;

    fn guarded() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GUARDED)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        harness.log();

        (harness, group)
    }

    #[test]
    fn going_to_a_suite_keeps_who_stands_and_brings_who_is_missing() {
        let (mut harness, group) = guarded();
        let guard = harness.member(group, MemberKind::Monster, 1).unwrap();
        let brazier = harness.member(group, MemberKind::Gadget, 3).unwrap();
        crate::group::variable::set_variable(&mut harness.world, group, "x", 9).unwrap();

        go_to_suite(&mut harness.world, group, 2).unwrap();
        harness.settle();

        assert_eq!(harness.member(group, MemberKind::Monster, 1), Some(guard));
        assert_eq!(harness.member(group, MemberKind::Gadget, 3), Some(brazier));
        assert!(harness.member(group, MemberKind::Monster, 2).is_some());
        assert_eq!(variable(&harness.world, group, "x"), Some(9));
        assert_eq!(harness.log(), ["spawn monster 2"]);
        assert_eq!(main_and_target(&harness, group), (2, 0));
        let table = harness.world.get::<TriggerTable>(group).unwrap();
        let held = ["opened", "refreshed", "woken"].map(|name| table.slot(name).is_some());
        assert_eq!(held, [false, true, true]);
    }

    #[test]
    fn going_to_a_suite_brings_back_the_dead_it_lists() {
        let (mut harness, group) = guarded();
        let guard = harness.member(group, MemberKind::Monster, 1).unwrap();
        remove_member(&mut harness.world, guard, RemoveMode::KillIfAlive);
        harness.settle();

        go_to_suite(&mut harness.world, group, 2).unwrap();
        assert!(harness.member(group, MemberKind::Monster, 1).is_none());

        go_to_suite(&mut harness.world, group, 3).unwrap();
        assert!(harness.member(group, MemberKind::Monster, 1).is_some());
    }

    #[test]
    fn a_group_goes_neither_to_its_own_suite_nor_anywhere_among_random_ones() {
        let (mut harness, group) = guarded();
        let same = go_to_suite(&mut harness.world, group, 1);
        assert!(matches!(same, Err(GroupError::SameSuite { .. })));

        let random = GUARDED.replace("rand_suite = false", "rand_suite = true");
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), &random)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let elsewhere = main_and_target(&harness, group).0 % 3 + 1;
        let refused = go_to_suite(&mut harness.world, group, elsewhere);
        assert!(matches!(refused, Err(GroupError::RandomSuites(_))));
    }

    #[test]
    fn without_an_end_suite_going_to_a_suite_refreshes_the_group_to_it() {
        let (mut harness, group) = loaded();
        crate::group::variable::set_variable(&mut harness.world, group, "x", 9).unwrap();

        go_to_suite(&mut harness.world, group, 2).unwrap();
        harness.settle();

        assert_eq!(main_and_target(&harness, group), (2, 0));
        assert!(harness.member(group, MemberKind::Monster, 5).is_none());
        assert!(harness.member(group, MemberKind::Gadget, 2).is_none());
        assert!(harness.member(group, MemberKind::Gadget, 4).is_some());
        assert_eq!(variable(&harness.world, group, "x"), Some(1));
        assert!(harness.log().contains(&"7 refreshed".to_owned()));
    }

    #[test]
    fn kill_extra_suite_kills_its_gadgets_and_removes_npcs() {
        let (mut harness, group) = loaded();

        add_extra_suite(&mut harness.world, group, 3).unwrap();
        let four = harness.member(group, MemberKind::Gadget, 4).unwrap();
        let npc = harness.member(group, MemberKind::Npc, 6).unwrap();
        harness.log();

        kill_extra_suite(&mut harness.world, group, 3).unwrap();
        harness.settle();

        assert!(harness.member(group, MemberKind::Gadget, 4).is_none());
        assert!(harness.member(group, MemberKind::Npc, 6).is_none());

        let log = harness.log();
        let removed: Vec<&String> = log
            .iter()
            .filter(|line| line.starts_with("remove"))
            .collect();
        let expected = [
            format!("remove KillIfAlive {four}"),
            format!("remove Silent {npc}"),
        ];
        assert_eq!(removed, expected.each_ref());
    }

    #[test]
    fn go_back_suite_returns_to_the_init_suite_and_refuses_random_or_endless_groups() {
        let (mut harness, group) = loaded();
        let no_end = go_back_suite(&mut harness.world, group);
        assert!(matches!(no_end, Err(GroupError::NoGoingBack(_))));

        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), ENDED)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        set_suite(&mut harness.world, group, 2, ChestRecords::Keep).unwrap();
        go_back_suite(&mut harness.world, group).unwrap();
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 1);
    }

    const ENDED: &str = "init_config = { suite = 1, end_suite = 2 }\n\
                         suites = { { rand_weight = 100 }, { rand_weight = 100 } }";

    const FLOW: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 2, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
}
gadgets = {
    { config_id = 3, gadget_id = 1, pos = { x = 150, y = 0, z = 150 }, state = 0 },
    { config_id = 4, gadget_id = 1, pos = { x = 150, y = 0, z = 150 }, route_id = 9 },
    { config_id = 5, gadget_id = 1, pos = { x = 150, y = 0, z = 150 } },
}
regions = { { config_id = 6, shape = RegionShape.SPHERE, radius = 5, pos = { x = 150, y = 0, z = 150 } } }
triggers = {
    { config_id = 11, name = "first", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "action_first", trigger_count = 0 },
    { config_id = 12, name = "second", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "action_second", trigger_count = 0 },
    { config_id = 13, name = "refreshed", event = EventType.EVENT_GROUP_REFRESH, source = "", action = "action_refreshed", trigger_count = 0 },
}
variables = { { config_id = 1, name = "stage", value = 0 } }
init_config = { io_type = 1, suite = 1, end_suite = 2, rand_suite = false }
suite_disk = {
    [1] = {
        monsters = { { config_id = 1 } }, gadgets = { { config_id = 3, state = 0 } }, regions = { 6 },
        triggers = { "first", "refreshed" }, npcs = { },
        variables = { { config_id = 1, name = "stage", value = 1 } }
    },
    [2] = {
        monsters = { { config_id = 2 } },
        gadgets = {
            { config_id = 3, state = 202 },
            { config_id = 4, state = 201, platform_info = { point_id = 0, move_type = 1, route_id = 0, route_index = 3, is_started = false } }
        },
        regions = { }, triggers = { "second" }, npcs = { },
        variables = { { config_id = 1, name = "stage", value = 2 } }
    },
    [3] = {
        monsters = { { config_id = 2 } }, regions = { },
        gadgets = { { config_id = 5, state = 201, platform_info = { point_id = 0, move_type = 3, route_id = 4, route_index = 2, is_started = true } } },
        triggers = { "second", "refreshed" }, npcs = { }, variables = { }
    },
}
function action_first(context, evt) Record(context, "first") end
function action_second(context, evt) Record(context, "second") end
function action_refreshed(context, evt) Record(context, "refreshed " .. evt.param1) end
"#;

    fn flow() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[
                (7, Vec3::new(150.0, 0.0, 150.0), FLOW),
                (8, Vec3::new(150.0, 0.0, 150.0), GROUP),
            ],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        harness.log();

        (harness, group)
    }

    fn members(harness: &Harness, group: Entity) -> Vec<(MemberKind, u32)> {
        let members = harness.world.get::<GroupMembers>(group).unwrap();
        members
            .0
            .keys()
            .map(|(kind, config)| (*kind, config.0))
            .collect()
    }

    fn triggers(harness: &Harness, group: Entity) -> Vec<&'static str> {
        let table = harness.world.get::<TriggerTable>(group).unwrap();
        ["first", "second", "refreshed"]
            .into_iter()
            .filter(|name| table.slot(name).is_some())
            .collect()
    }

    fn gadget(harness: &Harness, group: Entity, config: u32) -> TestGadget {
        let entity = harness.member(group, MemberKind::Gadget, config).unwrap();
        *harness.world.get::<TestGadget>(entity).unwrap()
    }

    #[test]
    fn a_flow_group_loads_into_its_init_suite_disk() {
        let (harness, group) = flow();
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 1);
        assert_eq!(
            members(&harness, group),
            [
                (MemberKind::Monster, 1),
                (MemberKind::Gadget, 3),
                (MemberKind::Region, 6)
            ]
        );
        assert_eq!(triggers(&harness, group), ["first", "refreshed"]);
        assert_eq!(variable(&harness.world, group, "stage"), Some(1));
    }

    #[test]
    fn go_to_flow_suite_swaps_monsters_gadgets_and_triggers_and_keeps_regions() {
        let (mut harness, group) = flow();
        let three = harness.member(group, MemberKind::Gadget, 3).unwrap();
        go_to_flow_suite(&mut harness.world, group, 2).unwrap();
        harness.settle();
        assert_eq!(
            members(&harness, group),
            [
                (MemberKind::Monster, 2),
                (MemberKind::Gadget, 3),
                (MemberKind::Gadget, 4),
                (MemberKind::Region, 6)
            ]
        );
        assert_eq!(harness.member(group, MemberKind::Gadget, 3), Some(three));
        assert_eq!(gadget(&harness, group, 3).state, 202);
        let platform = FlowPlatform {
            move_type: MOVING_PLATFORM_USE_CONFIG,
            route_index: 3,
            ..FlowPlatform::default()
        };

        let route = TestGadget {
            state: 201,
            route_id: Some(9),
            start_route: true,
            flow_platform: Some(platform),
        };

        assert_eq!(gadget(&harness, group, 4), route);
        assert_eq!(triggers(&harness, group), ["second"]);
        assert_eq!(variable(&harness.world, group, "stage"), Some(2));
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 2);
        assert!(harness.log().contains(&"state 3 202".to_owned()));
    }

    #[test]
    fn go_to_flow_suite_refuses_the_current_suite_a_missing_disk_and_a_plain_group() {
        let (mut harness, group) = flow();
        let current = go_to_flow_suite(&mut harness.world, group, 1);
        assert!(matches!(current, Err(GroupError::SameFlowSuite { .. })));
        let missing = go_to_flow_suite(&mut harness.world, group, 9);
        assert!(matches!(missing, Err(GroupError::NoSuchSuite { .. })));
        let scene = harness.world.get::<Group>(group).unwrap().key.scene;
        let plain = harness.load(scene, 8);
        let not_flow = go_to_flow_suite(&mut harness.world, plain, 1);
        assert!(matches!(not_flow, Err(GroupError::NotFlow(_))));
    }

    fn world_quest_flow() -> (Harness, Entity) {
        let source = FLOW.replace("io_type = 1,", "io_type = 1, sub_flow_type = 1,");
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), &source)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        harness.log();

        (harness, group)
    }

    #[test]
    fn a_world_quest_flow_refresh_enters_the_asked_suite_and_raises_the_refresh() {
        let (mut harness, group) = world_quest_flow();
        refresh_world_quest_flow_suite(&mut harness.world, group, 3, false).unwrap();
        harness.settle();
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 3);
        assert!(harness.member(group, MemberKind::Gadget, 5).is_some());
        assert!(harness.member(group, MemberKind::Monster, 1).is_none());
        assert!(harness.log().contains(&"7 refreshed 3".to_owned()));
    }

    #[test]
    fn a_world_quest_flow_refresh_refuses_other_groups_and_a_missing_suite() {
        let (mut harness, group) = flow();
        let scene = harness.world.get::<Group>(group).unwrap().key.scene;
        let plain = harness.load(scene, 8);
        for other in [group, plain] {
            let refused = refresh_world_quest_flow_suite(&mut harness.world, other, 2, false);
            assert!(matches!(refused, Err(GroupError::NotWorldQuestFlow(_))));
        }

        let (mut harness, group) = world_quest_flow();
        let missing = refresh_world_quest_flow_suite(&mut harness.world, group, 9, false);
        assert!(matches!(missing, Err(GroupError::NoSuchSuite { .. })));
    }

    #[test]
    fn an_unforced_world_quest_flow_refresh_to_the_current_suite_does_nothing() {
        let (mut harness, group) = world_quest_flow();
        refresh_world_quest_flow_suite(&mut harness.world, group, 1, false).unwrap();
        harness.settle();
        assert!(harness.log().is_empty());

        refresh_world_quest_flow_suite(&mut harness.world, group, 1, true).unwrap();
        harness.settle();
        assert!(harness.log().contains(&"7 refreshed 1".to_owned()));
    }

    #[test]
    fn set_flow_suite_only_sets_the_suite_the_next_load_enters() {
        let (mut harness, group) = flow();
        set_flow_suite(&mut harness.world, group, 3).unwrap();
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 3);
        assert!(harness.member(group, MemberKind::Gadget, 5).is_none());
        assert!(harness.member(group, MemberKind::Monster, 1).is_some());
    }

    #[test]
    fn add_extra_flow_suite_complete_spawns_disk_states_and_default_script_states() {
        let (mut harness, group) = flow();
        add_extra_flow_suite(&mut harness.world, group, 3, FlowSuitePolicy::Default).unwrap();
        assert_eq!(gadget(&harness, group, 5).state, 0);
        assert!(harness.member(group, MemberKind::Monster, 1).is_some());
        assert!(harness.member(group, MemberKind::Monster, 2).is_some());
        assert_eq!(triggers(&harness, group), ["first", "second", "refreshed"]);

        add_extra_flow_suite(&mut harness.world, group, 2, FlowSuitePolicy::Complete).unwrap();
        assert_eq!(gadget(&harness, group, 3).state, 202);
        assert_eq!(gadget(&harness, group, 4).state, 201);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 1);
    }

    #[test]
    fn remove_extra_flow_suite_complete_spares_a_gadget_whose_state_moved_on() {
        let (mut harness, group) = flow();
        add_extra_flow_suite(&mut harness.world, group, 2, FlowSuitePolicy::Complete).unwrap();
        let four = harness.member(group, MemberKind::Gadget, 4).unwrap();
        (harness.world.resource::<MemberBuilders>().set_state)(&mut harness.world, four, 0);
        remove_extra_flow_suite(&mut harness.world, group, 2, FlowSuitePolicy::Complete).unwrap();
        assert!(harness.member(group, MemberKind::Monster, 2).is_none());
        assert!(harness.member(group, MemberKind::Gadget, 3).is_none());
        assert_eq!(harness.member(group, MemberKind::Gadget, 4), Some(four));
        assert_eq!(triggers(&harness, group), ["first", "refreshed"]);
    }

    #[test]
    fn kill_extra_flow_suite_kills_its_members_and_drops_its_triggers() {
        let (mut harness, group) = flow();
        add_extra_flow_suite(&mut harness.world, group, 3, FlowSuitePolicy::Default).unwrap();
        let two = harness.member(group, MemberKind::Monster, 2).unwrap();
        harness.log();
        kill_extra_flow_suite(&mut harness.world, group, 3, FlowSuitePolicy::Default).unwrap();
        harness.settle();
        assert!(harness.member(group, MemberKind::Monster, 2).is_none());
        assert!(harness.log().contains(&format!("remove KillIfAlive {two}")));
        assert!(harness.member(group, MemberKind::Gadget, 5).is_none());
        assert_eq!(triggers(&harness, group), ["first"]);
    }

    #[test]
    fn a_refresh_of_a_flow_group_enters_its_disk_and_raises_group_refresh() {
        let (mut harness, group) = flow();
        let request = RefreshRequest {
            suite: SuiteRef::Index(3),
            exclude_current: false,
            chest_records: ChestRecords::Clear,
        };

        assert_eq!(refresh(&mut harness.world, group, request).unwrap(), 3);
        harness.settle();
        assert_eq!(
            members(&harness, group),
            [(MemberKind::Monster, 2), (MemberKind::Gadget, 5)]
        );
        let untouched = TestGadget {
            state: 201,
            route_id: None,
            start_route: true,
            flow_platform: None,
        };

        assert_eq!(
            gadget(&harness, group, 5),
            untouched,
            "only a config route platform"
        );
        assert_eq!(triggers(&harness, group), ["second", "refreshed"]);
        assert!(harness.log().contains(&"7 refreshed 3".to_owned()));
    }

    #[test]
    fn a_flow_refresh_leaves_a_kept_gadget_already_in_its_disk_state_alone() {
        let (mut harness, group) = flow();
        go_to_flow_suite(&mut harness.world, group, 2).unwrap();
        harness.settle();
        harness.log();
        let request = RefreshRequest {
            suite: SuiteRef::Index(2),
            exclude_current: false,
            chest_records: ChestRecords::Keep,
        };

        refresh(&mut harness.world, group, request).unwrap();
        harness.settle();
        assert_eq!(gadget(&harness, group, 3).state, 202);
        let log = harness.log();
        assert!(
            !log.iter().any(|line| line.starts_with("state 3")),
            "{log:?}"
        );
    }

    #[test]
    fn a_flow_group_refreshed_to_next_goes_back_to_its_init_suite() {
        let (mut harness, group) = flow();
        go_to_flow_suite(&mut harness.world, group, 2).unwrap();
        let next = RefreshRequest {
            suite: SuiteRef::Next,
            exclude_current: false,
            chest_records: ChestRecords::Clear,
        };

        assert_eq!(refresh(&mut harness.world, group, next).unwrap(), 1);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 1);
    }

    #[test]
    fn one_off_dead_monsters_are_not_respawned_by_a_refresh() {
        let (mut harness, group) = loaded();
        let oneoff = harness.member(group, MemberKind::Monster, 1).unwrap();
        let plain = harness.member(group, MemberKind::Monster, 5).unwrap();
        harness.kill(oneoff);
        harness.kill(plain);
        set_suite(&mut harness.world, group, 1, ChestRecords::Keep).unwrap();
        assert!(harness.member(group, MemberKind::Monster, 1).is_none());
        assert!(harness.member(group, MemberKind::Monster, 5).is_some());
    }
}
