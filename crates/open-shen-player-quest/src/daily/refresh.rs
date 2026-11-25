//! Official `generateDailyTask`, pure: today's tasks from the pools, the draws passed in.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_resources::{
    CityTaskOpenRow, DailyTaskConditionType, DailyTaskFinishExecRow, DailyTaskPoolRow,
    DailyTaskRow, DailyTaskSatisfiedCond, DailyTaskType, LogicType, Table,
};
use open_shen_types::QuestId;

/// The scale of `CommonPool::related_tag_prob`.
pub(crate) const RELATED_TAG_PROB_SCALE: u32 = 10_000;

pub(crate) struct GenerateInput<'a> {
    pub count: usize,
    pub rows: &'a Table<DailyTaskRow>,
    pub refresh_times: u32,
    /// `CONST_VALUE_DAILY_TASK_OPEN_CUSTOM_POOL`: the tasks of the refresh with that index.
    pub custom: &'a [Vec<u32>],
    pub sure: &'a BTreeSet<u32>,
    /// The front of the possible pool queue; `None` while the queue is empty.
    pub possible: Option<&'a BTreeSet<u32>>,
    /// Quest tasks the common pool skips, by `cycle_spent`.
    pub cycle_spent: &'a BTreeSet<u32>,
    /// `None` while the pack's `Server/DailyTaskPool.json` is empty.
    pub common: Option<CommonPool<'a>>,
}

pub(crate) struct CommonPool<'a> {
    /// From `open_cities`.
    pub cities: &'a [&'a CityTaskOpenRow],
    pub pool: &'a Table<DailyTaskPoolRow>,
    /// The pool rows whose conds hold for the player, by `conds_hold`.
    pub satisfied: &'a BTreeSet<u32>,
    /// `CONST_VALUE_DAILY_TASK_RELATED_TAG_EFFECT_PROB` over `RELATED_TAG_PROB_SCALE`.
    pub related_tag_prob: u32,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Generated {
    /// In the order picked.
    pub tasks: Vec<u32>,
    /// Official `random_city_id_`; 0 when the common pool did not run.
    pub random_city: u32,
    /// The sure pool for the next refresh.
    pub sure_kept: BTreeSet<u32>,
    /// Whether the front possible pool was used up, issuing or not.
    pub possible_popped: bool,
    /// Pools that fell back to the backup list, whose cycle counts start over.
    pub cycle_resets: Vec<u32>,
}

/// Official `generateDailyTask`; `below(n)` must be uniform in `0..n`.
pub(crate) fn generate(input: &GenerateInput, below: &mut dyn FnMut(u32) -> u32) -> Generated {
    let mut generated = Generated::default();
    choose_custom(input, &mut generated.tasks);
    generated.sure_kept = choose_sure(input, &mut generated.tasks);
    generated.possible_popped = choose_possible(input, &mut generated.tasks, below);

    if let Some(common) = &input.common {
        let (tasks, resets) = (&mut generated.tasks, &mut generated.cycle_resets);
        generated.random_city = choose_common(input, common, tasks, resets, below);
    }
    generated
}

/// The cities official's common pool picks from: open quest finished, the filter honoured.
pub(crate) fn open_cities<'a>(
    cities: &'a [CityTaskOpenRow],
    filter: u32,
    finished: &dyn Fn(QuestId) -> bool,
) -> Vec<&'a CityTaskOpenRow> {
    let wanted = |city: &&CityTaskOpenRow| filter == 0 || city.city_id == filter;
    let open = cities.iter().filter(wanted);
    open.filter(|city| finished(city.quest_id)).collect()
}

/// Official `chooseTaskFromRefreshTimesConfig`: each list sorted at load.
fn choose_custom(input: &GenerateInput, tasks: &mut Vec<u32>) {
    let Some(list) = input.custom.get(input.refresh_times as usize) else {
        return;
    };
    let ids: BTreeSet<u32> = list.iter().copied().collect();
    for id in ids {
        if tasks.len() >= input.count {
            return;
        }
        if input.rows.contains(id) && !tasks.contains(&id) {
            tasks.push(id);
        }
    }
}

