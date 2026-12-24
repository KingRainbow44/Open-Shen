//! The 7.3 ice creature tables: what Snezhnaya's players build from True Ice, and how many.

use open_shen_types::{AvatarId, DungeonId, GadgetId, QuestId, SceneId};
use serde::Deserialize;

use crate::table::{Row, Table};

/// `IceCreatureExcelConfigData`: a creature, whose gadgets are its looks.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IceCreatureRow {
    pub id: u32,
    pub gadget_id_list: Vec<GadgetId>,
    /// The Kresnik energy building one takes.
    #[serde(rename = "NKPPCHJDJDA")]
    pub energy: u32,
    /// The ice creature material building one takes.
    #[serde(rename = "KLJLHBCCCKK")]
    pub material: u32,
}

impl Row for IceCreatureRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `IceCreatureGadgetExcelConfigData`: one look of a creature.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IceCreatureGadgetRow {
    pub gadget_id: GadgetId,
    pub is_default_unlocked: bool,
}

impl Row for IceCreatureGadgetRow {
    type Key = GadgetId;

    fn key(&self) -> GadgetId {
        self.gadget_id
    }
}

/// `IceCreatureAreaExcelConfigData`: how many of a creature a level 1 area holds.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IceCreatureAreaRow {
    /// Level 1.
    pub area_id: u32,
    #[serde(rename = "JBNBGICFKGF")]
    pub creature_id: u32,
    pub max_num: u32,
}

/// `IceCreatureDungeonExcelConfigData`: how many of a creature a dungeon holds.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IceCreatureDungeonRow {
    pub dungeon_id: DungeonId,
    #[serde(rename = "JBNBGICFKGF")]
    pub creature_id: u32,
    pub max_num: u32,
}

/// `IceCreatureMiscExcelConfigData`, one row: the scenes that allow building.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IceCreatureMiscRow {
    pub scene_id_list: Vec<SceneId>,
}

/// `IceCreatureOverrideEnergyExcelConfigData`: an avatar whose team builds a creature for free.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IceCreatureFreeEnergyRow {
    pub avatar_id: AvatarId,
    #[serde(rename = "JBNBGICFKGF")]
    pub creature_id: u32,
}

/// `Server/IceCreatureUnlock.json`: the quest step whose end unlocks a gadget.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IceCreatureUnlockRow {
    pub id: GadgetId,
    pub quest_id: QuestId,
}

impl Row for IceCreatureUnlockRow {
    type Key = GadgetId;

    fn key(&self) -> GadgetId {
        self.id
    }
}

/// `Server/IceCreaturePrototype.json`: the gadget a prototype in the world is a blueprint of.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IceCreaturePrototypeRow {
    pub id: GadgetId,
    pub gadget_id: GadgetId,
}

impl Row for IceCreaturePrototypeRow {
    type Key = GadgetId;

    fn key(&self) -> GadgetId {
        self.id
    }
}

/// Empty before 7.0, so nothing can be built.
#[derive(Debug, Default)]
pub struct IceCreatureTables {
    pub creatures: Table<IceCreatureRow>,
    pub gadgets: Table<IceCreatureGadgetRow>,
    pub areas: Vec<IceCreatureAreaRow>,
    pub dungeons: Vec<IceCreatureDungeonRow>,
    pub misc: Vec<IceCreatureMiscRow>,
    pub free_energy: Vec<IceCreatureFreeEnergyRow>,
    pub unlocks: Table<IceCreatureUnlockRow>,
    pub prototypes: Table<IceCreaturePrototypeRow>,
}

impl IceCreatureTables {
    /// The creature a gadget is a look of.
    pub fn creature_of(&self, gadget: GadgetId) -> Option<&IceCreatureRow> {
        let mut creatures = self.creatures.iter();
        creatures.find(|row| row.gadget_id_list.contains(&gadget))
    }

    pub fn allows_scene(&self, scene: SceneId) -> bool {
        self.misc
            .iter()
            .any(|row| row.scene_id_list.contains(&scene))
    }

    /// `None` for an area no creature is built in.
    pub fn area_limit(&self, area: u32, creature: u32) -> Option<u32> {
        let row = self
            .areas
            .iter()
            .find(|row| row.area_id == area && row.creature_id == creature)?;

        Some(row.max_num)
    }

    /// `None` for a dungeon that doesn't list the creature.
    pub fn dungeon_limit(&self, dungeon: DungeonId, creature: u32) -> Option<u32> {
        let row = self
            .dungeons
            .iter()
            .find(|row| row.dungeon_id == dungeon && row.creature_id == creature)?;

        Some(row.max_num)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_creature_row_reads_its_two_costs_and_each_look() {
        let json = r#"[{"gadgetIdList": [73094010, 73190019], "id": 2,
            "KLJLHBCCCKK": 20, "NKPPCHJDJDA": 25}]"#;

        let rows: Vec<IceCreatureRow> = serde_json::from_str(json).unwrap();

        let cube = IceCreatureRow {
            id: 2,
            gadget_id_list: vec![GadgetId(73094010), GadgetId(73190019)],
            energy: 25,
            material: 20,
        };
        assert_eq!(rows, [cube]);
    }
}
