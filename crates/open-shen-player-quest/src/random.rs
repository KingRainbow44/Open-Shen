//! Random parent quests after official `ParentQuestRandomInfo`; only scene encounters roll one.

use std::borrow::Cow;
use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::props::level;
use open_shen_resources::{
    AcceptData, MainQuestRow, OverlaySource, QuestCond, QuestCondType, QuestContent,
    QuestContentType, QuestExec, QuestExecType, QuestTables, RandomElemRow, RandomEntranceRow,
    RandomQuestCond, RandomQuestContent, RandomQuestFilter, RandomQuestFilterType, RandomQuestRow,
    RandomTemplateRow, SubQuestRow, TypeName,
};
use open_shen_types::{MainQuestId, NpcId, QuestId, Vec3};
use tracing::debug;

use crate::occupancy::{StepNpcs, npc_list};
use crate::ops::{QuestOp, Tell, push, push_all};
use crate::reads::WorldReads;
use crate::state::{QuestBook, QuestState};
use crate::tables;

/// Official `isRandomParentQuest`: every id above this is a run-time parent.
const LAST_FIXED_PARENT: u32 = 99_999;
/// Official `isRandomQuest`: every id above this is a run-time step.
const LAST_FIXED_QUEST: u32 = 9_999_999;
pub(crate) const FIRST_RANDOM_QUEST: QuestId = QuestId(LAST_FIXED_QUEST + 1);

pub fn is_random_parent(main: MainQuestId) -> bool {
    main.0 > LAST_FIXED_PARENT
}

pub fn is_random_quest(quest: QuestId) -> bool {
    quest.0 > LAST_FIXED_QUEST
}

/// Wire `ParentQuestRandomInfo`, and each step's run-time id by its template row id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RandomInfo {
    pub entrance_id: u32,
    pub template_id: MainQuestId,
    /// The rolled sample row of each template elem, in elem order.
    pub factors: Vec<u32>,
    pub quest_ids: BTreeMap<QuestId, QuestId>,
}

/// A rolled parent: its info and the rows built for it, not yet the player's.
#[derive(Clone, Debug)]
pub struct Rolled {
    id: MainQuestId,
    info: RandomInfo,
    main: MainQuestRow,
    subs: BTreeMap<QuestId, SubQuestRow>,
    npcs: BTreeMap<QuestId, StepNpcs>,
}

impl Rolled {
    pub fn id(&self) -> MainQuestId {
        self.id
    }

    pub fn info(&self) -> &RandomInfo {
        &self.info
    }

    /// The patterns its `CREATE_PATTERN_GROUP` execs spawn, so the caller can check their scripts.
    pub fn pattern_ids(&self) -> Vec<u32> {
        let create = TypeName::Known(QuestExecType::CreatePatternGroup);
        let mut patterns = Vec::new();
        for row in self.subs.values() {
            let begin = row.accept.iter().flat_map(|accept| &accept.begin_exec);
            let execs = begin.chain(&row.finish_exec).chain(&row.fail_exec);
            for exec in execs.filter(|exec| exec.kind == create) {
                patterns.extend(exec.params.first().and_then(|id| id.parse::<u32>().ok()));
            }
        }

        patterns
    }
}

/// Runtime only: official saves random parents just to fail them at the next scene start.
#[derive(Component, Debug, Default)]
pub struct RandomQuests {
    last_parent_id: u32,
    last_quest_id: u32,
    parents: BTreeMap<MainQuestId, Rolled>,
}

/// What official's entrance filters read off the player while the roll runs.
pub(crate) struct FilterFacts<'a> {
    pub level: u32,
    /// Official `getPlaneDistance` from the player to a scene dummy point, by point name.
    pub point_distance: &'a dyn Fn(&str) -> Option<f32>,
}

/// Official `tryAcceptRandomQuest` up to the accept: an entrance's template rolled into rows.
pub fn roll(world: &mut World, player: Entity, entrance_id: u32) -> Option<Rolled> {
    let data = tables(world);
    let quests = data.quest();
    let (template, factors) = world.resource_scope(|world, mut rng: Mut<WorldRng>| {
        let mut below = |bound| rng.below(bound);
        roll_template(world, player, quests, entrance_id, &mut below)
    })?;
    let contents = elem_contents(quests, template, &factors)?;

    let mut random = take_random(world, player);
    let id = MainQuestId(next_id(&mut random.last_parent_id, LAST_FIXED_PARENT));
    let steps = quests.random_subs_of(template.main_id);
    let quest_ids: BTreeMap<QuestId, QuestId> = steps
        .iter()
        .map(|step| {
            (
                step.id,
                QuestId(next_id(&mut random.last_quest_id, LAST_FIXED_QUEST)),
            )
        })
        .collect();
    world.entity_mut(player).insert(random);

    let info = RandomInfo {
        entrance_id,
        template_id: template.main_id,
        factors,
        quest_ids,
    };
    let built = build(quests, id, info, &steps, &contents);
    if built.is_none() {
        debug!("random template {} did not build", template.main_id);
    }

    built
}