/// Official `isDailyTaskAvailableInQuestCycle`, negated; a task without a row has no limit.
pub(crate) fn cycle_spent(
    rows: &Table<DailyTaskRow>,
    limits: &Table<DailyTaskFinishExecRow>,
    counts: &BTreeMap<u32, u32>,
) -> BTreeSet<u32> {
    let mut spent = BTreeSet::new();
    for (&task, &count) in counts {
        let is_quest = rows
            .get(task)
            .is_some_and(|row| row.task_type == DailyTaskType::Quest);
        let limit = limits.get(task).map(|row| row.cycle_count);
        if is_quest && limit.is_some_and(|limit| count >= limit) {
            spent.insert(task);
        }
    }

    spent
}

/// Official `chooseTaskFromSurePool`: what is not issued stays, an unknown task is dropped.
fn choose_sure(input: &GenerateInput, tasks: &mut Vec<u32>) -> BTreeSet<u32> {
    if tasks.len() >= input.count {
        return input.sure.clone();
    }

    let mut kept = BTreeSet::new();
    for &id in input.sure {
        if !input.rows.contains(id) {
            continue;
        }
        let issuable =
            tasks.len() < input.count && !tasks.contains(&id) && meets_tags_of(input, tasks, id);
        if issuable {
            tasks.push(id);
        } else {
            kept.insert(id);
        }
    }

    kept
}

/// Official `chooseTaskFromPossiblePool`, grouped by pool in id order; `true` when it popped.
fn choose_possible(
    input: &GenerateInput,
    tasks: &mut Vec<u32>,
    below: &mut dyn FnMut(u32) -> u32,
) -> bool {
    let Some(front) = input.possible else {
        return false;
    };
    if tasks.len() >= input.count {
        return false;
    }

    let mut groups: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &id in front {
        let Some(row) = input.rows.get(id) else {
            continue;
        };
        if !tasks.contains(&id) {
            groups.entry(row.pool_id).or_default().push(id);
        }
    }
    for mut group in groups.into_values() {
        group.retain(|&id| meets_tags_of(input, tasks, id));
        if group.is_empty() {
            continue;
        }
        tasks.push(group[below(group.len() as u32) as usize]);
        if tasks.len() >= input.count {
            break;
        }
    }

    true
}

/// `meets_exclude_tags` against the issued tasks; no pool table means no tags.
fn meets_tags_of(input: &GenerateInput, tasks: &[u32], id: u32) -> bool {
    let Some(common) = &input.common else {
        return true;
    };
    let Some(row) = common.pool.get(id) else {
        return true;
    };

    meets_exclude_tags(row, &exclude_tags(common.pool, tasks))
}

/// Official `chooseTaskFromCommonPool`: one task per sampled pool, the size not checked inside.
fn choose_common(
    input: &GenerateInput,
    common: &CommonPool,
    tasks: &mut Vec<u32>,
    cycle_resets: &mut Vec<u32>,
    below: &mut dyn FnMut(u32) -> u32,
) -> u32 {
    if tasks.len() >= input.count || common.cities.is_empty() {
        return 0;
    }
    let num = input.count - tasks.len();
    let city = common.cities[below(common.cities.len() as u32) as usize];
    let pools = random_select(&pools_of(input.rows, city.city_id), num, below);

    let mut related_tag = 0;
    for pool in pools {
        let candidates = candidates(input, common, pool, tasks, related_tag, below);
        if candidates.is_empty() {
            choose_backup(input.rows, city, tasks);
            cycle_resets.push(pool);
            continue;
        }
        let Some(picked) = weight_select(&candidates, below) else {
            continue;
        };
        if related_tag == 0 {
            related_tag = common.pool.get(picked).map_or(0, |row| row.related_tag);
        }
        tasks.push(picked);
    }
    city.city_id
}

