//! Reverse lookups over the activity rows, built once per world.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    ActivityTables, BlossomRefreshCondType, ExplorationTables, NewActivityRow, NewActivityType,
    ResourcePack, TypeName,
};
use open_shen_types::DungeonId;

use crate::gcg_pve;
use crate::ids::{ActivityCondId, ActivityId};

#[derive(Resource, Debug, Default)]
pub struct ActivityIndex {
    watchers: BTreeMap<u32, ActivityId>,
    dungeons: BTreeMap<DungeonId, Vec<ActivityId>>,
    conds: BTreeMap<ActivityCondId, Vec<ActivityId>>,
    /// Official `activity_cond_set_map`, plus blossom pairs for an activity the group table lacks.
    activity_conds: BTreeMap<ActivityId, Vec<ActivityCondId>>,
    /// Ascending score reward ids.
    score_rewards: BTreeMap<ActivityId, Vec<u32>>,
}

impl ActivityIndex {
    pub fn build(data: &ResourcePack) -> Self {
        let tables = data.activity();
        let mut index = Self::default();
        for row in tables.activities.iter() {
            let activity = ActivityId(row.activity_id);
            for &watcher in &row.watchers {
                index.watchers.insert(watcher, activity);
            }
            for watcher in kind_watchers(data, row) {
                index.watchers.insert(watcher, activity);
            }
            for &dungeon in &row.dungeons {
                index.dungeons.entry(dungeon).or_default().push(activity);
            }
            for cond in resolve_conds(tables, row) {
                index.add_cond(activity, cond);
            }
        }
        for (activity, cond) in blossom_activity_conds(data.exploration()) {
            if !has_table_group(tables, activity) {
                index.add_cond(activity, cond);
            }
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

    fn add_cond(&mut self, activity: ActivityId, cond: ActivityCondId) {
        let listed = self.activity_conds.entry(activity).or_default();
        if listed.contains(&cond) {
            return;
        }
        listed.push(cond);
        self.conds.entry(cond).or_default().push(activity);
    }

    pub fn cond(&self, cond: ActivityCondId) -> &[ActivityId] {
        self.conds.get(&cond).map_or(&[], Vec::as_slice)
    }

    pub fn activity_conds(&self, activity: ActivityId) -> &[ActivityCondId] {
        self.activity_conds
            .get(&activity)
            .map_or(&[], Vec::as_slice)
    }

    pub fn score_rewards(&self, activity: ActivityId) -> &[u32] {
        self.score_rewards.get(&activity).map_or(&[], Vec::as_slice)
    }
}

/// Official `isContainsWatcher` overrides of the kinds whose 7.2 rows list no such watcher.
fn kind_watchers(data: &ResourcePack, row: &NewActivityRow) -> Vec<u32> {
    let tables = data.activity();
    match row.activity_type {
        TypeName::Known(NewActivityType::BounceConjuring) => {
            let chapters = tables.bounce_conjuring.chapters.iter();
            chapters
                .flat_map(|chapter| chapter.watcher_id_list.iter().copied())
                .collect()
        }
        TypeName::Known(NewActivityType::Aster) => tables.aster.activity_watchers(row.activity_id),
        TypeName::Known(NewActivityType::FleurFair) => {
            let sections = tables.fleur_fair_dungeons.iter();
            let own = sections.filter(|section| section.activity_id == row.activity_id);
            own.flat_map(|section| section.watcher_id_list.iter().copied())
                .collect()
        }
        TypeName::Known(
            pve @ (NewActivityType::GcgPve
            | NewActivityType::GcgPveInfinite
            | NewActivityType::GcgPvePuzzle),
        ) => {
            let rewards = gcg_pve::reward_watchers(data, pve);
            rewards.into_iter().map(|(_, watcher)| watcher).collect()
        }
        _ => Vec::new(),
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

/// True once the cond group table resolves any of the activity's `condGroupId` entries.
fn has_table_group(tables: &ActivityTables, activity: ActivityId) -> bool {
    let Some(row) = tables.activities.get(activity.0) else {
        return false;
    };

    row.cond_group
        .iter()
        .any(|&id| tables.cond_groups.contains(id))
}

/// Blossom refreshes' `(activity, cond)` pairs; a stand-in while the group table lacks the group.
fn blossom_activity_conds(tables: &ExplorationTables) -> Vec<(ActivityId, ActivityCondId)> {
    let mut pairs = Vec::new();
    for row in tables.blossom_refreshes.iter() {
        for cond in &row.refresh_cond_vec {
            if cond.kind != BlossomRefreshCondType::ActivityCond {
                continue;
            }
            for [activity, cond_id] in cond.param.as_chunks::<2>().0 {
                pairs.push((ActivityId(*activity), ActivityCondId(*cond_id)));
            }
        }
    }

    pairs
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        ActivityCondGroupRow, ActivityCondRow, AsterMissionRow, AsterStageRow, AsterTables,
        BlossomRefreshCond, BlossomRefreshRow, Table,
    };

    use super::*;

    const ACTIVITY: u32 = 5049;
    const GROUP: u32 = 504_901;
    const CONDS: [u32; 2] = [50_490_401, 50_490_402];
    /// Listed by `GROUP` but with no cond row.
    const ROWLESS_COND: u32 = 50_490_499;
    /// No group of that id; a cond row of its own.
    const BARE_COND: u32 = 2_003_001;
    /// Paired with `ACTIVITY` by a blossom refresh row only.
    const BLOSSOM_COND: u32 = 50_490_601;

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

    fn index(cond_group: Vec<u32>) -> ActivityIndex {
        let blossom = BlossomRefreshRow {
            id: 17,
            refresh_cond_vec: vec![BlossomRefreshCond {
                kind: BlossomRefreshCondType::ActivityCond,
                param: vec![ACTIVITY, BLOSSOM_COND],
            }],
            ..BlossomRefreshRow::default()
        };
        let exploration = ExplorationTables {
            blossom_refreshes: Table::from_rows("blossoms", vec![blossom]).unwrap(),
            ..ExplorationTables::default()
        };
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_activity(tables(cond_group));
        pack.set_exploration(exploration);

        ActivityIndex::build(&pack)
    }

    fn ids(conds: &[u32]) -> Vec<ActivityCondId> {
        conds.iter().copied().map(ActivityCondId).collect()
    }

    #[test]
    fn a_cond_group_resolves_to_its_conds_with_a_row_each_once() {
        let index = index(vec![GROUP]);

        assert_eq!(index.activity_conds(ActivityId(ACTIVITY)), ids(&CONDS));
    }

    #[test]
    fn an_id_the_group_table_lacks_reads_as_a_cond_id() {
        let index = index(vec![BARE_COND, GROUP]);

        let expected = ids(&[BARE_COND, CONDS[0], CONDS[1]]);
        assert_eq!(index.activity_conds(ActivityId(ACTIVITY)), expected);
    }

    #[test]
    fn a_group_member_finds_its_activity_and_the_group_id_does_not() {
        let index = index(vec![GROUP]);

        assert_eq!(index.cond(ActivityCondId(CONDS[1])), [ActivityId(ACTIVITY)]);
        assert!(index.cond(ActivityCondId(GROUP)).is_empty());
        assert!(index.cond(ActivityCondId(ROWLESS_COND)).is_empty());
    }

    #[test]
    fn a_blossom_pair_stands_in_only_while_the_table_lacks_the_activitys_group() {
        let lacking = index(vec![BARE_COND]);
        let resolved = index(vec![GROUP]);

        let stand_in = ids(&[BARE_COND, BLOSSOM_COND]);
        assert_eq!(lacking.activity_conds(ActivityId(ACTIVITY)), stand_in);
        assert_eq!(resolved.activity_conds(ActivityId(ACTIVITY)), ids(&CONDS));
        assert!(resolved.cond(ActivityCondId(BLOSSOM_COND)).is_empty());
    }

    #[test]
    fn an_aster_mission_watcher_finds_only_the_activity_holding_its_phase() {
        let aster = |activity_id| NewActivityRow {
            activity_id,
            activity_type: TypeName::Known(NewActivityType::Aster),
            ..NewActivityRow::default()
        };
        let stage = |id, activity_id, chapter_id| AsterStageRow {
            id,
            activity_id,
            chapter_id,
            openday: 1,
        };
        let mission = |mission_id, phase, watcher_id| AsterMissionRow {
            mission_id,
            phase,
            watcher_id,
        };
        let tables = ActivityTables {
            activities: Table::from_rows("activities", vec![aster(2001), aster(2002)]).unwrap(),
            aster: AsterTables {
                stages: Table::from_rows("stages", vec![stage(1, 2001, 1), stage(2, 2002, 2)])
                    .unwrap(),
                missions: Table::from_rows(
                    "missions",
                    vec![mission(1, 1, 1_200_101), mission(2, 2, 1_200_110)],
                )
                .unwrap(),
                ..AsterTables::default()
            },
            ..ActivityTables::default()
        };
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_activity(tables);
        pack.set_exploration(ExplorationTables::default());

        let index = ActivityIndex::build(&pack);

        assert_eq!(index.watcher(1_200_101), Some(ActivityId(2001)));
        assert_eq!(index.watcher(1_200_110), Some(ActivityId(2002)));
    }
}