/// Official `generateRandomTemplate` then `generateRandomSampleMap`, read off the player.
fn roll_template<'a>(
    world: &World,
    player: Entity,
    quests: &'a QuestTables,
    entrance_id: u32,
    below: &mut dyn FnMut(u32) -> u32,
) -> Option<(&'a RandomTemplateRow, Vec<u32>)> {
    let entrances = quests.random_entrances.get(entrance_id);
    let Some(entrance) = pick(entrances, |row| row.weight, below) else {
        debug!("random entrance {entrance_id} has no weighted template");
        return None;
    };
    let template = quests
        .random_templates
        .get(MainQuestId(entrance.template_id))?;

    let reads = WorldReads::of(world);
    let location = (reads.location)(world, player);
    let point_distance = |name: &str| {
        let (scene, at) = location?;
        let point = (reads.dummy_point)(world, scene, name)?;
        Some(plane_distance(at, point))
    };
    let facts = FilterFacts {
        level: level(world, player),
        point_distance: &point_distance,
    };
    let factors = roll_factors(quests, template, entrance, &facts, below)?;

    Some((template, factors))
}

/// Official `acceptRandomParentQuest`: the parent is told, then each step is accepted on its conds.
pub fn accept(world: &mut World, player: Entity, rolled: Rolled) -> MainQuestId {
    let id = rolled.id;
    let mut random = take_random(world, player);
    random.parents.insert(id, rolled);
    world.entity_mut(player).insert(random);

    push(world, player, QuestOp::AcceptRandomParent { main: id });

    id
}

/// Official `tryFailAndRemoveRandomParentQuest`: live steps fail, then the steps and parent go.
pub fn fail_and_remove(world: &mut World, player: Entity, main: MainQuestId) {
    let Some(steps) = steps_of(world, player, main) else {
        return;
    };
    let book = world.get::<QuestBook>(player);
    let unfinished = |quest: &QuestId| {
        book.and_then(|book| book.quest(*quest))
            .is_some_and(|live| live.state == QuestState::Unfinished)
    };

    let mut ops = Vec::new();
    for quest in steps {
        if unfinished(&quest) {
            ops.push(QuestOp::Fail { quest });
        }
        ops.push(QuestOp::Remove {
            quest,
            tell: Tell::Client,
            kind: crate::ops::RemoveKind::ParentEnded,
        });
    }
    ops.push(QuestOp::RemoveParent { main });
    push_all(world, player, ops);
}

/// The parent's steps by run-time id, template row order; `None` for a parent not rolled here.
pub(crate) fn steps_of(world: &World, player: Entity, main: MainQuestId) -> Option<Vec<QuestId>> {
    let random = world.get::<RandomQuests>(player)?;
    let rolled = random.parents.get(&main)?;
    Some(rolled.info.quest_ids.values().copied().collect())
}

/// Every step of the random parent holding `quest`, the quest included.
pub(crate) fn steps_with(world: &World, player: Entity, quest: QuestId) -> Vec<QuestId> {
    let Some(random) = world.get::<RandomQuests>(player) else {
        return Vec::new();
    };
    let holds = |rolled: &&Rolled| rolled.info.quest_ids.values().any(|step| *step == quest);
    let rolled = random.parents.values().find(holds);

    rolled.map_or_else(Vec::new, |rolled| {
        rolled.info.quest_ids.values().copied().collect()
    })
}

pub(crate) fn info_of(world: &World, player: Entity, main: MainQuestId) -> Option<&RandomInfo> {
    let random = world.get::<RandomQuests>(player)?;
    random.parents.get(&main).map(|rolled| &rolled.info)
}

/// Official `findQuestConfigId`: a random step's template row id, else the quest's own.
pub(crate) fn config_id(world: &World, player: Entity, quest: QuestId) -> QuestId {
    if !is_random_quest(quest) {
        return quest;
    }

    let random = world.get::<RandomQuests>(player);
    let parents = random
        .into_iter()
        .flat_map(|random| random.parents.values());
    let config = parents
        .flat_map(|rolled| &rolled.info.quest_ids)
        .find(|(_, runtime)| **runtime == quest);

    config.map_or(quest, |(config, _)| *config)
}