/// The pool's weighted rows official may draw; sharing the first pick's related tag narrows them.
fn candidates(
    input: &GenerateInput,
    common: &CommonPool,
    pool: u32,
    tasks: &[u32],
    related_tag: u32,
    below: &mut dyn FnMut(u32) -> u32,
) -> Vec<(u32, u32)> {
    let excluded = exclude_tags(common.pool, tasks);
    let mut all = Vec::new();
    let mut related = Vec::new();
    for task in input.rows.iter().filter(|task| task.pool_id == pool) {
        let Some(row) = common.pool.get(task.id) else {
            continue;
        };

        let drawable = common.satisfied.contains(&row.id)
            && meets_exclude_tags(row, &excluded)
            && !tasks.contains(&row.id)
            && row.weight != 0
            && !input.cycle_spent.contains(&row.id);
        if !drawable {
            continue;
        }

        all.push((row.id, row.weight));
        if row.related_tag != 0 && row.related_tag == related_tag {
            related.push((row.id, row.weight));
        }
    }

    if !related.is_empty() && below(RELATED_TAG_PROB_SCALE) < common.related_tag_prob {
        return related;
    }

    all
}

/// Official `isDailyTaskSatisfied`'s comb: `NONE` the first cond, `AND` all, `OR` any typed one.
pub(crate) fn conds_hold(
    row: &DailyTaskPoolRow,
    holds: &dyn Fn(&DailyTaskSatisfiedCond) -> bool,
) -> bool {
    let conds = &row.satisfied_cond;
    match row.satisfied_cond_comb {
        LogicType::None => conds.first().is_none_or(holds),
        LogicType::And => conds.iter().all(holds),
        LogicType::Or => conds
            .iter()
            .filter(|cond| cond.cond_type != DailyTaskConditionType::None)
            .any(holds),
        _ => false,
    }
}

/// Official `addOneTask`'s exclude tags: each picked task's non-zero tags, packed from index 0.
fn exclude_tags(pool: &Table<DailyTaskPoolRow>, tasks: &[u32]) -> Vec<BTreeSet<u32>> {
    let mut excluded: Vec<BTreeSet<u32>> = Vec::new();
    for row in tasks.iter().filter_map(|id| pool.get(*id)) {
        let tags = row.tag_vec.iter().filter(|tag| tag.value != 0);
        for (index, tag) in tags.enumerate() {
            if excluded.len() <= index {
                excluded.resize_with(index + 1, BTreeSet::new);
            }
            excluded[index].insert(tag.value);
        }
    }

    excluded
}

/// Official `isMeetExcludeTag`: the tag at an index fails when that index's set holds it.
fn meets_exclude_tags(row: &DailyTaskPoolRow, excluded: &[BTreeSet<u32>]) -> bool {
    let mut tags = row.tag_vec.iter().enumerate();
    !tags.any(|(index, tag)| {
        tag.value != 0
            && excluded
                .get(index)
                .is_some_and(|set| set.contains(&tag.value))
    })
}

/// The city's pool ids, each once, in task id order.
fn pools_of(rows: &Table<DailyTaskRow>, city: u32) -> Vec<u32> {
    let mut pools = Vec::new();
    for row in rows.iter().filter(|row| row.city_id == city) {
        if !pools.contains(&row.pool_id) {
            pools.push(row.pool_id);
        }
    }
    pools
}

/// Official `RandomUtils::randomSelect`: selection sampling, which keeps the source order.
fn random_select(source: &[u32], mut num: usize, below: &mut dyn FnMut(u32) -> u32) -> Vec<u32> {
    if num == 0 || source.is_empty() {
        return Vec::new();
    }
    if num >= source.len() {
        return source.to_vec();
    }
    if num == 1 {
        return vec![source[below(source.len() as u32) as usize]];
    }

    let mut picked = Vec::new();
    for (index, &item) in source.iter().enumerate() {
        if (below((source.len() - index) as u32) as usize) < num {
            picked.push(item);
            num -= 1;
            if num == 0 {
                break;
            }
        }
    }
    picked
}

