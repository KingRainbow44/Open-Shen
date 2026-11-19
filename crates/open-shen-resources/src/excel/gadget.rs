use open_shen_types::{GadgetId, ItemCount, ItemId};
use serde::{Deserialize, Deserializer};

use crate::excel::item_counts;
use crate::table::Row;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GadgetRow {
    pub id: GadgetId,
    /// The entity type name, `Chest` or `GatherObject`; empty on 137 7.2 rows.
    #[serde(rename = "type")]
    pub gadget_type: String,
    /// `VISION_LEVEL_SUPER` and the like; empty when absent.
    pub vision_level: String,
    /// The `BinOutput/Gadget` config name; empty when absent.
    pub json_name: String,
    pub has_move: bool,
}

/// Keyed by `pointType`, the key official `findGatherExcelConfig` looks up.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GatherRow {
    pub point_type: u32,
    pub gadget_id: GadgetId,
    pub item_id: ItemId,
    /// Official replaces it by `saveType` through `CONST_VALUE_GATHER_SAVETYPE_TO_GATHERID`.
    pub refresh_id: u32,
    pub is_forbid_guest: bool,
    pub init_disable_interact: bool,
    /// `POINT_AIR` for fruit hanging off its tree; empty when absent.
    pub point_location: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GadgetInteractRow {
    pub interact_id: u32,
    #[serde(deserialize_with = "interact_actions")]
    pub action_list: Vec<InteractAction>,
    #[serde(deserialize_with = "interact_conds")]
    pub cond_list: Vec<InteractCond>,
    #[serde(deserialize_with = "item_counts")]
    pub cost_items: Vec<ItemCount>,
    pub is_mp_mode_interact: bool,
    pub is_guest_interact: bool,
}

/// `{"actionType": "INTERACT_ACTION_STATE", "param": [201, 0]}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InteractAction {
    pub action_type: String,
    pub param: Vec<i64>,
}

/// `{"condType": "INTERACT_COND_PLAYER_LEVEL_GREATER_EQUAL_THAN", "param": ["30", ""]}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InteractCond {
    pub cond_type: String,
    pub param: Vec<String>,
}

/// The dump pads `actionList` with `{"param": [0, 0]}`; those are dropped here.
fn interact_actions<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<InteractAction>, D::Error> {
    let mut actions = Vec::<InteractAction>::deserialize(deserializer)?;
    actions.retain(|action| !action.action_type.is_empty());
    Ok(actions)
}

fn interact_conds<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<InteractCond>, D::Error> {
    let mut conds = Vec::<InteractCond>::deserialize(deserializer)?;
    conds.retain(|cond| !cond.cond_type.is_empty());
    Ok(conds)
}

impl Row for GadgetRow {
    type Key = GadgetId;
    fn key(&self) -> GadgetId {
        self.id
    }
}

impl Row for GatherRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.point_type
    }
}

impl Row for GadgetInteractRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.interact_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gadget_row_reads_its_type_and_vision_level() {
        let rows: Vec<GadgetRow> = serde_json::from_str(
            r#"[{"id": 70210101, "type": "Chest", "visionLevel": "VISION_LEVEL_LITTLE_REMOTE",
                 "jsonName": "SceneObj_Chest_Default_Lv1", "campID": 9999},
                {"id": 70290001}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].id, GadgetId(70210101));
        assert_eq!(rows[0].gadget_type, "Chest");
        assert_eq!(rows[0].vision_level, "VISION_LEVEL_LITTLE_REMOTE");
        assert_eq!(
            (rows[1].gadget_type.as_str(), rows[1].vision_level.as_str()),
            ("", "")
        );
    }

    #[test]
    fn a_gather_row_is_keyed_by_point_type() {
        let rows: Vec<GatherRow> = serde_json::from_str(
            r#"[{"areaId": 998, "gadgetId": 70520001, "initDisableInteract": true,
                 "itemId": 101001, "pointType": 1001, "refreshId": 999930,
                 "saveType": "GATHER_SAVE_TYPE_LOW"},
                {"gadgetId": 70540001, "itemId": 100055, "pointType": 2001, "isForbidGuest": true,
                 "pointLocation": "POINT_AIR"}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].key(), 1001);
        assert_eq!(rows[0].gadget_id, GadgetId(70520001));
        assert_eq!(rows[0].item_id, ItemId(101001));
        assert_eq!(rows[0].refresh_id, 999930);
        assert!(rows[0].init_disable_interact && !rows[0].is_forbid_guest);
        assert!(rows[1].is_forbid_guest && !rows[1].init_disable_interact);
        assert_eq!(rows[1].refresh_id, 0);
        assert_eq!(rows[0].point_location, "");
        assert_eq!(rows[1].point_location, "POINT_AIR");
    }

    #[test]
    fn an_interact_row_drops_the_padding_of_its_lists() {
        let rows: Vec<GadgetInteractRow> = serde_json::from_str(
            r#"[{"actionList": [{"actionType": "INTERACT_ACTION_STATE", "param": [201, 0]},
                                {"param": [0, 0]}],
                 "actionType": "INTERACT_ACTION_STATE",
                 "condList": [{"param": ["", ""]},
                              {"condType": "INTERACT_COND_WIDGET_ON", "param": ["1", ""]}],
                 "costItems": [{"count": 1, "id": 100001}, {}, {}],
                 "interactId": 1, "isMpModeInteract": true, "param1": 201}]"#,
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(row.key(), 1);
        assert_eq!(row.action_list.len(), 1);
        assert_eq!(row.action_list[0].action_type, "INTERACT_ACTION_STATE");
        assert_eq!(row.action_list[0].param, [201, 0]);
        assert_eq!(row.cond_list.len(), 1);
        assert_eq!(row.cond_list[0].cond_type, "INTERACT_COND_WIDGET_ON");
        let cost = ItemCount {
            item: ItemId(100001),
            count: 1,
        };
        assert_eq!(row.cost_items, [cost]);
        assert!(row.is_mp_mode_interact && !row.is_guest_interact);
    }
}