/// A random step's NPC lists; `None` for a fixed quest or one whose parent is gone.
pub(crate) fn step_npcs(world: &World, player: Entity, quest: QuestId) -> Option<StepNpcs> {
    let random = world.get::<RandomQuests>(player)?;
    let mut parents = random.parents.values();

    parents.find_map(|rolled| rolled.npcs.get(&quest).cloned())
}

/// Official `exclusive_npc_quest_map_` and `shared_npc_quest_map_`: live random steps naming it.
pub(crate) fn steps_naming(world: &World, player: Entity, npc: NpcId) -> Vec<QuestId> {
    let Some(random) = world.get::<RandomQuests>(player) else {
        return Vec::new();
    };
    let steps = random.parents.values().flat_map(|rolled| &rolled.npcs);

    steps
        .filter(|(_, npcs)| npcs.exclusive.contains(&npc) || npcs.shared.contains(&npc))
        .map(|(quest, _)| *quest)
        .collect()
}

/// Drops a removed parent's rows.
pub(crate) fn forget(world: &mut World, player: Entity, main: MainQuestId) {
    if let Some(mut random) = world.get_mut::<RandomQuests>(player) {
        random.parents.remove(&main);
    }
}

/// Official `findPlayerQuestExcelConfig`: a random step's built row, else the table's.
pub(crate) fn sub_row<'a>(
    world: &World,
    player: Entity,
    quests: &'a QuestTables,
    quest: QuestId,
) -> Option<Cow<'a, SubQuestRow>> {
    if !is_random_quest(quest) {
        return quests.subs.get(quest).map(Cow::Borrowed);
    }

    let random = world.get::<RandomQuests>(player)?;
    let row = random
        .parents
        .values()
        .find_map(|rolled| rolled.subs.get(&quest));

    row.cloned().map(Cow::Owned)
}

/// Official `findPlayerParentQuestExcelConfig`.
pub(crate) fn main_row<'a>(
    world: &World,
    player: Entity,
    quests: &'a QuestTables,
    main: MainQuestId,
) -> Option<Cow<'a, MainQuestRow>> {
    if !is_random_parent(main) {
        return quests.mains.get(main).map(Cow::Borrowed);
    }

    let random = world.get::<RandomQuests>(player)?;
    let rolled = random.parents.get(&main)?;

    Some(Cow::Owned(rolled.main.clone()))
}

fn take_random(world: &mut World, player: Entity) -> RandomQuests {
    world
        .entity_mut(player)
        .take::<RandomQuests>()
        .unwrap_or_default()
}

/// Official `generateRandomParentQuestId` and `generateRandomQuestId`; wraps back to the floor.
fn next_id(last: &mut u32, last_fixed: u32) -> u32 {
    if *last <= last_fixed || *last == u32::MAX {
        *last = last_fixed + 1;
    }
    *last += 1;
    *last
}

pub(crate) fn plane_distance(from: Vec3, to: Vec3) -> f32 {
    let (dx, dz) = (from.x - to.x, from.z - to.z);
    (dx * dx + dz * dz).sqrt()
}

/// Official `weightSelectOne`: `None` when every weight is 0.
fn pick<'a, T>(
    items: &'a [T],
    weight: impl Fn(&T) -> u32,
    below: &mut dyn FnMut(u32) -> u32,
) -> Option<&'a T> {
    let total: u32 = items.iter().map(&weight).sum();
    if total == 0 {
        return None;
    }

    let mut roll = below(total);
    for item in items {
        if roll < weight(item) {
            return Some(item);
        }
        roll -= weight(item);
    }

    None
}

/// Official `generateRandomSampleMap`: per elem, one weighted sample row the filters pass.
pub(crate) fn roll_factors(
    quests: &QuestTables,
    template: &RandomTemplateRow,
    entrance: &RandomEntranceRow,
    facts: &FilterFacts,
    below: &mut dyn FnMut(u32) -> u32,
) -> Option<Vec<u32>> {
    let filters: Vec<&RandomQuestFilter> = entrance
        .filter_list
        .iter()
        .filter(|filter| filter.filter_type != RandomQuestFilterType::None)
        .collect();
    let or = entrance.filter_logic_type == open_shen_resources::LogicType::Or;

    let mut factors = Vec::new();
    for elem in &template.elem_list {
        let pool = quests.elem_pool(elem.pool_id);
        if pool.is_empty() {
            debug!("elem pool {} has no rows", elem.pool_id);
            return None;
        }
        let valid: Vec<&RandomElemRow> = pool
            .into_iter()
            .filter(|row| sample_valid(&filters, or, row, facts))
            .collect();
        let row = pick(&valid, |row| row.weight, below)?;
        factors.push(row.id);
    }

    Some(factors)
}