/// Official `weightSelectOne`; `None` when the weights sum to 0 or past `u32`.
fn weight_select(candidates: &[(u32, u32)], below: &mut dyn FnMut(u32) -> u32) -> Option<u32> {
    let total = candidates
        .iter()
        .try_fold(0u32, |sum, &(_, weight)| sum.checked_add(weight))?;
    if total == 0 {
        return None;
    }
    let mut draw = below(total);
    for &(id, weight) in candidates {
        if draw < weight {
            return Some(id);
        }
        draw -= weight;
    }
    None
}

/// Official `chooseTaskFromBackupPool`: the first listed task not picked yet, at most one.
fn choose_backup(rows: &Table<DailyTaskRow>, city: &CityTaskOpenRow, tasks: &mut Vec<u32>) {
    let backup = city.backup_vec.iter().copied();
    let mut fresh = backup.filter(|id| !tasks.contains(id) && rows.contains(*id));
    if let Some(id) = fresh.next() {
        tasks.push(id);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::DailyTaskTag;

    use super::*;

    static NONE: BTreeSet<u32> = BTreeSet::new();

    fn task(id: u32, city_id: u32, pool_id: u32) -> DailyTaskRow {
        DailyTaskRow {
            id,
            city_id,
            pool_id,
            task_type: DailyTaskType::Scene,
            ..DailyTaskRow::default()
        }
    }

    fn rows() -> Table<DailyTaskRow> {
        let rows = vec![
            task(101, 1, 11),
            task(102, 1, 11),
            task(103, 1, 12),
            task(104, 1, 13),
            task(105, 1, 14),
            task(201, 2, 21),
            task(901, 1, 19),
            task(902, 1, 19),
        ];
        Table::from_rows("tasks", rows).unwrap()
    }

    fn city(city_id: u32, quest: u32, backup_vec: Vec<u32>) -> CityTaskOpenRow {
        CityTaskOpenRow {
            city_id,
            quest_id: QuestId(quest),
            backup_vec,
        }
    }

    fn weighted(id: u32, weight: u32) -> DailyTaskPoolRow {
        DailyTaskPoolRow {
            id,
            weight,
            ..DailyTaskPoolRow::default()
        }
    }

    fn tagged(id: u32, weight: u32, tags: &[u32]) -> DailyTaskPoolRow {
        let tag_vec = tags.iter().map(|&value| DailyTaskTag { value }).collect();
        DailyTaskPoolRow {
            tag_vec,
            ..weighted(id, weight)
        }
    }

    fn related(id: u32, weight: u32, related_tag: u32) -> DailyTaskPoolRow {
        DailyTaskPoolRow {
            related_tag,
            ..weighted(id, weight)
        }
    }

    fn pool(rows: Vec<DailyTaskPoolRow>) -> Table<DailyTaskPoolRow> {
        Table::from_rows("pool", rows).unwrap()
    }

    fn every_id(pool: &Table<DailyTaskPoolRow>) -> BTreeSet<u32> {
        pool.iter().map(|row| row.id).collect()
    }

    /// Answers each draw in turn, checking the bound official would pass.
    fn draws(script: &[(u32, u32)]) -> impl FnMut(u32) -> u32 + '_ {
        let mut next = script.iter();
        move |bound| {
            let &(want, value) = next.next().expect("an unscripted draw");
            assert_eq!(bound, want, "draw bound");
            value
        }
    }

    fn input<'a>(
        rows: &'a Table<DailyTaskRow>,
        count: usize,
        refresh_times: u32,
        custom: &'a [Vec<u32>],
        common: Option<CommonPool<'a>>,
    ) -> GenerateInput<'a> {
        GenerateInput {
            count,
            rows,
            refresh_times,
            custom,
            sure: &NONE,
            possible: None,
            cycle_spent: &NONE,
            common,
        }
    }

    #[test]
    fn the_sure_pool_issues_after_the_custom_pool_and_keeps_what_did_not_fit() {
        let rows = rows();
        let custom = vec![vec![101]];
        let sure = BTreeSet::from([101, 103, 104, 105, 7]);

        let input = GenerateInput {
            sure: &sure,
            ..input(&rows, 3, 0, &custom, None)
        };
        let generated = generate(&input, &mut draws(&[]));

        assert_eq!(generated.tasks, [101, 103, 104]);
        assert_eq!(generated.sure_kept, BTreeSet::from([101, 105]));
    }

    #[test]
    fn a_sure_task_a_picked_task_s_tag_excludes_stays_for_the_next_refresh() {
        let rows = rows();
        let open = city_one();
        let cities: Vec<&CityTaskOpenRow> = open.iter().collect();
        let pool = pool(vec![tagged(101, 0, &[4]), tagged(103, 0, &[4])]);
        let common = CommonPool {
            cities: &cities,
            pool: &pool,
            satisfied: &NONE,
            related_tag_prob: 0,
        };
        let custom = vec![vec![101]];
        let sure = BTreeSet::from([103]);

        let input = GenerateInput {
            sure: &sure,
            ..input(&rows, 2, 0, &custom, Some(common))
        };
        // City 1, pool 11, no candidate: backup 901.
        let generated = generate(&input, &mut draws(&[(1, 0), (5, 0)]));

        assert_eq!(generated.tasks, [101, 901]);
        assert_eq!(generated.sure_kept, BTreeSet::from([103]));
    }

    #[test]
    fn the_possible_pool_issues_one_task_per_pool_and_pops_its_front() {
        let rows = rows();
        let front = BTreeSet::from([101, 102, 103, 201, 7]);
        let sure = BTreeSet::from([201]);

        let input = GenerateInput {
            sure: &sure,
            possible: Some(&front),
            ..input(&rows, 3, 9, &[], None)
        };
        // Pool 11 picks 102 of 101 and 102; pool 12 its only 103, which fills the day.
        let generated = generate(&input, &mut draws(&[(2, 1), (1, 0)]));

        assert_eq!(generated.tasks, [201, 102, 103]);
        assert!(generated.possible_popped);
    }

    #[test]
    fn a_full_day_leaves_the_possible_pool_queued() {
        let rows = rows();
        let custom = vec![vec![101, 102]];
        let front = BTreeSet::from([103]);

        let input = GenerateInput {
            possible: Some(&front),
            ..input(&rows, 2, 0, &custom, None)
        };
        let generated = generate(&input, &mut draws(&[]));

        assert_eq!(generated.tasks, [101, 102]);
        assert!(!generated.possible_popped);
    }

    #[test]
    fn a_spent_quest_task_is_no_candidate_and_its_empty_pool_resets() {
        let rows = rows();
        let open = city_one();
        let cities: Vec<&CityTaskOpenRow> = open.iter().collect();
        let pool = pool(vec![weighted(101, 1), weighted(102, 1)]);
        let satisfied = every_id(&pool);
        let common = CommonPool {
            cities: &cities,
            pool: &pool,
            satisfied: &satisfied,
            related_tag_prob: 0,
        };
        let spent = BTreeSet::from([101, 102]);

        let input = GenerateInput {
            cycle_spent: &spent,
            ..input(&rows, 1, 9, &[], Some(common))
        };
        // City 1, pool 11 sampled; both its tasks spent, so the backup.
        let generated = generate(&input, &mut draws(&[(1, 0), (5, 0)]));

        assert_eq!(generated.tasks, [901]);
        assert_eq!(generated.cycle_resets, [11]);
    }

    #[test]
    fn a_quest_task_is_spent_once_its_count_reaches_the_cycle_count() {
        let quest = |id| DailyTaskRow {
            task_type: DailyTaskType::Quest,
            ..task(id, 1, 11)
        };
        let rows = Table::from_rows("tasks", vec![quest(1), quest(2), quest(3), task(4, 1, 11)]);
        let limit = |id, cycle_count| DailyTaskFinishExecRow {
            id,
            cycle_count,
            ..DailyTaskFinishExecRow::default()
        };
        let limits = vec![limit(1, 2), limit(2, 2), limit(4, 1)];
        let limits = Table::from_rows("limits", limits).unwrap();
        let counts = BTreeMap::from([(1, 2), (2, 1), (3, 9), (4, 5)]);

        let spent = cycle_spent(&rows.unwrap(), &limits, &counts);

        assert_eq!(spent, BTreeSet::from([1]));
    }

    #[test]
    fn the_first_refresh_takes_the_custom_pool_in_id_order() {
        let rows = rows();
        let custom = vec![vec![201, 103, 101, 7]];

        let generated = generate(&input(&rows, 4, 0, &custom, None), &mut draws(&[]));

        assert_eq!(generated.tasks, [101, 103, 201]);
        assert_eq!(generated.random_city, 0);
    }

    #[test]
    fn a_refresh_past_the_custom_lists_issues_nothing_without_weights() {
        let rows = rows();
        let custom = vec![vec![101, 102]];

        let generated = generate(&input(&rows, 4, 1, &custom, None), &mut draws(&[]));

        assert!(generated.tasks.is_empty());
    }

    #[test]
    fn generate_never_exceeds_the_daily_count() {
        let rows = rows();
        let custom = vec![vec![101, 102, 103, 104, 105]];

        let generated = generate(&input(&rows, 2, 0, &custom, None), &mut draws(&[]));

        assert_eq!(generated.tasks, [101, 102]);
    }

    #[test]
    fn the_common_pool_draws_one_weighted_task_per_sampled_pool_of_a_random_city() {
        let rows = rows();
        let open = [city(1, 1, vec![901]), city(2, 2, Vec::new())];
        let cities: Vec<&CityTaskOpenRow> = open.iter().collect();
        let weights = [(101, 1), (102, 3), (103, 5), (104, 5), (105, 5)];
        let pool = pool(weights.map(|(id, weight)| weighted(id, weight)).into());
        let satisfied = every_id(&pool);
        let common = CommonPool {
            cities: &cities,
            pool: &pool,
            satisfied: &satisfied,
            related_tag_prob: 0,
        };

        // City 0; pools 11 and 12 sampled; draw 1 of 4 lands on 102.
        let script = [(2, 0), (5, 0), (4, 0), (4, 1), (5, 4)];
        let generated = generate(&input(&rows, 2, 9, &[], Some(common)), &mut draws(&script));

        assert_eq!(generated.tasks, [102, 103]);
        assert_eq!(generated.random_city, 1);
    }

    #[test]
    fn a_pool_with_no_weighted_task_falls_back_to_the_first_unpicked_backup() {
        let rows = rows();
        let open = [city(1, 1, vec![101, 902, 901])];
        let cities: Vec<&CityTaskOpenRow> = open.iter().collect();
        let pool = pool(vec![weighted(101, 2)]);
        let satisfied = every_id(&pool);
        let common = CommonPool {
            cities: &cities,
            pool: &pool,
            satisfied: &satisfied,
            related_tag_prob: 0,
        };

        // Five pools for two slots: 11 and 19 sampled; 11 gives 101, 19 has no weight.
        let script = [(1, 0), (5, 0), (4, 3), (3, 2), (2, 1), (1, 0), (2, 1)];
        let generated = generate(&input(&rows, 2, 9, &[], Some(common)), &mut draws(&script));

        assert_eq!(generated.tasks, [101, 902]);
    }

    fn city_one() -> [CityTaskOpenRow; 1] {
        [city(1, 1, vec![901])]
    }

    fn even_pool() -> Table<DailyTaskPoolRow> {
        pool([101, 102, 103, 104, 105].map(|id| weighted(id, 1)).into())
    }

    #[test]
    fn a_refresh_past_the_custom_lists_draws_the_common_pool() {
        let rows = rows();
        let open = city_one();
        let cities: Vec<&CityTaskOpenRow> = open.iter().collect();
        let pool = even_pool();
        let satisfied = every_id(&pool);
        let common = CommonPool {
            cities: &cities,
            pool: &pool,
            satisfied: &satisfied,
            related_tag_prob: 0,
        };
        let custom = vec![vec![101]];

        // Pools 11 and 12 sampled; 102 of 11's two, then 12's only task.
        let script = [(1, 0), (5, 0), (4, 0), (2, 1), (1, 0)];
        let generated = generate(
            &input(&rows, 2, 1, &custom, Some(common)),
            &mut draws(&script),
        );

        assert_eq!(generated.tasks, [102, 103]);
        assert_eq!(generated.random_city, 1);
    }

    #[test]
    fn the_common_pool_fills_only_the_slots_the_custom_pool_left() {
        let rows = rows();
        let open = city_one();
        let cities: Vec<&CityTaskOpenRow> = open.iter().collect();
        let pool = even_pool();
        let satisfied = every_id(&pool);
        let common = CommonPool {
            cities: &cities,
            pool: &pool,
            satisfied: &satisfied,
            related_tag_prob: 0,
        };
        let custom = vec![vec![105]];

        // One slot left, so one pool: 12.
        let script = [(1, 0), (5, 1), (1, 0)];
        let generated = generate(
            &input(&rows, 2, 0, &custom, Some(common)),
            &mut draws(&script),
        );

        assert_eq!(generated.tasks, [105, 103]);
    }

    #[test]
    fn an_unsatisfied_task_is_never_drawn() {
        let rows = rows();
        let open = city_one();
        let cities: Vec<&CityTaskOpenRow> = open.iter().collect();
        let pool = even_pool();
        let satisfied = BTreeSet::from([101, 103]);
        let common = CommonPool {
            cities: &cities,
            pool: &pool,
            satisfied: &satisfied,
            related_tag_prob: 0,
        };

        let script = [(1, 0), (5, 0), (4, 0), (1, 0), (1, 0)];
        let generated = generate(&input(&rows, 2, 9, &[], Some(common)), &mut draws(&script));

        assert_eq!(generated.tasks, [101, 103]);
    }

    #[test]
    fn a_tag_a_picked_task_holds_at_the_same_packed_index_excludes_a_candidate() {
        let rows = rows();
        let open = city_one();
        let cities: Vec<&CityTaskOpenRow> = open.iter().collect();
        let tags = [
            tagged(105, 1, &[0, 7]),
            tagged(101, 1, &[7]),
            tagged(102, 4, &[0, 7]),
        ];
        let pool = pool(tags.into());
        let satisfied = every_id(&pool);
        let common = CommonPool {
            cities: &cities,
            pool: &pool,
            satisfied: &satisfied,
            related_tag_prob: 0,
        };
        let custom = vec![vec![105]];

        // 105's 7 is packed to index 0, so 101 is out and 102 (7 at index 1) stays in.
        let script = [(1, 0), (5, 0), (4, 3)];
        let generated = generate(
            &input(&rows, 2, 0, &custom, Some(common)),
            &mut draws(&script),
        );

        assert_eq!(generated.tasks, [105, 102]);
    }

    fn related_pool() -> Table<DailyTaskPoolRow> {
        pool(vec![
            related(101, 1, 5),
            related(901, 1, 5),
            related(902, 9, 0),
        ])
    }

    /// City 1, pools 11 and 19; 11 gives 101, whose related tag 5 is also 901's.
    const RELATED_DRAWS: [(u32, u32); 7] = [(1, 0), (5, 0), (4, 3), (3, 2), (2, 1), (1, 0), (1, 0)];

    #[test]
    fn a_passed_related_tag_draw_narrows_a_later_pool_to_the_shared_tag() {
        let rows = rows();
        let open = city_one();
        let cities: Vec<&CityTaskOpenRow> = open.iter().collect();
        let pool = related_pool();
        let satisfied = every_id(&pool);
        let common = CommonPool {
            cities: &cities,
            pool: &pool,
            satisfied: &satisfied,
            related_tag_prob: 1500,
        };

        let script = [&RELATED_DRAWS[..], &[(10_000, 1499), (1, 0)]].concat();
        let generated = generate(&input(&rows, 2, 9, &[], Some(common)), &mut draws(&script));

        assert_eq!(generated.tasks, [101, 901]);
    }

    #[test]
    fn a_failed_related_tag_draw_keeps_the_whole_pool() {
        let rows = rows();
        let open = city_one();
        let cities: Vec<&CityTaskOpenRow> = open.iter().collect();
        let pool = related_pool();
        let satisfied = every_id(&pool);
        let common = CommonPool {
            cities: &cities,
            pool: &pool,
            satisfied: &satisfied,
            related_tag_prob: 1500,
        };

        let script = [&RELATED_DRAWS[..], &[(10_000, 1500), (10, 9)]].concat();
        let generated = generate(&input(&rows, 2, 9, &[], Some(common)), &mut draws(&script));

        assert_eq!(generated.tasks, [101, 902]);
    }

    fn cond(cond_type: DailyTaskConditionType, param1: u32) -> DailyTaskSatisfiedCond {
        DailyTaskSatisfiedCond {
            cond_type,
            param1,
            ..DailyTaskSatisfiedCond::default()
        }
    }

    fn with_conds(comb: LogicType, conds: &[DailyTaskSatisfiedCond]) -> DailyTaskPoolRow {
        DailyTaskPoolRow {
            satisfied_cond_comb: comb,
            satisfied_cond: conds.to_vec(),
            ..weighted(1, 1)
        }
    }

    /// A quest cond holds when its quest is 1; a typeless one always holds.
    fn holds(cond: &DailyTaskSatisfiedCond) -> bool {
        cond.cond_type == DailyTaskConditionType::None || cond.param1 == 1
    }

    #[test]
    fn the_none_comb_reads_only_the_first_cond_and_holds_with_none() {
        let quest = |param| cond(DailyTaskConditionType::Quest, param);

        assert!(conds_hold(&with_conds(LogicType::None, &[]), &holds));
        assert!(conds_hold(
            &with_conds(LogicType::None, &[quest(1), quest(0)]),
            &holds
        ));
        assert!(!conds_hold(
            &with_conds(LogicType::None, &[quest(0), quest(1)]),
            &holds
        ));
    }

    #[test]
    fn the_and_comb_needs_every_cond() {
        let quest = |param| cond(DailyTaskConditionType::Quest, param);

        assert!(conds_hold(&with_conds(LogicType::And, &[]), &holds));
        assert!(conds_hold(
            &with_conds(LogicType::And, &[quest(1), quest(1)]),
            &holds
        ));
        assert!(!conds_hold(
            &with_conds(LogicType::And, &[quest(1), quest(0)]),
            &holds
        ));
    }

    #[test]
    fn the_or_comb_needs_one_typed_cond() {
        let quest = |param| cond(DailyTaskConditionType::Quest, param);
        let typeless = cond(DailyTaskConditionType::None, 0);

        assert!(conds_hold(
            &with_conds(LogicType::Or, &[quest(0), quest(1)]),
            &holds
        ));
        assert!(!conds_hold(&with_conds(LogicType::Or, &[]), &holds));
        assert!(!conds_hold(
            &with_conds(LogicType::Or, &[typeless, quest(0)]),
            &holds
        ));
    }

    #[test]
    fn any_other_comb_never_holds() {
        let quest = cond(DailyTaskConditionType::Quest, 1);

        assert!(!conds_hold(&with_conds(LogicType::Not, &[quest]), &holds));
    }

    #[test]
    fn open_cities_need_their_quest_finished_and_match_the_filter() {
        let cities = [
            city(1, 11, Vec::new()),
            city(2, 22, Vec::new()),
            city(3, 33, Vec::new()),
        ];
        let finished = |quest: QuestId| quest != QuestId(33);

        let open: Vec<u32> = open_cities(&cities, 0, &finished)
            .iter()
            .map(|city| city.city_id)
            .collect();
        let filtered: Vec<u32> = open_cities(&cities, 2, &finished)
            .iter()
            .map(|city| city.city_id)
            .collect();

        assert_eq!(open, [1, 2]);
        assert_eq!(filtered, [2]);
        assert!(open_cities(&cities, 3, &finished).is_empty());
    }
}
