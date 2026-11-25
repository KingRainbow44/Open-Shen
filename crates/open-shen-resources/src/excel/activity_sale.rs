//! `NewActivitySaleExcelConfigData`, the discounts an activity cond exec switches on.

use open_shen_types::ItemId;
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::quest_type::{TypeName, TypeNamed};
use crate::table::{Row, Table};

/// 3.4 `NewActivitySaleType`; 7.2 holds only weapon upgrade sales.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewActivitySaleType {
    WeaponUpgrade,
}

impl TypeNamed for NewActivitySaleType {
    fn from_excel_name(name: &str) -> Option<Self> {
        (name == "NEW_ACTIVITY_SALE_TYPE_WEAPON_UPGRADE").then_some(Self::WeaponUpgrade)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivitySaleRow {
    pub id: u32,
    pub sale_type: TypeName<NewActivitySaleType>,
    /// `["13419", "1.5"]`: the weapon's item id, then its upgrade exp ratio.
    pub sale_param: Vec<String>,
}

/// Official `ActivityWeaponUpgradeSaleConfig`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponUpgradeSale {
    pub weapon: ItemId,
    pub ratio: f32,
}

impl ActivitySaleRow {
    /// `None` for another type; a weapon upgrade row's params were checked at load.
    pub fn weapon_upgrade(&self) -> Option<WeaponUpgradeSale> {
        if self.sale_type != TypeName::Known(NewActivitySaleType::WeaponUpgrade) {
            return None;
        }
        let weapon = self.sale_param.first()?.trim().parse().ok()?;
        let ratio = self.sale_param.get(1)?.trim().parse().ok()?;

        Some(WeaponUpgradeSale {
            weapon: ItemId(weapon),
            ratio,
        })
    }
}

impl Row for ActivitySaleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `rewriteActivitySaleConfig`: a weapon upgrade row without a weapon and ratio fails.
pub(crate) fn check_sales(
    path: &str,
    rows: Vec<ActivitySaleRow>,
) -> Result<Table<ActivitySaleRow>, PackError> {
    let weapon_upgrade = TypeName::Known(NewActivitySaleType::WeaponUpgrade);
    for (row, sale) in rows.iter().enumerate() {
        if sale.sale_type == weapon_upgrade && sale.weapon_upgrade().is_none() {
            let message = format!("unreadable weapon upgrade params {:?}", sale.sale_param);
            let path = path.to_owned();
            return Err(PackError::Invalid { path, row, message });
        }
    }

    Table::from_rows(path, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "ExcelBinOutput/NewActivitySaleExcelConfigData.json";

    fn sales(json: &str) -> Result<Table<ActivitySaleRow>, PackError> {
        check_sales(PATH, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn a_weapon_upgrade_sale_reads_its_weapon_and_ratio() {
        let json = r#"[{"bufftipsTextMapHash": 3614503488, "id": 8,
            "saleParam": ["13419", "1.5"], "saleType": "NEW_ACTIVITY_SALE_TYPE_WEAPON_UPGRADE"}]"#;

        let sales = sales(json).unwrap();

        let sale = WeaponUpgradeSale {
            weapon: ItemId(13_419),
            ratio: 1.5,
        };
        assert_eq!(sales.get(8).unwrap().weapon_upgrade(), Some(sale));
    }

    #[test]
    fn an_unreadable_weapon_upgrade_param_fails_the_load() {
        let json = r#"[{"id": 1, "saleParam": ["11413"],
            "saleType": "NEW_ACTIVITY_SALE_TYPE_WEAPON_UPGRADE"}]"#;

        let error = sales(json).unwrap_err().to_string();

        assert_eq!(
            error,
            format!("{PATH}: row 0: unreadable weapon upgrade params [\"11413\"]")
        );
    }

    #[test]
    fn a_sale_of_another_type_loads_without_a_weapon() {
        let json = r#"[{"id": 30, "saleParam": ["x"], "saleType": "NEW_ACTIVITY_SALE_TYPE_SHOP"}]"#;

        let sales = sales(json).unwrap();

        assert_eq!(sales.get(30).unwrap().weapon_upgrade(), None);
    }
}
