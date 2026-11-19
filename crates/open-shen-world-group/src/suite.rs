use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_lua::{GroupScript, ScriptEvent};
use open_shen_types::{ConfigId, GroupId};
use tracing::warn;

use crate::consts::EventType;
use crate::error::GroupError;
use crate::event::{GroupDispatch, GroupEvent, GroupTarget, handle_now, raise};
use crate::group::{Group, GroupMembers, Handling, MemberKind};
use crate::load::notify_suite;
use crate::records::GroupRecords;
use crate::spawn::{MemberBuilders, RemoveMode, SpawnSource, remove_member, spawn_member};
use crate::tide::MonsterTides;
use crate::trigger::TriggerTable;
use crate::variable::reset_variables;
use crate::vm::lua_running;

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SuiteState {
    /// 1-based, 0 = none.
    pub main: u32,
    /// Consumed once by `refresh_suite_index`.
    pub target: u32,
    pub extra: BTreeSet<u32>,
}

/// `RandomOf` is 059's `QuestSuite::Random(list)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuiteRef {
    Next,
    Index(u32),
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

/// The refresh a Lua call asked for, run by `FinishRefresh` after the queued will-refresh.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct PendingRefresh {
    suite: u32,
    chest: ChestRecords,
}

#[derive(Debug)]
pub(crate) struct FinishRefresh(pub Entity);

impl Event for FinishRefresh {}

/// Official `refreshSuiteIndex`.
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
            let banned = suite_script(&script, state.main).is_some_and(|suite| suite.ban_refresh);
            if banned {
                return Ok(state.main);
            }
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
            pick_weighted(&script, &all, exclude, &mut rng).ok_or(GroupError::NoSuchSuite {
                group: group_id,
                suite: 0,
            })?
        }
        SuiteRef::RandomOf(list) => {
            let known: Vec<u32> = list
                .iter()
                .copied()
                .filter(|suite| suite_script(&script, *suite).is_some())
                .collect();
            let mut rng = world.resource_mut::<WorldRng>();
            pick_weighted(&script, &known, 0, &mut rng).ok_or(GroupError::NoSuchSuite {
                group: group_id,
                suite: 0,
            })?
        }
    };
    set_suite(world, group, suite, request.chest_records)?;
    Ok(suite)
}

/// From inside Lua the will-refresh is queued and the rest runs from `FinishRefresh`.
pub fn set_suite(
    world: &mut World,
    group: Entity,
    suite: u32,
    chest: ChestRecords,
) -> Result<(), GroupError> {
    let (script, _) = script_and_state(world, group)?;
    check_suite(&script, suite)?;
    if lua_running(world) {
        let pending = world.get::<PendingRefresh>(group).is_some();
        world
            .entity_mut(group)
            .insert(PendingRefresh { suite, chest });
        if !pending {
            emit(world, GroupDispatch(will_refresh(group)));
            emit(world, FinishRefresh(group));
        }
        return Ok(());
    }
    handle_now(world, will_refresh(group));
    finish_refresh(world, group, suite, chest);
    Ok(())
}

pub(crate) fn on_finish_refresh(world: &mut World, finish: &FinishRefresh) {
    let Some(pending) = world.get::<PendingRefresh>(finish.0).copied() else {
        return;
    };
    world.entity_mut(finish.0).remove::<PendingRefresh>();
    finish_refresh(world, finish.0, pending.suite, pending.chest);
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
    let refreshed = GroupEvent::new(
        EventType::GroupRefresh,
        GroupTarget::Group(group),
        ScriptEvent::default(),
    );
    raise(world, refreshed);
    notify_suite(world, group);
}

fn set_handling(world: &mut World, group: Entity, handling: Handling) {
    if let Some(mut held) = world.get_mut::<Group>(group) {
        held.handling = handling;
    }
}

/// Official `cleanSuite`: gadgets of the new suite stay and revert, the rest goes silently.
fn clean(world: &mut World, group: Entity, script: &GroupScript, suite: u32, chest: ChestRecords) {
    let kept: BTreeSet<ConfigId> = suite_script(script, suite)
        .map(|suite| suite.gadgets.iter().copied().collect())
        .unwrap_or_default();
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
    let builders = world.get_resource::<MemberBuilders>().copied();
    for ((kind, config), entity) in members {
        let gadget = script
            .gadgets
            .iter()
            .find(|gadget| gadget.config_id == config);
        match (kind, gadget, builders) {
            (MemberKind::Gadget, Some(gadget), Some(builders)) if kept.contains(&config) => {
                (builders.revert)(world, entity, gadget);
            }
            _ => remove_member(world, entity, RemoveMode::Silent),
        }
    }
    if let Some(mut table) = world.get_mut::<TriggerTable>(group) {
        table.clear();
    }
    if let Some(mut state) = world.get_mut::<SuiteState>(group) {
        state.extra.clear();
    }
    if let Some(mut tides) = world.get_mut::<MonsterTides>(group) {
        tides.0.clear();
    }
}

