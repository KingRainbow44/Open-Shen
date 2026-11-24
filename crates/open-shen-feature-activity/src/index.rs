//! Reverse lookups over the activity rows, built once per world.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::{BlossomRefreshCondType, ExplorationTables, ResourcePack};
use open_shen_types::DungeonId;

use crate::ids::{ActivityCondId, ActivityId};

#[derive(Resource, Debug, Default)]
pub struct ActivityIndex {
    watchers: BTreeMap<u32, ActivityId>,
    dungeons: BTreeMap<DungeonId, Vec<ActivityId>>,
    conds: BTreeMap<ActivityCondId, Vec<ActivityId>>,
    /// Each activity's conds: its `condGroupId` entries, then those other tables pair with it.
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
            for &dungeon in &row.dungeons {
                index.dungeons.entry(dungeon).or_default().push(activity);
            }
            for &cond in &row.cond_group {
                index.add_cond(activity, ActivityCondId(cond));
            }
        }
        for (activity, cond) in blossom_activity_conds(data.exploration()) {
            index.add_cond(activity, cond);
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

/// Blossom refreshes' `(activity, cond)` pairs; 7.2's cond group table is server-only.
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
