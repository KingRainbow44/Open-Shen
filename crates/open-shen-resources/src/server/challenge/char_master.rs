use open_shen_types::{ConfigId, GroupId};
use serde::Deserialize;

use crate::table::Row;

/// One phase of an Envisaged Echoes stage: its monster waves in order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CharMasterPhaseRow {
    pub level_id: u32,
    /// From 1.
    pub phase: u32,
    pub waves: Vec<CharMasterWave>,
}

/// Monsters of one group's script, spawned together as the script has them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CharMasterWave {
    pub group_id: GroupId,
    pub config_ids: Vec<ConfigId>,
}

impl Row for CharMasterPhaseRow {
    type Key = (u32, u32);

    fn key(&self) -> (u32, u32) {
        (self.level_id, self.phase)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phase_row_reads_its_waves() {
        let json = r#"{"levelId": 21, "phase": 1, "waves": [
            {"groupId": 249021003, "configIds": [3093, 3094]},
            {"groupId": 249021002, "configIds": [2001]}]}"#;

        let row: CharMasterPhaseRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), (21, 1));
        assert_eq!(row.waves[0].config_ids, [ConfigId(3093), ConfigId(3094)]);
        assert_eq!(row.waves[1].group_id, GroupId(249_021_002));
    }
}
