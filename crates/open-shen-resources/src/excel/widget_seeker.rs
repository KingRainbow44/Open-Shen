//! `WidgetNewSeekerExcelConfigData`: the kinds of target a treasure compass marks.

use open_shen_types::GadgetId;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SeekerTarget {
    /// A gadget that stands in the world.
    ExplicitMark,
    /// A gadget its group has yet to spawn.
    VirtualMark,
    OneoffSearch,
    #[default]
    #[serde(other)]
    Unknown,
}

/// When the client drops a mark by itself.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SeekerRemoveCond {
    #[serde(rename = "type")]
    pub kind: SeekerRemoveType,
    pub param_list: Vec<i32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum SeekerRemoveType {
    #[serde(rename = "WIDGET_SEEKER_REMOVE_STATE_ID_EQUAL")]
    StateEqual,
    #[serde(rename = "WIDGET_SEEKER_REMOVE_STATE_ID_INEQUAL")]
    StateNotEqual,
    /// The player came this close, in metres.
    #[serde(rename = "WIDGET_SEEKER_REMOVE_DISTANCE_LESS")]
    DistanceLess,
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WidgetSeekerRow {
    pub id: u32,
    pub target_type: SeekerTarget,
    /// Empty on a `VirtualMark` row, which takes the row before it.
    pub gadget_id_list: Vec<GadgetId>,
    #[serde(rename = "FECKGDJFEBD")]
    pub remove_conds: Vec<SeekerRemoveCond>,
}

impl WidgetSeekerRow {
    /// Whether the client would drop a mark on a gadget in `state` at once.
    pub fn drops_state(&self, state: u32) -> bool {
        self.remove_conds.iter().any(|cond| {
            let listed = cond.param_list.contains(&(state as i32));
            match cond.kind {
                SeekerRemoveType::StateEqual => listed,
                SeekerRemoveType::StateNotEqual => !listed,
                SeekerRemoveType::DistanceLess | SeekerRemoveType::Unknown => false,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seeker_row_reads_its_gadgets_and_the_states_that_drop_its_mark() {
        let row = r#"{"FECKGDJFEBD": [
            {"paramList": [2], "type": "WIDGET_SEEKER_REMOVE_DISTANCE_LESS"},
            {"paramList": [0], "type": "WIDGET_SEEKER_REMOVE_STATE_ID_INEQUAL"}, {}, {}],
            "gadgetIdList": [70350082, 70350457], "id": 1, "targetType": "EXPLICIT_MARK"}"#;
        let row: WidgetSeekerRow = serde_json::from_str(row).unwrap();

        assert_eq!(row.target_type, SeekerTarget::ExplicitMark);
        assert_eq!(row.gadget_id_list, [GadgetId(70350082), GadgetId(70350457)]);
        assert_eq!((row.drops_state(0), row.drops_state(201)), (false, true));
    }

    #[test]
    fn an_opened_chest_drops_its_mark() {
        let row = r#"{"FECKGDJFEBD": [
            {"paramList": [102], "type": "WIDGET_SEEKER_REMOVE_STATE_ID_EQUAL"}],
            "id": 3, "targetType": "VIRTUAL_MARK"}"#;
        let row: WidgetSeekerRow = serde_json::from_str(row).unwrap();

        assert_eq!(row.target_type, SeekerTarget::VirtualMark);
        assert_eq!((row.drops_state(102), row.drops_state(0)), (true, false));
    }
}
