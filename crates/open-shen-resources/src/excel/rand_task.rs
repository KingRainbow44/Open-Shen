use open_shen_types::DropId;
use serde::Deserialize;

use crate::table::{Row, Table};

/// `RandTaskExcelConfigData`: the reward row official `finishRandTask` reads.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RandTaskRow {
    pub id: u32,
    pub reward: u32,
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
}

impl RandTaskTables {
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