/// The filters over one sample row: any passing under `LOGIC_OR`, else all.
fn sample_valid(
    filters: &[&RandomQuestFilter],
    or: bool,
    row: &RandomElemRow,
    facts: &FilterFacts,
) -> bool {
    let mut valid = true;
    for filter in filters {
        valid = factor_valid(filter, row, facts);
        if valid == or {
            break;
        }
    }

    valid
}

/// Official `isFactorValid`: a row without the filter's placeholder passes it.
fn factor_valid(filter: &RandomQuestFilter, row: &RandomElemRow, facts: &FilterFacts) -> bool {
    row.sample_list
        .iter()
        .filter(|sample| *sample.kind == *filter.filter_factor)
        .all(|sample| value_valid(filter, &sample.content, facts))
}

fn value_valid(filter: &RandomQuestFilter, value: &str, facts: &FilterFacts) -> bool {
    match filter.filter_type {
        RandomQuestFilterType::PlayerPosRing => in_ring(&filter.filter_param_list, value, facts),
        // Official also refuses an NPC another quest holds; no quest here records one.
        RandomQuestFilterType::Npc => value.parse::<u32>().is_ok(),
        RandomQuestFilterType::PlayerLevel => level_in(value, facts.level),
        RandomQuestFilterType::None => true,
    }
}

/// Official ring filter; without both bounds its max is -1, so nothing passes.
fn in_ring(params: &[u32], point: &str, facts: &FilterFacts) -> bool {
    let (min, max) = match params {
        [min, max, ..] => (*min as f32, *max as f32),
        _ => (0.0, -1.0),
    };
    (facts.point_distance)(point).is_some_and(|distance| min <= distance && distance <= max)
}

/// `"low,high"`; one value or none makes both 0, as official.
fn level_in(value: &str, level: u32) -> bool {
    let bounds: Result<Vec<u32>, _> = value.split(',').map(str::parse).collect();
    let Ok(bounds) = bounds else {
        return false;
    };
    let (low, high) = match bounds[..] {
        [low, high, ..] => (low, high),
        _ => (0, 0),
    };

    low <= level && level <= high
}

/// Official `generateElemContentMap`: every placeholder of each elem from its rolled sample row.
pub(crate) fn elem_contents(
    quests: &QuestTables,
    template: &RandomTemplateRow,
    factors: &[u32],
) -> Option<BTreeMap<Box<str>, Box<str>>> {
    if template.elem_list.len() != factors.len() {
        return None;
    }

    let mut contents = BTreeMap::new();
    for (elem, factor) in template.elem_list.iter().zip(factors) {
        let row = quests.random_elems.get(*factor)?;
        for name in &elem.name {
            let sample = row.sample_list.iter().find(|sample| sample.kind == *name)?;
            contents.insert(name.clone(), sample.content.clone());
        }
    }

    Some(contents)
}

/// Official `replaceElemContent`: every placeholder replaced, in name order.
pub(crate) fn substitute(text: &str, contents: &BTreeMap<Box<str>, Box<str>>) -> String {
    let mut out = text.to_owned();
    for (name, content) in contents {
        out = out.replace(&**name, content);
    }
    out
}

/// Official `strToNum`: empty text is 0, anything else must parse whole.
fn number(text: &str) -> Option<i64> {
    if text.is_empty() {
        return Some(0);
    }
    text.parse::<i32>().ok().map(i64::from)
}

/// The rows official `ParentQuestRandomInfo::init` builds; `None` when a param stays unparsable.
fn build(
    quests: &QuestTables,
    id: MainQuestId,
    info: RandomInfo,
    steps: &[&RandomQuestRow],
    contents: &BTreeMap<Box<str>, Box<str>>,
) -> Option<Rolled> {
    let template = quests.random_mains.get(info.template_id)?;
    let main = MainQuestRow {
        id,
        ..template.clone()
    };

    let mut subs = BTreeMap::new();
    let mut npcs = BTreeMap::new();
    for step in steps {
        let row = build_step(step, id, &info.quest_ids, contents)?;
        npcs.insert(row.id, step_npcs_of(step, contents)?);
        subs.insert(row.id, row);
    }

    Some(Rolled {
        id,
        info,
        main,
        subs,
        npcs,
    })
}

/// Official `initChildQuestConfig`'s NPC lists; `None` when either keeps a piece that is no id.
pub(crate) fn step_npcs_of(
    step: &RandomQuestRow,
    contents: &BTreeMap<Box<str>, Box<str>>,
) -> Option<StepNpcs> {
    Some(StepNpcs {
        exclusive: npc_list(&step.exclusive_npc_list, contents)?,
        shared: npc_list(&step.shared_npc_list, contents)?,
        places: Vec::new(),
        priority: step.exclusive_npc_priority,
    })
}

