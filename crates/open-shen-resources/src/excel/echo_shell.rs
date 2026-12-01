//! The echo shell tables behind its shells, rewards and summer time dungeons.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const SHELL_EXCEL: &str = "ExcelBinOutput/EchoShellExcelConfigData.json";
const REWARD_EXCEL: &str = "ExcelBinOutput/EchoShellRewardExcelConfigData.json";
const DUNGEON_EXCEL: &str = "ExcelBinOutput/EchoShellSummerTimeDungeonExcelConfigData.json";

/// `EchoShellExcelConfigData`, one shell the player picks up.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EchoShellRow {
    pub id: u32,
    /// 0 for none.
    #[serde(rename = "relatedDungeonID")]
    pub related_dungeon_id: u32,
    pub echo_shell_type: EchoShellType,
    pub reminder_list: Vec<u32>,
}

/// Official `EchoShellType`; a row without one is a plain echo the pick takes away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum EchoShellType {
    #[serde(rename = "ECHO_SHELL_TYPE_SPECIAL_ECHO")]
    SpecialEcho = 1,
    #[serde(rename = "ECHO_SHELL_TYPE_NORMAL_IMAGE")]
    NormalImage = 2,
    #[serde(rename = "ECHO_SHELL_TYPE_SPECIAL_IMAGE")]
    SpecialImage = 3,
    #[serde(rename = "ECHO_SHELL_TYPE_NORMAL_INTERACT")]
    NormalInteract = 4,
    #[default]
    #[serde(rename = "ECHO_SHELL_TYPE_NORMAL_ECHO", other)]
    NormalEcho = 0,
}

impl EchoShellType {
    pub const fn code(self) -> u32 {
        self as u32
    }
}

impl Row for EchoShellRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `EchoShellRewardExcelConfigData`: the reward once `shell_count` shells are taken.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EchoShellRewardRow {
    pub id: u32,
    pub reward_id: u32,
    pub shell_count: u32,
}

impl Row for EchoShellRewardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `EchoShellSummerTimeDungeonExcelConfigData`; the counts are scrambled in 7.2.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EchoShellDungeonRow {
    pub dungeon_id: u32,
    #[serde(rename = "GDLGGMDMIOO")]
    pub total_chest_count: u32,
    #[serde(rename = "NNDJLCLCJPD")]
    pub total_shell_count: u32,
}

impl Row for EchoShellDungeonRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.dungeon_id
    }
}

#[derive(Debug, Default)]
pub struct EchoShellTables {
    pub shells: Table<EchoShellRow>,
    pub rewards: Table<EchoShellRewardRow>,
    pub dungeons: Table<EchoShellDungeonRow>,
}

impl EchoShellTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            shells: super::activity::table(pack, SHELL_EXCEL, errors),
            rewards: super::activity::table(pack, REWARD_EXCEL, errors),
            dungeons: super::activity::table(pack, DUNGEON_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 3] {
        [self.shells.len(), self.rewards.len(), self.dungeons.len()]
    }

    /// Official `related_dungeon_set`: a dungeon some shell names.
    pub fn is_related_dungeon(&self, dungeon_id: u32) -> bool {
        dungeon_id != 0
            && self
                .shells
                .iter()
                .any(|shell| shell.related_dungeon_id == dungeon_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_read_their_7_2_shapes() {
        let shell = r#"{"id": 30, "relatedDungeonID": 1137, "storyId": 4,
            "voiceList": [680023001], "orderID": 30}"#;
        let image = r#"{"echoShellType": "ECHO_SHELL_TYPE_SPECIAL_IMAGE", "id": 40,
            "reminderList": [1111271, 1111272], "storyId": 3}"#;
        let reward = r#"{"id": 12, "rewardId": 3049003, "shellCount": 12}"#;
        let dungeon = r#"{"GDLGGMDMIOO": 9, "NNDJLCLCJPD": 1, "dungeonId": 1144}"#;

        let shell: EchoShellRow = serde_json::from_str(shell).unwrap();
        let image: EchoShellRow = serde_json::from_str(image).unwrap();
        let reward: EchoShellRewardRow = serde_json::from_str(reward).unwrap();
        let dungeon: EchoShellDungeonRow = serde_json::from_str(dungeon).unwrap();

        assert_eq!((shell.id, shell.related_dungeon_id), (30, 1137));
        assert_eq!(shell.echo_shell_type, EchoShellType::NormalEcho);
        assert_eq!(
            (image.echo_shell_type.code(), image.reminder_list),
            (3, vec![1111271, 1111272])
        );
        assert_eq!(
            (reward.id, reward.reward_id, reward.shell_count),
            (12, 3049003, 12)
        );
        assert_eq!(
            (
                dungeon.dungeon_id,
                dungeon.total_chest_count,
                dungeon.total_shell_count
            ),
            (1144, 9, 1)
        );
    }

    #[test]
    fn a_related_dungeon_is_one_a_shell_names() {
        let shell = |id, related_dungeon_id| EchoShellRow {
            id,
            related_dungeon_id,
            ..EchoShellRow::default()
        };
        let tables = EchoShellTables {
            shells: Table::from_rows(SHELL_EXCEL, vec![shell(1, 0), shell(2, 1137)]).unwrap(),
            ..EchoShellTables::default()
        };

        assert!(tables.is_related_dungeon(1137));
        assert!(!tables.is_related_dungeon(1138));
        assert!(!tables.is_related_dungeon(0));
    }
}
