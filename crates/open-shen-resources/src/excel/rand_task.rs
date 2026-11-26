use open_shen_types::DropId;
use serde::Deserialize;

use crate::table::{Row, Table};

/// `RandTaskExcelConfigData`: the reward row official `finishRandTask` reads.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RandTaskRow {
    pub id: u32,
    pub reward: u32,
    /// `RAND_TASK_CONTENT_CLEANUP` and the like, a zone's `taskType`.
    pub content_type: String,
}

/// `RandTaskLevelConfigData`: the revise level of a band of zone levels; a missing one is 0.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RandTaskLevelRow {
    pub min_zone_level: u32,
    pub max_zone_level: u32,
    pub revise_level: u32,
}

/// `RandTaskRewardConfigData`: one drop per band of five zone levels.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RandTaskRewardRow {
    #[serde(rename = "ID")]
    pub id: u32,
    #[serde(deserialize_with = "drop_ids")]
    pub drop_vec: Vec<DropId>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DropEntry {
    #[serde(default)]
    drop_id: DropId,
}

fn drop_ids<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<DropId>, D::Error> {
    let entries = Vec::<DropEntry>::deserialize(deserializer)?;
    Ok(entries.into_iter().map(|entry| entry.drop_id).collect())
}

impl Row for RandTaskRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for RandTaskRewardRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct RandTaskTables {
    pub tasks: Table<RandTaskRow>,
    pub rewards: Table<RandTaskRewardRow>,
    /// Ascending by `min_zone_level`, as official `rewriteConfig` sorts them.
    pub levels: Vec<RandTaskLevelRow>,
}

impl RandTaskTables {
    /// Official `findGroupReviseLevel`: 0 below the first band, the last band's past the end.
    pub fn revise_level(&self, zone_level: u32) -> u32 {
        let Some(first) = self.levels.first() else {
            return 0;
        };
        if zone_level < first.min_zone_level {
            return 0;
        }

        let band = self
            .levels
            .iter()
            .find(|band| (band.min_zone_level..=band.max_zone_level).contains(&zone_level));
        band.or(self.levels.last())
            .map_or(0, |band| band.revise_level)
    }

    /// Official `genRandTaskIdByContentType`; `pick` takes the count and answers an index.
    pub fn task_of_content(
        &self,
        content_type: &str,
        pick: impl FnOnce(u32) -> u32,
    ) -> Option<u32> {
        let mut ids: Vec<u32> = self
            .tasks
            .iter()
            .filter(|task| task.content_type == content_type)
            .map(|task| task.id)
            .collect();
        ids.sort_unstable();
        let count = u32::try_from(ids.len()).ok().filter(|&count| count > 0)?;

        let index = pick(count) as usize;
        ids.get(index).or(ids.first()).copied()
    }

    /// Official `findDropId`: zone 0 is band 0, 1 to 5 band 1, the last drop past the end.
    pub fn drop_id(&self, reward: u32, zone_level: u32) -> Option<DropId> {
        let drops = &self.rewards.get(reward)?.drop_vec;
        let band = zone_level.div_ceil(5) as usize;
        drops.get(band).or(drops.last()).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(min_zone_level: u32, max_zone_level: u32, revise_level: u32) -> RandTaskLevelRow {
        RandTaskLevelRow {
            min_zone_level,
            max_zone_level,
            revise_level,
        }
    }

    #[test]
    fn the_revise_level_is_the_band_holding_the_zone_level_and_the_last_past_the_end() {
        let tables = RandTaskTables {
            levels: vec![band(2, 3, 0), band(4, 9, 8), band(10, 10, 9)],
            ..RandTaskTables::default()
        };

        let levels = [1, 2, 5, 10, 40].map(|zone_level| tables.revise_level(zone_level));
        assert_eq!(levels, [0, 0, 8, 9, 9]);
        assert_eq!(RandTaskTables::default().revise_level(5), 0);
    }

    #[test]
    fn a_task_is_picked_among_the_ids_of_its_content_type_in_id_order() {
        let row = |id, content_type: &str| RandTaskRow {
            id,
            content_type: content_type.into(),
            ..RandTaskRow::default()
        };
        let rows = vec![row(3, "TALL"), row(1, "TALL"), row(2, "CLEANUP")];
        let tables = RandTaskTables {
            tasks: Table::from_rows("tasks", rows).unwrap(),
            ..RandTaskTables::default()
        };

        let mut counted = 0;
        let last = tables.task_of_content("TALL", |count| {
            counted = count;
            count - 1
        });
        assert_eq!((last, counted), (Some(3), 2));
        assert_eq!(tables.task_of_content("TALL", |_| 0), Some(1));
        assert_eq!(tables.task_of_content("NONE", |_| 0), None);
    }

    #[test]
    fn the_drop_is_picked_by_five_zone_levels_and_the_last_past_the_end() {
        let json = r#"{"ID": 1, "dropVec": [{"dropId": 10}, {"dropId": 20}, {"dropId": 30}]}"#;
        let reward: RandTaskRewardRow = serde_json::from_str(json).unwrap();
        let tables = RandTaskTables {
            rewards: Table::from_rows("rewards", vec![reward]).unwrap(),
            ..RandTaskTables::default()
        };

        assert_eq!(tables.drop_id(1, 0), Some(DropId(10)));
        assert_eq!(tables.drop_id(1, 5), Some(DropId(20)));
        assert_eq!(tables.drop_id(1, 6), Some(DropId(30)));
        assert_eq!(tables.drop_id(1, 40), Some(DropId(30)));
        assert_eq!(tables.drop_id(2, 1), None);
    }
}