/// Official `initChildQuestConfig` for one step: quest state params move to run-time ids.
pub(crate) fn build_step(
    step: &RandomQuestRow,
    parent: MainQuestId,
    ids: &BTreeMap<QuestId, QuestId>,
    contents: &BTreeMap<Box<str>, Box<str>>,
) -> Option<SubQuestRow> {
    let runtime = |config: i64| {
        let config = QuestId(u32::try_from(config).ok()?);
        ids.get(&config).map(|quest| i64::from(quest.0))
    };
    let conds = step
        .accept_cond
        .iter()
        .map(|cond| build_cond(cond, contents, &runtime))
        .collect::<Option<Vec<_>>>()?;
    let accept = AcceptData {
        cond_comb: step.accept_cond_comb,
        conds,
        begin_exec: build_execs(&step.begin_exec, contents, &runtime)?,
        source: OverlaySource::Official,
    };
    let contents_of = |list: &[RandomQuestContent]| {
        list.iter()
            .map(|content| build_content(content, contents, &runtime))
            .collect::<Option<Vec<_>>>()
    };

    Some(SubQuestRow {
        id: *ids.get(&step.id)?,
        main: parent,
        order: step.order,
        show_type: step.show_type,
        accept: Some(accept),
        finish_cond_comb: step.finish_cond_comb,
        finish_cond: contents_of(&step.finish_cond)?,
        fail_cond_comb: step.fail_cond_comb,
        fail_cond: contents_of(&step.fail_cond)?,
        finish_exec: build_execs(&step.finish_exec, contents, &runtime)?,
        fail_exec: build_execs(&step.fail_exec, contents, &runtime)?,
        finish_parent: step.finish_parent,
        fail_parent: step.fail_parent,
        is_rewind: step.is_rewind,
        ..SubQuestRow::default()
    })
}

fn build_cond(
    cond: &RandomQuestCond,
    contents: &BTreeMap<Box<str>, Box<str>>,
    runtime: &dyn Fn(i64) -> Option<i64>,
) -> Option<QuestCond> {
    let state = [QuestCondType::StateEqual, QuestCondType::StateNotEqual];
    let maps_quest = cond.kind.known().is_some_and(|kind| state.contains(&kind));
    Some(QuestCond {
        kind: cond.kind.clone(),
        params: params(&cond.params, contents, maps_quest, runtime)?,
        ..QuestCond::default()
    })
}

fn build_content(
    content: &RandomQuestContent,
    contents: &BTreeMap<Box<str>, Box<str>>,
    runtime: &dyn Fn(i64) -> Option<i64>,
) -> Option<QuestContent> {
    let state = [
        QuestContentType::QuestStateEqual,
        QuestContentType::QuestStateNotEqual,
    ];
    let maps_quest = content
        .kind
        .known()
        .is_some_and(|kind| state.contains(&kind));
    let count = substitute(&content.count, contents);
    Some(QuestContent {
        kind: content.kind.clone(),
        params: params(&content.params, contents, maps_quest, runtime)?,
        param_str: substitute(&content.param_str, contents).into(),
        count: if count.is_empty() {
            0
        } else {
            count.parse().ok()?
        },
    })
}

/// Each param substituted and parsed; the first moves to its run-time id when `maps_quest`.
fn params(
    texts: &[Box<str>],
    contents: &BTreeMap<Box<str>, Box<str>>,
    maps_quest: bool,
    runtime: &dyn Fn(i64) -> Option<i64>,
) -> Option<Vec<i64>> {
    let mut params = Vec::new();
    for (index, text) in texts.iter().enumerate() {
        let value = number(&substitute(text, contents))?;
        let mapped = if maps_quest && index == 0 {
            runtime(value).unwrap_or(value)
        } else {
            value
        };
        params.push(mapped);
    }

    Some(params)
}

