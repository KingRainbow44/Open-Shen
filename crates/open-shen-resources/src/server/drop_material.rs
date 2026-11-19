use open_shen_types::ItemId;
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::item::MaterialRow;
use crate::server::reliquary_weight::slots;

/// `{"itemId": 221001, "autoPick": true}`; seeded from AstaPS-Resource, not official.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DropMaterialRow {
    item_id: ItemId,
    auto_pick: bool,
}

/// `autoPick` stands in for the hidden `autoEnterBag`; an id the excel lacks fails.
pub(crate) fn mark_auto_enter_bag(
    path: &str,
    materials: &mut [MaterialRow],
    rows: Vec<DropMaterialRow>,
) -> Result<(), PackError> {
    let ids = rows.iter().map(|row| row.item_id.0);
    let slots = slots(path, materials.iter().map(|row| row.id.0), ids)?;
    for (slot, row) in slots.into_iter().zip(rows) {
        materials[slot].auto_enter_bag |= row.auto_pick;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/DropMaterial.json";

    fn materials() -> Vec<MaterialRow> {
        [101001, 221001]
            .map(|id| MaterialRow {
                id: ItemId(id),
                ..MaterialRow::default()
            })
            .into()
    }

    #[test]
    fn auto_pick_marks_its_material_auto_enter_bag() {
        let mut materials = materials();
        let rows = serde_json::from_str(
            r#"[{"itemId": 221001, "autoPick": true}, {"itemId": 101001, "autoPick": false}]"#,
        )
        .unwrap();
        mark_auto_enter_bag(PATH, &mut materials, rows).unwrap();
        let marked: Vec<_> = materials
            .iter()
            .map(|row| (row.id.0, row.auto_enter_bag))
            .collect();
        assert_eq!(marked, [(101001, false), (221001, true)]);
    }

    #[test]
    fn auto_pick_false_keeps_an_excel_auto_enter_bag() {
        let mut materials = materials();
        materials[0].auto_enter_bag = true;
        let rows = serde_json::from_str(r#"[{"itemId": 101001, "autoPick": false}]"#).unwrap();
        mark_auto_enter_bag(PATH, &mut materials, rows).unwrap();
        assert!(materials[0].auto_enter_bag);
    }

    #[test]
    fn an_item_the_material_excel_lacks_fails_naming_file_and_row() {
        let rows = serde_json::from_str(r#"[{"itemId": 999, "autoPick": true}]"#).unwrap();
        let error = mark_auto_enter_bag(PATH, &mut materials(), rows).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Server/DropMaterial.json: row 0: id 999 has no excel row"
        );
    }

    #[test]
    fn an_item_listed_twice_fails() {
        let rows = serde_json::from_str(
            r#"[{"itemId": 221001, "autoPick": true}, {"itemId": 221001, "autoPick": false}]"#,
        )
        .unwrap();
        let error = mark_auto_enter_bag(PATH, &mut materials(), rows).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Server/DropMaterial.json: row 1: duplicate key 221001"
        );
    }
}