/// Official `createSuiteInitConfigEntity`: triggers, monsters, gadgets, regions, NPCs.
pub(crate) fn create(world: &mut World, group: Entity, suite: u32) {
    let Some(held) = world.get::<Group>(group) else {
        return;
    };
    let script = held.script.clone();
    let (scene, group_id) = (held.key.scene, held.key.group);
    let vision_type = held.entry.vision_type.unwrap_or_default();
    let Some(suite_config) = suite_script(&script, suite) else {
        return;
    };
    add_triggers(world, group, &script, suite);
    let records = world
        .get::<GroupRecords>(group)
        .cloned()
        .unwrap_or_default();
    let spawn = |world: &mut World, kind: MemberKind, config: ConfigId| {
        let present = world
            .get::<GroupMembers>(group)
            .is_some_and(|members| members.get(kind, config).is_some());
        if present || records.is_dead(kind, config) {
            return;
        }
        let Some((level, source)) = member_source(&script, kind, config) else {
            warn!("group {group_id}: suite {suite} names missing {kind:?} {config}");
            return;
        };
        let spawned = spawn_member(world, scene, group, group_id, level, vision_type, source);
        if let Err(error) = spawned {
            warn!("{error}");
        }
    };
    let lists = [
        (MemberKind::Monster, &suite_config.monsters),
        (MemberKind::Gadget, &suite_config.gadgets),
        (MemberKind::Region, &suite_config.regions),
        (MemberKind::Npc, &suite_config.npcs),
    ];
    for (kind, configs) in lists {
        for config in configs {
            spawn(world, kind, *config);
        }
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
            table.add(trigger, suite, count);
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

pub fn add_extra_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError> {
    let (script, _) = script_and_state(world, group)?;
    check_suite(&script, suite)?;
    if let Some(mut state) = world.get_mut::<SuiteState>(group) {
        state.extra.insert(suite);
    }
    create(world, group, suite);
    notify_suite(world, group);
    Ok(())
}

pub fn remove_extra_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError> {
    drop_extra_suite(world, group, suite, RemoveMode::Silent)
}

/// As official `Group::killExtraGroupSuite`: only `LIFE_ALIVE` creatures die.
pub fn kill_extra_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError> {
    drop_extra_suite(world, group, suite, RemoveMode::KillIfAlive)
}

/// Drops what no other active suite holds; regions and NPCs go silently whatever `mode` says.
fn drop_extra_suite(
    world: &mut World,
    group: Entity,
    suite: u32,
    mode: RemoveMode,
) -> Result<(), GroupError> {
    let (script, mut state) = script_and_state(world, group)?;
    check_suite(&script, suite)?;
    state.extra.remove(&suite);
    if let Some(mut held) = world.get_mut::<SuiteState>(group) {
        held.extra.remove(&suite);
    }
    let Some(dropped) = suite_script(&script, suite) else {
        return Ok(());
    };
    if let Some(mut table) = world.get_mut::<TriggerTable>(group) {
        table.remove_suite(suite);
        table.drop_defaults(|name| !dropped.triggers.iter().any(|listed| listed == name));
    }
    let still_held = held_members(&script, &state);
    let lists = [
        (MemberKind::Monster, &dropped.monsters),
        (MemberKind::Gadget, &dropped.gadgets),
        (MemberKind::Region, &dropped.regions),
        (MemberKind::Npc, &dropped.npcs),
    ];
    for (kind, configs) in lists {
        for config in configs {
            if still_held.contains(&(kind, *config)) {
                continue;
            }
            let Some(entity) = world
                .get::<GroupMembers>(group)
                .and_then(|members| members.get(kind, *config))
            else {
                continue;
            };
            let member_mode = if matches!(kind, MemberKind::Region | MemberKind::Npc) {
                RemoveMode::Silent
            } else {
                mode
            };
            remove_member(world, entity, member_mode);
        }
    }
    notify_suite(world, group);
    Ok(())
}

/// Official `goToGroupSuite`: the current suite is re-armed, another one set without will-refresh.
pub fn go_to_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError> {
    let (script, state) = script_and_state(world, group)?;
    check_suite(&script, suite)?;
    if suite == state.main {
        let listed = suite_script(&script, suite).map_or(&[][..], |config| &config.triggers);
        if let Some(mut table) = world.get_mut::<TriggerTable>(group) {
            table.remove_suite(suite);
            table.drop_defaults(|name| listed.iter().any(|kept| kept == name));
        }
        create(world, group, suite);
        return Ok(());
    }
    finish_refresh(world, group, suite, ChestRecords::Keep);
    Ok(())
}

fn held_members(script: &GroupScript, state: &SuiteState) -> BTreeSet<(MemberKind, ConfigId)> {
    let mut held = BTreeSet::new();
    for suite in std::iter::once(state.main).chain(state.extra.iter().copied()) {
        let Some(config) = suite_script(script, suite) else {
            continue;
        };
        held.extend(config.monsters.iter().map(|id| (MemberKind::Monster, *id)));
        held.extend(config.gadgets.iter().map(|id| (MemberKind::Gadget, *id)));
        held.extend(config.regions.iter().map(|id| (MemberKind::Region, *id)));
        held.extend(config.npcs.iter().map(|id| (MemberKind::Npc, *id)));
    }
    held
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

fn no_such_suite(group: GroupId, suite: u32) -> GroupError {
    GroupError::NoSuchSuite { group, suite }
}

pub(crate) fn suite_script(
    script: &GroupScript,
    suite: u32,
) -> Option<&open_shen_lua::SuiteScript> {
    let index = usize::try_from(suite.checked_sub(1)?).ok()?;
    script.suites.get(index)
}

fn suite_count(script: &GroupScript) -> u32 {
    u32::try_from(script.suites.len()).unwrap_or(u32::MAX)
}

#[cfg(test)]
pub(crate) mod tests {
    use open_shen_lua::{InitConfig, SuiteScript};
    use open_shen_types::{GroupId, Vec3};

    use super::*;
    use crate::testing::{Harness, Setup};
    use crate::variable::variable;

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
            init_config: init,
            garbage_gadgets: Vec::new(),
        }
    }

    fn init(suite: u32, end_suite: u32, rand_suite: bool) -> InitConfig {
        InitConfig {
            suite,
            end_suite,
            rand_suite,
        }
    }

    #[test]
    fn refresh_suite_index_returns_the_target_once() {
        let script = script(init(1, 0, false), &[1, 1, 1]);
        let mut state = SuiteState {
            main: 1,
            target: 3,
            ..SuiteState::default()
        };
        let mut rng = WorldRng::from_seed(1);
        assert_eq!(refresh_suite_index(&script, &mut state, 0, &mut rng), 3);
        assert_eq!(state.target, 0);
        assert_eq!(refresh_suite_index(&script, &mut state, 0, &mut rng), 1);
    }

    #[test]
    fn refresh_suite_index_stays_on_the_end_suite() {
        let script = script(init(1, 2, false), &[1, 1]);
        let mut state = SuiteState {
            main: 2,
            ..SuiteState::default()
        };
        let mut rng = WorldRng::from_seed(1);
        assert_eq!(refresh_suite_index(&script, &mut state, 0, &mut rng), 2);
    }

    #[test]
    fn refresh_suite_index_falls_back_to_the_init_suite() {
        let script = script(init(2, 3, false), &[1, 1, 1]);
        let mut state = SuiteState {
            main: 1,
            ..SuiteState::default()
        };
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
            let mut state = SuiteState {
                main: 1,
                ..SuiteState::default()
            };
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
        crate::variable::set_variable(&mut harness.world, group, "x", 9).unwrap();
        crate::variable::set_variable(&mut harness.world, group, "kept", 9).unwrap();
        set_suite(&mut harness.world, group, 3, ChestRecords::Keep).unwrap();
        assert_eq!(variable(&harness.world, group, "x"), Some(1));
        assert_eq!(variable(&harness.world, group, "kept"), Some(9));
    }

    #[test]
    fn a_ban_refresh_suite_refuses_a_next_refresh() {
        let (mut harness, group) = loaded();
        set_suite(&mut harness.world, group, 2, ChestRecords::Keep).unwrap();
        let next = RefreshRequest {
            suite: SuiteRef::Next,
            exclude_current: false,
            chest_records: ChestRecords::Keep,
        };
        assert_eq!(refresh(&mut harness.world, group, next).unwrap(), 2);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 2);
        let index = RefreshRequest {
            suite: SuiteRef::Index(3),
            exclude_current: false,
            chest_records: ChestRecords::Keep,
        };
        assert_eq!(refresh(&mut harness.world, group, index).unwrap(), 3);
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

    #[test]
    fn remove_extra_suite_keeps_members_another_suite_holds() {
        let (mut harness, group) = loaded();
        add_extra_suite(&mut harness.world, group, 2).unwrap();
        let four = harness.member(group, MemberKind::Gadget, 4).unwrap();
        let three = harness.member(group, MemberKind::Gadget, 3).unwrap();
        remove_extra_suite(&mut harness.world, group, 2).unwrap();
        assert_eq!(harness.member(group, MemberKind::Gadget, 3), Some(three));
        assert!(harness.member(group, MemberKind::Gadget, 4).is_none());
        assert!(harness.world.get_entity(four).is_err());
        let table = harness.world.get::<TriggerTable>(group).unwrap();
        assert!(table.slot("refreshed").is_some());
    }

    #[test]
    fn kill_extra_suite_spares_a_gadget_without_hp_and_removes_npcs() {
        let (mut harness, group) = loaded();
        add_extra_suite(&mut harness.world, group, 3).unwrap();
        let four = harness.member(group, MemberKind::Gadget, 4).unwrap();
        let npc = harness.member(group, MemberKind::Npc, 6).unwrap();
        harness.log();
        kill_extra_suite(&mut harness.world, group, 3).unwrap();
        harness.settle();
        assert_eq!(harness.member(group, MemberKind::Gadget, 4), Some(four));
        assert!(harness.member(group, MemberKind::Npc, 6).is_none());
        let log = harness.log();
        let removed: Vec<&String> = log
            .iter()
            .filter(|line| line.starts_with("remove"))
            .collect();
        assert_eq!(removed, [&format!("remove Silent {npc}")]);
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
