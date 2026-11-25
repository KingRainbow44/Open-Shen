use std::collections::HashSet;

use open_shen_types::ItemId;
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::home::{HomeWoodRow, WoodMaterial, wood_materials};

pub(crate) const WOOD_OVERLAY: &str = "Server/HomeWorldWood.json";

/// Official 3.4's limit for every wood it has; a 7.2-only wood takes it as a seed.
pub(crate) const SEED_WOOD_EXCHANGE_LIMIT: u32 = 50;

/// 3.4's `HomeWorldWoodRefreshType`; official refuses any other at load.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
enum WoodRefresh {
    #[serde(rename = "HOME_WORLD_WOOD_REFRESH_WEEKLY")]
    Weekly,
}

/// The `HomeWorldWoodExcelConfigData` server columns 7.2 strips.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HomeWoodServerRow {
    wood_id: ItemId,
    exchange_limit: u32,
    #[serde(rename = "refreshType")]
    _refresh: WoodRefresh,
    #[serde(default, deserialize_with = "wood_materials")]
    material_list: Vec<WoodMaterial>,
}

/// Writes each row's limit onto its wood, the seed onto the rest; an unknown wood fails.
pub(crate) fn apply_wood_server_rows(
    path: &str,
    woods: &mut [HomeWoodRow],
    rows: Vec<HomeWoodServerRow>,
) -> Result<(), PackError> {
    for wood in woods.iter_mut() {
        wood.exchange_limit = SEED_WOOD_EXCHANGE_LIMIT;
    }

    let mut written = HashSet::new();
    for (row, server) in rows.into_iter().enumerate() {
        let invalid = |message| PackError::Invalid {
            path: path.to_owned(),
            row,
            message,
        };
        let wood_id = server.wood_id;
        let Some(wood) = woods.iter_mut().find(|wood| wood.wood_id == wood_id) else {
            return Err(invalid(format!("wood {} has no excel row", wood_id.0)));
        };
        if !written.insert(wood_id) {
            return Err(invalid(format!("wood {} is given twice", wood_id.0)));
        }
        if server.exchange_limit == 0 {
            return Err(invalid(format!("wood {} has no exchange limit", wood_id.0)));
        }

        wood.exchange_limit = server.exchange_limit;
        if wood.material_list.is_empty() {
            wood.material_list = server.material_list;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PINE: ItemId = ItemId(101301);
    const FIR: ItemId = ItemId(101334);

    fn wood(wood_id: ItemId, material_list: Vec<WoodMaterial>) -> HomeWoodRow {
        HomeWoodRow {
            wood_id,
            material_list,
            ..HomeWoodRow::default()
        }
    }

    fn rows(json: &str) -> Vec<HomeWoodServerRow> {
        serde_json::from_str(json).unwrap()
    }

    fn material(item: u32, cost: u32) -> WoodMaterial {
        WoodMaterial {
            item: ItemId(item),
            cost,
            gain: 1,
        }
    }

    #[test]
    fn a_server_row_writes_its_limit_and_other_woods_take_the_seed() {
        let mut woods = vec![wood(PINE, vec![material(101001, 3)]), wood(FIR, Vec::new())];
        let server = rows(
            r#"[{"woodId": 101301, "exchangeLimit": 40,
                 "refreshType": "HOME_WORLD_WOOD_REFRESH_WEEKLY"}]"#,
        );

        apply_wood_server_rows(WOOD_OVERLAY, &mut woods, server).unwrap();

        assert_eq!(woods[0].exchange_limit, 40);
        assert_eq!(woods[1].exchange_limit, SEED_WOOD_EXCHANGE_LIMIT);
    }

    #[test]
    fn the_excel_materials_win_and_the_overlay_fills_only_an_empty_list() {
        let mut woods = vec![wood(PINE, vec![material(101001, 3)]), wood(FIR, Vec::new())];
        let server = rows(
            r#"[{"woodId": 101301, "exchangeLimit": 50,
                 "refreshType": "HOME_WORLD_WOOD_REFRESH_WEEKLY",
                 "materialList": [[101002, 2, 1]]},
                {"woodId": 101334, "exchangeLimit": 50,
                 "refreshType": "HOME_WORLD_WOOD_REFRESH_WEEKLY",
                 "materialList": [[101002, 2, 1]]}]"#,
        );

        apply_wood_server_rows(WOOD_OVERLAY, &mut woods, server).unwrap();

        assert_eq!(woods[0].material_list, [material(101001, 3)]);
        assert_eq!(woods[1].material_list, [material(101002, 2)]);
    }

    #[test]
    fn a_wood_the_excel_lacks_a_repeated_wood_or_a_zero_limit_fails() {
        let weekly = r#""refreshType": "HOME_WORLD_WOOD_REFRESH_WEEKLY""#;
        let unknown = format!(r#"[{{"woodId": 4242, "exchangeLimit": 50, {weekly}}}]"#);
        let repeated = format!(
            r#"[{{"woodId": 101301, "exchangeLimit": 50, {weekly}}},
                {{"woodId": 101301, "exchangeLimit": 40, {weekly}}}]"#
        );
        let zero = format!(r#"[{{"woodId": 101301, "exchangeLimit": 0, {weekly}}}]"#);
        let apply = |json: &str| {
            let mut woods = vec![wood(PINE, Vec::new())];
            apply_wood_server_rows(WOOD_OVERLAY, &mut woods, rows(json)).map_err(|e| e.to_string())
        };

        assert_eq!(
            apply(&unknown),
            Err("Server/HomeWorldWood.json: row 0: wood 4242 has no excel row".to_owned())
        );
        assert!(apply(&repeated).is_err());
        assert!(apply(&zero).is_err());
    }

    #[test]
    fn a_refresh_type_other_than_weekly_is_refused() {
        let json = r#"[{"woodId": 101301, "exchangeLimit": 50,
                        "refreshType": "HOME_WORLD_WOOD_REFRESH_NONE"}]"#;

        assert!(serde_json::from_str::<Vec<HomeWoodServerRow>>(json).is_err());
    }
}
