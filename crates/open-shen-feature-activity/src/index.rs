//! Reverse lookups over the activity rows, built once per world.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ActivityTables, NewActivityRow};
use open_shen_types::DungeonId;

use crate::ids::{ActivityCondId, ActivityId};

#[derive(Resource, Debug, Default)]
pub struct ActivityIndex {
    watchers: BTreeMap<u32, ActivityId>,
    dungeons: BTreeMap<DungeonId, Vec<ActivityId>>,
    conds: BTreeMap<ActivityCondId, Vec<ActivityId>>,
    /// Official `activity_cond_set_map`: the conds an activity evaluates.
    activity_conds: BTreeMap<ActivityId, Vec<ActivityCondId>>,
    /// Ascending score reward ids.
    score_rewards: BTreeMap<ActivityId, Vec<u32>>,
}

impl ActivityIndex {
    pub fn build(tables: &ActivityTables) -> Self {
        let mut index = Self::default();
        for row in tables.activities.iter() {
            let activity = ActivityId(row.activity_id);
            for &watcher in &row.watchers {
                index.watchers.insert(watcher, activity);
            }
            for &dungeon in &row.dungeons {
                index.dungeons.entry(dungeon).or_default().push(activity);
            }
            let conds = resolve_conds(tables, row);
            for &cond in &conds {
                index.conds.entry(cond).or_default().push(activity);
            }
            index.activity_conds.insert(activity, conds);
        }
        for row in tables.score_rewards.iter() {
            let rows = index.score_rewards.entry(ActivityId(row.activity_id));
            rows.or_default().push(row.id);
        }
        index
    }

    pub fn watcher(&self, watcher: u32) -> Option<ActivityId> {
        self.watchers.get(&watcher).copied()
    }

    pub fn dungeon(&self, dungeon: DungeonId) -> &[ActivityId] {
        self.dungeons.get(&dungeon).map_or(&[], Vec::as_slice)
    }

    pub fn cond(&self, cond: ActivityCondId) -> &[ActivityId] {
        self.conds.get(&cond).map_or(&[], Vec::as_slice)
    }

    pub fn conds_of(&self, activity: ActivityId) -> &[ActivityCondId] {
        self.activity_conds
            .get(&activity)
            .map_or(&[], Vec::as_slice)
    }

    pub fn score_rewards(&self, activity: ActivityId) -> &[u32] {
        self.score_rewards.get(&activity).map_or(&[], Vec::as_slice)
    }
}

/// Official `rewriteNewActivityExcelConfig`; a group the table lacks reads as a cond id.
fn resolve_conds(tables: &ActivityTables, row: &NewActivityRow) -> Vec<ActivityCondId> {
    let mut conds = Vec::new();
    for &id in &row.cond_group {
        let members = match tables.cond_groups.get(id) {
            Some(group) => {
                let has_row = |cond: &&u32| tables.conds.contains(**cond);
                group.cond_ids.iter().filter(has_row).copied().collect()
            }
            None => vec![id],
        };

        for cond in members.into_iter().map(ActivityCondId) {
            if !conds.contains(&cond) {
                conds.push(cond);
            }
        }
    }

    conds
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{ActivityCondGroupRow, ActivityCondRow, Table};

    use super::*;

    const ACTIVITY: u32 = 5049;
    const GROUP: u32 = 504_901;
    const CONDS: [u32; 2] = [50_490_401, 50_490_402];
    /// Listed by `GROUP` but with no cond row.
    const ROWLESS_COND: u32 = 50_490_499;
    /// No group of that id; a cond row of its own.
    const BARE_COND: u32 = 2_003_001;

    fn tables(cond_group: Vec<u32>) -> ActivityTables {
        let activity = NewActivityRow {
            activity_id: ACTIVITY,
            cond_group,
            ..NewActivityRow::default()
        };
        let cond = |cond_id| ActivityCondRow {
            cond_id,
            ..ActivityCondRow::default()
        };
        let group = ActivityCondGroupRow {
            cond_group_id: GROUP,
            cond_ids: vec![CONDS[0], ROWLESS_COND, CONDS[1], CONDS[0]],
        };
        let conds = vec![cond(CONDS[0]), cond(CONDS[1]), cond(BARE_COND)];

        ActivityTables {
            activities: Table::from_rows("activities", vec![activity]).unwrap(),
            conds: Table::from_rows("conds", conds).unwrap(),
            cond_groups: Table::from_rows("cond groups", vec![group]).unwrap(),
            ..ActivityTables::default()
        }
    }

    fn ids(conds: &[u32]) -> Vec<ActivityCondId> {
        conds.iter().copied().map(ActivityCondId).collect()
    }

    #[test]
    fn a_cond_group_resolves_to_its_conds_with_a_row_each_once() {
        let index = ActivityIndex::build(&tables(vec![GROUP]));

        assert_eq!(index.conds_of(ActivityId(ACTIVITY)), ids(&CONDS));
    }

    #[test]
    fn an_id_the_group_table_lacks_reads_as_a_cond_id() {
        let index = ActivityIndex::build(&tables(vec![BARE_COND, GROUP]));

        let expected = ids(&[BARE_COND, CONDS[0], CONDS[1]]);
        assert_eq!(index.conds_of(ActivityId(ACTIVITY)), expected);
    }

    #[test]
    fn a_group_member_finds_its_activity_and_the_group_id_does_not() {
        let index = ActivityIndex::build(&tables(vec![GROUP]));

        assert_eq!(index.cond(ActivityCondId(CONDS[1])), [ActivityId(ACTIVITY)]);
        assert!(index.cond(ActivityCondId(GROUP)).is_empty());
        assert!(index.cond(ActivityCondId(ROWLESS_COND)).is_empty());
    }
}