/// Official `initExecVecParam`: `ROLLBACK_QUEST` steps move to run-time ids, 0 for a stranger.
fn build_execs(
    execs: &[QuestExec],
    contents: &BTreeMap<Box<str>, Box<str>>,
    runtime: &dyn Fn(i64) -> Option<i64>,
) -> Option<Vec<QuestExec>> {
    let rollback = TypeName::Known(QuestExecType::RollbackQuest);

    let mut built = Vec::new();
    for exec in execs {
        let mut params = Vec::new();
        for param in &exec.params {
            let text = substitute(param, contents);
            if exec.kind != rollback || text.is_empty() {
                params.push(text.into());
                continue;
            }
            let id = text.parse::<u32>().ok()?;
            let id = if id == 0 {
                0
            } else {
                runtime(i64::from(id)).unwrap_or(0)
            };
            params.push(id.to_string().into());
        }
        built.push(QuestExec {
            kind: exec.kind.clone(),
            params,
        });
    }

    Some(built)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use open_shen_proto::game as wire;
    use open_shen_resources::QuestElemSample;
    use open_shen_types::SceneId;

    use super::*;
    use crate::scripts::{NpcScript, ParentQuestScript, QuestScript, QuestScripts, ScriptPoint};
    use crate::testing::{
        Harness, PLACED, RANDOM_ENTRANCE, RANDOM_FIRST, RANDOM_NPC, RANDOM_SAMPLE, RANDOM_SECOND,
        RANDOM_TEMPLATE, RANDOM_VAR, of, test_tables,
    };

    const PARENT: MainQuestId = MainQuestId(100_001);
    const FIRST: QuestId = QuestId(10_000_001);
    const SECOND: QuestId = QuestId(10_000_002);

    fn facts(level: u32, distance: Option<f32>) -> FilterFacts<'static> {
        let point_distance: &'static dyn Fn(&str) -> Option<f32> = match distance {
            Some(50.0) => &|_| Some(50.0),
            Some(_) => &|_| Some(30.0),
            None => &|_| None,
        };
        FilterFacts {
            level,
            point_distance,
        }
    }

    fn filter(
        filter_type: RandomQuestFilterType,
        factor: &str,
        params: &[u32],
    ) -> RandomQuestFilter {
        RandomQuestFilter {
            filter_type,
            filter_factor: factor.into(),
            filter_param_list: params.to_vec(),
        }
    }

    fn sample_row(id: u32, samples: &[(&str, &str)]) -> RandomElemRow {
        let sample_list = samples
            .iter()
            .map(|&(kind, content)| QuestElemSample {
                kind: kind.into(),
                content: content.into(),
            })
            .collect();
        RandomElemRow {
            id,
            pool_id: 1,
            weight: 1,
            sample_list,
        }
    }

    fn rolled(harness: &mut Harness) -> MainQuestId {
        let rolled = roll(&mut harness.world, harness.player, RANDOM_ENTRANCE).unwrap();
        let id = accept(&mut harness.world, harness.player, rolled);
        harness.settle();
        id
    }

    #[test]
    fn run_time_ids_start_above_the_fixed_ids_and_wrap_back() {
        let mut last = 0;

        assert_eq!(next_id(&mut last, LAST_FIXED_PARENT), 100_001);
        assert_eq!(next_id(&mut last, LAST_FIXED_PARENT), 100_002);
        last = u32::MAX;
        assert_eq!(next_id(&mut last, LAST_FIXED_QUEST), 10_000_001);
        assert!(is_random_parent(PARENT) && !is_random_parent(MainQuestId(99_999)));
        assert!(is_random_quest(FIRST) && !is_random_quest(QuestId(9_999_999)));
    }

    #[test]
    fn a_weighted_pick_walks_the_weights_and_refuses_all_zero() {
        let weights: [u32; 3] = [0, 10, 30];
        let at = |roll: u32| move |_: u32| roll;

        assert_eq!(pick(&weights, |w| *w, &mut at(9)), Some(&10));
        assert_eq!(pick(&weights, |w| *w, &mut at(10)), Some(&30));
        assert_eq!(pick(&[0_u32, 0], |w| *w, &mut at(0)), None);
    }

    #[test]
    fn the_level_filter_reads_a_low_high_pair_and_nothing_else() {
        assert!(level_in("1,5", 3));
        assert!(!level_in("1,5", 6));
        assert!(!level_in("3", 3));
        assert!(!level_in("x,5", 3));
    }

    #[test]
    fn the_ring_filter_needs_both_bounds_and_a_known_point() {
        assert!(in_ring(&[40, 100], "Pos1", &facts(1, Some(50.0))));
        assert!(!in_ring(&[40, 100], "Pos1", &facts(1, Some(30.0))));
        assert!(!in_ring(&[40, 100], "Pos1", &facts(1, None)));
        assert!(!in_ring(&[], "Pos1", &facts(1, Some(50.0))));
    }

    #[test]
    fn filters_pass_a_row_without_their_placeholder_and_combine_by_the_logic() {
        let level = filter(RandomQuestFilterType::PlayerLevel, "{PlayerLevel}", &[]);
        let ring = filter(RandomQuestFilterType::PlayerPosRing, "{Pos}", &[40, 100]);
        let both = [&level, &ring];
        let low = sample_row(1, &[("{PlayerLevel}", "1,5"), ("{Pos}", "Pos1")]);
        let no_factor = sample_row(2, &[("{Other}", "1")]);
        let far = facts(3, Some(30.0));

        assert!(!sample_valid(&both, false, &low, &far));
        assert!(sample_valid(&both, true, &low, &far));
        assert!(sample_valid(&both, false, &no_factor, &far));
        assert!(sample_valid(&[], false, &low, &far));
    }

    #[test]
    fn placeholders_fill_from_the_rolled_rows_and_unknown_text_stays() {
        let quests = test_tables();
        let template = quests.random_templates.get(RANDOM_TEMPLATE).unwrap();

        let contents = elem_contents(&quests, template, &[RANDOM_SAMPLE]).unwrap();

        assert_eq!(substitute("{GlobalVar}:{Other}", &contents), "9002:{Other}");
        assert!(elem_contents(&quests, template, &[]).is_none());
        assert!(elem_contents(&quests, template, &[1]).is_none());
    }

    #[test]
    fn a_built_step_points_its_quest_params_at_run_time_ids() {
        let text = |values: &[&str]| values.iter().map(|&value| value.into()).collect();
        let ids = BTreeMap::from([(RANDOM_FIRST, FIRST), (RANDOM_SECOND, SECOND)]);
        let contents = BTreeMap::from([("{Pattern}".into(), "7".into())]);
        let step = RandomQuestRow {
            id: RANDOM_SECOND,
            accept_cond: vec![
                RandomQuestCond {
                    kind: TypeName::Known(QuestCondType::StateEqual),
                    params: text(&["3000001", "3", ""]),
                },
                RandomQuestCond {
                    kind: TypeName::Known(QuestCondType::StateEqual),
                    params: text(&["99902", "3", ""]),
                },
            ],
            finish_cond: vec![RandomQuestContent {
                kind: TypeName::Known(QuestContentType::QuestStateEqual),
                params: text(&["3000001", "3"]),
                count: "2".into(),
                ..RandomQuestContent::default()
            }],
            fail_exec: vec![
                QuestExec {
                    kind: TypeName::Known(QuestExecType::RollbackQuest),
                    params: text(&["3000001", "42", ""]),
                },
                QuestExec {
                    kind: TypeName::Known(QuestExecType::CreatePatternGroup),
                    params: text(&["{Pattern}", "Pos1"]),
                },
            ],
            ..RandomQuestRow::default()
        };

        let row = build_step(&step, PARENT, &ids, &contents).unwrap();

        assert_eq!((row.id, row.main), (SECOND, PARENT));
        let conds = &row.accept.as_ref().unwrap().conds;
        assert_eq!(conds[0].params, [10_000_001, 3, 0]);
        assert_eq!(conds[1].params, [99902, 3, 0]);
        assert_eq!(row.finish_cond[0].params, [10_000_001, 3]);
        assert_eq!(row.finish_cond[0].count, 2);
        let rollback: Vec<&str> = row.fail_exec[0].params.iter().map(|p| &**p).collect();
        assert_eq!(rollback, ["10000001", "0", ""]);
        assert_eq!(&*row.fail_exec[1].params[0], "7");
        let unfilled = RandomQuestRow {
            accept_cond: vec![RandomQuestCond {
                kind: TypeName::Known(QuestCondType::StateEqual),
                params: text(&["{Missing}"]),
            }],
            ..step
        };
        assert!(build_step(&unfilled, PARENT, &ids, &contents).is_none());
    }

    #[test]
    fn a_rolled_parent_is_told_with_its_info_and_its_open_step_starts() {
        let mut harness = Harness::new();

        let parent = rolled(&mut harness);

        assert_eq!(parent, PARENT);
        assert_eq!(
            harness.book().quest(FIRST).unwrap().state,
            QuestState::Unfinished
        );
        assert!(harness.book().quest(SECOND).is_none());
        let var = crate::vars::quest_global_var(&harness.world, harness.player, RANDOM_VAR);
        assert_eq!(var, 5);
        let sent = harness.sent();
        let parents: Vec<wire::FinishedParentQuestUpdateNotify> = of(&sent);
        let told = &parents[0].parent_quest_list[0];
        assert!(told.is_random);
        let info = told.random_info.as_ref().unwrap();
        let expected = (RANDOM_ENTRANCE, RANDOM_TEMPLATE.0, &[RANDOM_SAMPLE][..]);
        assert_eq!(
            (info.entrance_id, info.template_id, &info.factor_list[..]),
            expected
        );
        let updates: Vec<wire::QuestListUpdateNotify> = of(&sent);
        let first = &updates[0].quest_list[0];
        assert_eq!(
            (first.quest_id, first.quest_config_id),
            (FIRST.0, RANDOM_FIRST.0)
        );
    }

    #[test]
    fn a_finished_step_accepts_the_step_waiting_on_it_and_the_last_ends_the_parent() {
        let mut harness = Harness::new();
        let parent = rolled(&mut harness);

        harness.push(QuestOp::Finish { quest: FIRST });
        assert_eq!(
            harness.book().quest(SECOND).unwrap().state,
            QuestState::Unfinished
        );
        harness.push(QuestOp::Finish { quest: SECOND });

        let state = harness.book().parent(parent).map(|parent| parent.state);
        assert_eq!(state, Some(crate::state::ParentQuestState::Finished));
    }

    fn place_random_npc(harness: &mut Harness) {
        let npc = NpcScript {
            id: RANDOM_NPC,
            room_id: 0,
            point: ScriptPoint {
                scene_id: SceneId(3),
                name: "NpcPoint".into(),
                placed: None,
            },
        };
        let script = QuestScript {
            npcs: vec![npc],
            ..QuestScript::default()
        };
        let parent = ParentQuestScript {
            quest: BTreeMap::from([(RANDOM_FIRST, script.clone()), (RANDOM_SECOND, script)]),
            ..ParentQuestScript::default()
        };
        let parents = HashMap::from([(RANDOM_TEMPLATE, parent)]);
        let (scripts, _) = QuestScripts::resolve(parents, |_, _| Some(PLACED));
        harness.world.insert_resource(scripts);
    }

    #[test]
    fn a_step_waits_on_an_npc_another_parent_holds_and_starts_once_it_is_freed() {
        let mut harness = Harness::new();
        place_random_npc(&mut harness);
        let state = |harness: &Harness, quest| harness.book().quest(quest).map(|live| live.state);

        rolled(&mut harness);
        rolled(&mut harness);
        let waiting = QuestId(10_000_003);
        assert_eq!(state(&harness, waiting), Some(QuestState::Unstarted));

        harness.push(QuestOp::Finish { quest: FIRST });

        assert_eq!(state(&harness, waiting), Some(QuestState::Unfinished));
    }

    #[test]
    fn a_freed_npc_goes_to_the_finished_steps_sibling_before_another_parents_step() {
        let mut harness = Harness::new();
        place_random_npc(&mut harness);
        let state = |harness: &Harness, quest| harness.book().quest(quest).map(|live| live.state);

        rolled(&mut harness);
        rolled(&mut harness);
        let waiting = QuestId(10_000_003);

        let mut random = harness
            .world
            .get_mut::<RandomQuests>(harness.player)
            .unwrap();
        let first = random.parents.get_mut(&PARENT).unwrap();
        let npcs = first.npcs[&FIRST].clone();
        first.npcs.insert(SECOND, npcs);

        harness.push(QuestOp::Finish { quest: FIRST });

        assert_eq!(state(&harness, SECOND), Some(QuestState::Unfinished));
        assert_eq!(state(&harness, waiting), Some(QuestState::Unstarted));
    }

    #[test]
    fn a_step_lists_its_filled_exclusive_npcs_and_priority() {
        let mut harness = Harness::new();
        rolled(&mut harness);

        let npcs = step_npcs(&harness.world, harness.player, FIRST).unwrap();

        assert_eq!((npcs.exclusive, npcs.shared), (vec![RANDOM_NPC], vec![]));
        assert_eq!(
            steps_naming(&harness.world, harness.player, RANDOM_NPC),
            [FIRST]
        );
    }

    #[test]
    fn fail_and_remove_drops_the_steps_the_parent_and_their_rows() {
        let mut harness = Harness::new();
        let parent = rolled(&mut harness);
        harness.sent();

        fail_and_remove(&mut harness.world, harness.player, parent);
        harness.settle();

        assert!(harness.book().quest(FIRST).is_none());
        assert!(harness.book().parent(parent).is_none());
        assert!(steps_of(&harness.world, harness.player, parent).is_none());
        let deleted: Vec<wire::QuestDelNotify> = of(&harness.sent());
        assert!(deleted.iter().any(|del| del.quest_id == FIRST.0));
    }

    #[test]
    fn random_quests_stay_out_of_the_save() {
        let mut harness = Harness::new();
        let parent = rolled(&mut harness);

        let bin = crate::persist::to_bin(harness.book());

        assert!(bin.quests.iter().all(|quest| quest.quest_id != FIRST.0));
        assert!(bin.parents.iter().all(|saved| saved.main_id != parent.0));
    }
}
