//! The gear activity tables: its levels, their gears and the jigsaw picture.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const LEVEL_EXCEL: &str = "ExcelBinOutput/ActivityGearLevelExcelConfigData.json";
const JIGSAW_EXCEL: &str = "ExcelBinOutput/ActivityGearJigsawExcelConfigData.json";
const GEAR_EXCEL: &str = "ExcelBinOutput/ActivityGearGadgetGearExcelConfigData.json";

/// `ActivityGearLevelExcelConfigData`; scrambled names placed by value against 3.4's table.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GearLevelRow {
    pub id: u32,
    /// The gears the level hands out, a gear id once per piece.
    #[serde(rename = "OBCPKHGLCPF")]
    pub gear_ids: Vec<u32>,
    /// From 1, the schedule day the level may open on.
    #[serde(rename = "EFNAEIDIBLM")]
    pub open_day_index: u32,
}

impl Row for GearLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityGearJigsawExcelConfigData`; scrambled names placed by value against 3.4's table.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GearJigsawRow {
    pub id: u32,
    #[serde(rename = "AMOFJLKKIAC")]
    pub main_quest_id: u32,
    /// The `ACTIVITY_TRIGGER_UPDATE` key the picture's first finish counts.
    #[serde(rename = "IKOPGAFOPDK")]
    pub quest_state_trigger_id: u32,
}

impl Row for GearJigsawRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityGearGadgetGearExcelConfigData`, read for its ids only.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GearGadgetRow {
    pub id: u32,
}

impl Row for GearGadgetRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct GearTables {
    pub levels: Table<GearLevelRow>,
    pub jigsaws: Table<GearJigsawRow>,
    pub gears: Table<GearGadgetRow>,
}

impl GearTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            levels: super::activity::table(pack, LEVEL_EXCEL, errors),
            jigsaws: super::activity::table(pack, JIGSAW_EXCEL, errors),
            gears: super::activity::table(pack, GEAR_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 3] {
        [self.levels.len(), self.jigsaws.len(), self.gears.len()]
    }

    /// Official `findGearCntByLevelIdAndGearId`: 0 for an unknown level.
    pub fn gear_count(&self, level_id: u32, gear_id: u32) -> u32 {
        let Some(level) = self.levels.get(level_id) else {
            return 0;
        };
        let pieces = level.gear_ids.iter().filter(|&&piece| piece == gear_id);
        u32::try_from(pieces.count()).unwrap_or(u32::MAX)
    }

    /// Official `getJigsawQuestStateTriggerId`: the jigsaw row's, 0 without one.
    pub fn quest_state_trigger_id(&self) -> u32 {
        let last = self.jigsaws.iter().last();
        last.map_or(0, |row| row.quest_state_trigger_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn the_gear_rows_read_their_scrambled_keys() {
        let tables = GearTables {
            levels: rows(
                r#"[{"EFNAEIDIBLM": 2, "IBKIDIDOMMA": 285032, "OBCPKHGLCPF": [1, 1, 1, 2, 2, 2, 4],
                    "PICEKJDNBFB": 285012, "id": 2, "watcherID": 15082002}]"#,
            ),
            jigsaws: rows(
                r#"[{"AMOFJLKKIAC": 70515, "IKOPGAFOPDK": 101, "id": 1, "pushTipsId": 6059}]"#,
            ),
            gears: rows(r#"[{"gadgetID": 70290396, "id": 1, "materialID": 101847}]"#),
        };

        let level = tables.levels.get(2).unwrap();
        assert_eq!(level.open_day_index, 2);
        assert_eq!(tables.gear_count(2, 1), 3);
        assert_eq!(tables.gear_count(2, 4), 1);
        assert_eq!(tables.gear_count(2, 3), 0);
        assert_eq!(tables.gear_count(9, 1), 0);
        assert_eq!(tables.jigsaws.get(1).unwrap().main_quest_id, 70_515);
        assert_eq!(tables.quest_state_trigger_id(), 101);
        assert!(tables.gears.get(1).is_some());
        assert_eq!(GearTables::default().quest_state_trigger_id(), 0);
    }
}
