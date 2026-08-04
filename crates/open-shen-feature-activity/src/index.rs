//! Reverse lookups over the activity rows, built once per world.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::ActivityTables;
use open_shen_types::DungeonId;

use crate::ids::{ActivityCondId, ActivityId};

#[derive(Resource, Debug, Default)]
pub struct ActivityIndex {
    watchers: BTreeMap<u32, ActivityId>,
    dungeons: BTreeMap<DungeonId, Vec<ActivityId>>,
    conds: BTreeMap<ActivityCondId, Vec<ActivityId>>,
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
            for &cond in &row.cond_group {
                let listed = index.conds.entry(ActivityCondId(cond)).or_default();
                listed.push(activity);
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

    pub fn cond(&self, cond: ActivityCondId) -> &[ActivityId] {
        self.conds.get(&cond).map_or(&[], Vec::as_slice)
    }

    pub fn score_rewards(&self, activity: ActivityId) -> &[u32] {
        self.score_rewards.get(&activity).map_or(&[], Vec::as_slice)
    }
}
