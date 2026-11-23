//! The Lantern Rite salvage tables behind 062's salvage stages.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const STAGE_EXCEL: &str = "ExcelBinOutput/SalvageStageDataExcelConfigData.json";
const CHALLENGE_EXCEL: &str = "ExcelBinOutput/SalvageChallengeDataExcelConfigData.json";

/// Official `SalvagePlayType`; a name nobody knows reads as `None`.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum SalvagePlayType {
    #[serde(rename = "SALVAGE_PLAY_TYPE_LAND")]
    Land,
    #[serde(rename = "SALVAGE_PLAY_TYPE_SEA")]
    Sea,
    #[serde(rename = "SALVAGE_PLAY_TYPE_CARRIAGE")]
    Carriage,
    #[serde(rename = "SALVAGE_PLAY_TYPE_ESCORT")]
    Escort,
    #[serde(rename = "SALVAGE_PLAY_TYPE_BOSS")]
    Boss,
    #[default]
    #[serde(other)]
    None,
}

impl SalvagePlayType {
    /// The client's `SalvageChallengeInfo.challenge_type`.
    pub const fn code(self) -> u32 {
        match self {
            Self::Land => 1,
            Self::Sea => 2,
            Self::Carriage => 3,
            Self::Escort => 4,
            Self::Boss => 5,
            Self::None => 0,
        }
    }
}

/// `SalvageStageDataExcelConfigData`, one salvage stage of the Lantern Rite.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SalvageStageRow {
    pub stage_id: u32,
    pub start_day: u32,
    pub unlock_cond_id: u32,
    pub land_group_link_list: Vec<u32>,
    pub sea_group_link_list: Vec<u32>,
    /// Scrambled in 7.2; AstaPS-Resource's copy names it, with the same values.
    #[serde(alias = "BNEMHKEDABE")]
    pub salvage_challenge_id_list: Vec<u32>,
}

impl Row for SalvageStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.stage_id
    }
}

/// `SalvageChallengeDataExcelConfigData`, a stage's carriage, escort or boss challenge.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SalvageChallengeRow {
    pub id: u32,
    pub play_type: SalvagePlayType,
    pub group_link_id: u32,
}

impl Row for SalvageChallengeRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct SalvageTables {
    pub stages: Table<SalvageStageRow>,
    pub challenges: Table<SalvageChallengeRow>,
}

impl SalvageTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            stages: super::activity::table(pack, STAGE_EXCEL, errors),
            challenges: super::activity::table(pack, CHALLENGE_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 2] {
        [self.stages.len(), self.challenges.len()]
    }

    /// Official `findSalvageStagePlayTypeByBundleId`: the stage whose land or sea list holds it.
    pub fn bundle_stage(&self, bundle_id: u32) -> Option<&SalvageStageRow> {
        self.stages.iter().find(|stage| {
            let land = stage.land_group_link_list.contains(&bundle_id);
            land || stage.sea_group_link_list.contains(&bundle_id)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_7_2_salvage_rows_read_their_scrambled_challenge_list() {
        let stage = r#"{"BNEMHKEDABE": [3, 4], "landGroupLinkList": [20104104, 20104105],
            "seaGroupLinkList": [20104206], "stageId": 2, "startDay": 3,
            "unlockCondId": 2010403}"#;
        let challenge = r#"{"boatPointConfigId": [133108201, 201025], "galleryId": 14005,
            "groupLinkId": 20104401, "id": 3, "playType": "SALVAGE_PLAY_TYPE_ESCORT",
            "vehicleGadgetId": 45001001, "watcherIds": [12010407]}"#;
        let unknown = r#"{"id": 9, "playType": "SALVAGE_PLAY_TYPE_RACE"}"#;

        let stage: SalvageStageRow = serde_json::from_str(stage).unwrap();
        let challenge: SalvageChallengeRow = serde_json::from_str(challenge).unwrap();
        let unknown: SalvageChallengeRow = serde_json::from_str(unknown).unwrap();

        assert_eq!(
            (stage.stage_id, stage.start_day, stage.unlock_cond_id),
            (2, 3, 2010403)
        );
        assert_eq!(stage.land_group_link_list, [20104104, 20104105]);
        assert_eq!(stage.sea_group_link_list, [20104206]);
        assert_eq!(stage.salvage_challenge_id_list, [3, 4]);
        assert_eq!(
            (challenge.id, challenge.play_type, challenge.group_link_id),
            (3, SalvagePlayType::Escort, 20104401)
        );
        assert_eq!(challenge.play_type.code(), 4);
        assert_eq!(unknown.play_type, SalvagePlayType::None);
    }

    #[test]
    fn a_bundle_maps_to_the_stage_whose_land_or_sea_list_holds_it() {
        let stage = |stage_id, land: &[u32], sea: &[u32]| SalvageStageRow {
            stage_id,
            land_group_link_list: land.to_vec(),
            sea_group_link_list: sea.to_vec(),
            ..SalvageStageRow::default()
        };
        let stages = vec![stage(1, &[11, 12], &[21]), stage(2, &[13], &[])];
        let tables = SalvageTables {
            stages: Table::from_rows(STAGE_EXCEL, stages).unwrap(),
            ..SalvageTables::default()
        };

        let found = |bundle| tables.bundle_stage(bundle).map(|stage| stage.stage_id);

        assert_eq!(found(12), Some(1));
        assert_eq!(found(21), Some(1));
        assert_eq!(found(13), Some(2));
        assert_eq!(found(31), None);
    }
}
