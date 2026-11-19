use open_shen_types::GadgetId;
use serde::Deserialize;

use crate::table::Row;

/// `{"gadgetId": 70210001, "serverController": "Chest_Interact"}`; fan-made, not official.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GadgetControllerRow {
    pub gadget_id: GadgetId,
    pub server_controller: String,
}

impl GadgetControllerRow {
    /// Official `server_script` trimmed, so a blank name is no controller at all.
    pub fn controller(&self) -> Option<&str> {
        let name = self.server_controller.trim();
        (!name.is_empty()).then_some(name)
    }
}

impl Row for GadgetControllerRow {
    type Key = GadgetId;
    fn key(&self) -> GadgetId {
        self.gadget_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Table;

    const PATH: &str = "Server/GadgetController.json";

    fn rows(json: &str) -> Vec<GadgetControllerRow> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_controller_is_its_trimmed_name_and_a_blank_one_is_none() {
        let table = Table::from_rows(
            PATH,
            rows(
                r#"[{"gadgetId": 70210001, "serverController": " Chest_Interact "},
                    {"gadgetId": 70130006, "serverController": "  "}]"#,
            ),
        )
        .unwrap();
        let controller = |id| table.get(GadgetId(id)).and_then(|row| row.controller());
        assert_eq!(controller(70210001), Some("Chest_Interact"));
        assert_eq!(controller(70130006), None);
        assert_eq!(controller(70000001), None);
    }

    #[test]
    fn a_gadget_listed_twice_fails_the_load() {
        let twice = rows(
            r#"[{"gadgetId": 1, "serverController": "a"}, {"gadgetId": 1, "serverController": "b"}]"#,
        );
        assert!(Table::from_rows(PATH, twice).is_err());
    }
}
