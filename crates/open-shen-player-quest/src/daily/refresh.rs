//! Official `generateDailyTask`, pure: today's tasks from the pools, the draws passed in.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_resources::{CityTaskOpenRow, DailyTaskRow, Table};
use open_shen_types::QuestId;

pub(crate) struct GenerateInput<'a> {
    pub count: usize,
    pub rows: &'a Table<DailyTaskRow>,
    pub refresh_times: u32,
    /// `CONST_VALUE_DAILY_TASK_OPEN_CUSTOM_POOL`: the tasks of the refresh with that index.
    pub custom: &'a [Vec<u32>],
    /// `None` while the pack has no task weights to draw by.
    pub common: Option<CommonPool<'a>>,
}

pub(crate) struct CommonPool<'a> {
    /// From `open_cities`.
    pub cities: &'a [&'a CityTaskOpenRow],
    pub weights: &'a BTreeMap<u32, u32>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Generated {
    /// In the order picked.
    pub tasks: Vec<u32>,
    /// Official `random_city_id_`; 0 when the common pool did not run.
    pub random_city: u32,
}

/// Official `generateDailyTask`; `below(n)` must be uniform in `0..n`.
pub(crate) fn generate(input: &GenerateInput, below: &mut dyn FnMut(u32) -> u32) -> Generated {
    let mut generated = Generated::default();
    choose_custom(input, &mut generated.tasks);

    if let Some(common) = &input.common {
        generated.random_city = choose_common(input, common, &mut generated.tasks, below);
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

/// Official `chooseTaskFromCommonPool`: one task per sampled pool, the size not checked inside.
fn choose_common(
    input: &GenerateInput,
    common: &CommonPool,
    tasks: &mut Vec<u32>,
    below: &mut dyn FnMut(u32) -> u32,
) -> u32 {
    if tasks.len() >= input.count || common.cities.is_empty() {
        return 0;
    }
    let num = input.count - tasks.len();
    let city = common.cities[below(common.cities.len() as u32) as usize];
    let pools = random_select(&pools_of(input.rows, city.city_id), num, below);

    for pool in pools {
        let candidates: Vec<(u32, u32)> = input
            .rows
            .iter()
            .filter(|row| row.pool_id == pool && !tasks.contains(&row.id))
            .filter_map(|row| Some((row.id, *common.weights.get(&row.id)?)))
            .filter(|&(_, weight)| weight != 0)
            .collect();
        if candidates.is_empty() {
            choose_backup(input.rows, city, tasks);
            continue;
        }
        let Some(picked) = weight_select(&candidates, below) else {
            continue;
        };
        tasks.push(picked);
    }
    city.city_id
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
    use open_shen_resources::DailyTaskType;

    use super::*;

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
            common,
        }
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
        let weights = BTreeMap::from([(101, 1), (102, 3), (103, 5), (104, 5), (105, 5)]);
        let common = CommonPool {
            cities: &cities,
            weights: &weights,
        };

        // City 0 of 2; pools 11, 12, 13, 14, 19 sampled for 2 slots keep 11 and 12; in pool
        // 11 a draw of 1 out of 4 lands past 101's weight 1, on 102.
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
        let weights = BTreeMap::from([(101, 2)]);
        let common = CommonPool {
            cities: &cities,
            weights: &weights,
        };

        // Five pools for two slots: 11 and 19 sampled; 11 gives 101, 19 has no weight.
        let script = [(1, 0), (5, 0), (4, 3), (3, 2), (2, 1), (1, 0), (2, 1)];
        let generated = generate(&input(&rows, 2, 9, &[], Some(common)), &mut draws(&script));

        assert_eq!(generated.tasks, [101, 902]);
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
