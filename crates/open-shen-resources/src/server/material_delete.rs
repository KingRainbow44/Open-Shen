use std::collections::BTreeMap;

use open_shen_types::{ItemId, ItemType};
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::item::{MaterialRow, MaterialType};
use crate::excel::tower::LocalTime;
use crate::server::quest_accept::OverlaySource;
use crate::table::{Row, Table};

/// When an expiring material's units go, official 3.4 `MaterialDeleteExcelConfig`'s three types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpireRule {
    /// Each obtained batch goes `secs` after it was obtained.
    CountDown { secs: u32 },
    /// Each batch goes `secs` into the week `weeks` after the one it was obtained in.
    DelayWeekCountDown { weeks: u32, secs: u32 },
    /// The whole stack goes at once, a server local time.
    DateTime { at: LocalTime },
}

/// Official `RoundType`; the default is `Floor`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RoundType {
    #[default]
    #[serde(rename = "ROUND_TYPE_FLOOR")]
    Floor,
    #[serde(rename = "ROUND_TYPE_ROUND")]
    Round,
    #[serde(rename = "ROUND_TYPE_CEIL")]
    Ceil,
}

/// One expiring material; `returns` is a ratio per expired unit, rounded on the stack's total.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialDeleteRow {
    pub item_id: ItemId,
    pub rule: ExpireRule,
    pub returns: Vec<(ItemId, f32)>,
    pub round: RoundType,
}

impl Row for MaterialDeleteRow {
    type Key = ItemId;

    fn key(&self) -> ItemId {
        self.item_id
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
enum ExpireType {
    CountDown,
    DateTime,
    DelayWeekCountDown,
}

/// `{"id": 101001, "expireType": "CountDown", "expireTimeParam": ["604800"],
/// "returnItemMap": {"202": 1.5}, "roundType": "ROUND_TYPE_CEIL"}`, the 3.4 column names.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct MaterialDeleteJson {
    id: ItemId,
    expire_type: ExpireType,
    #[serde(default)]
    expire_time_param: Vec<String>,
    #[serde(default)]
    return_item_map: BTreeMap<u32, f32>,
    #[serde(default)]
    round_type: RoundType,
    /// `"Extracted"` or `"Curated"`, for curators only.
    #[serde(default, rename = "source")]
    _source: Option<OverlaySource>,
}

/// Official `rewriteMaterialDeleteExcelConfig` and `checkMaterialDeleteExcelConfig`.
pub(crate) fn material_deletes(
    path: &str,
    materials: &[MaterialRow],
    rows: Vec<MaterialDeleteJson>,
) -> Result<Table<MaterialDeleteRow>, PackError> {
    let mut checked = Vec::with_capacity(rows.len());
    for (row, json) in rows.into_iter().enumerate() {
        let invalid = |message: String| PackError::Invalid {
            path: path.to_owned(),
            row,
            message,
        };
        checked.push(check_row(materials, json).map_err(invalid)?);
    }

    Table::from_rows(path, checked)
}

fn check_row(
    materials: &[MaterialRow],
    json: MaterialDeleteJson,
) -> Result<MaterialDeleteRow, String> {
    let material = |id: ItemId| materials.iter().find(|row| row.id == id);
    let Some(row) = material(json.id).filter(|row| row.item_type == ItemType::Material) else {
        return Err(format!("{} is not a material", json.id));
    };
    if row.material_type == MaterialType::HomeSeed && !json.return_item_map.is_empty() {
        return Err(format!("seed {} returns items", json.id));
    }

    let mut returns = Vec::with_capacity(json.return_item_map.len());
    for (item, ratio) in json.return_item_map {
        let item = ItemId(item);
        if material(item).is_none() {
            return Err(format!("return item {item} is not in the material excel"));
        }
        if !(ratio >= 0.0 && ratio.is_finite()) {
            return Err(format!("return item {item} has ratio {ratio}"));
        }
        returns.push((item, ratio));
    }

    Ok(MaterialDeleteRow {
        item_id: json.id,
        rule: expire_rule(json.expire_type, &json.expire_time_param)?,
        returns,
        round: json.round_type,
    })
}

fn expire_rule(expire_type: ExpireType, params: &[String]) -> Result<ExpireRule, String> {
    let number = |at: usize| -> Result<u32, String> {
        let text = params.get(at).ok_or(format!("time param {at} missing"))?;
        text.parse()
            .map_err(|_| format!("time param {at} is {text:?}"))
    };
    match expire_type {
        ExpireType::CountDown => match number(0)? {
            0 => Err("a count down of 0".to_owned()),
            secs => Ok(ExpireRule::CountDown { secs }),
        },
        ExpireType::DelayWeekCountDown => {
            let (weeks, secs) = (number(0)?, number(1)?);
            if !(1..=54).contains(&weeks) {
                return Err(format!("a delay of {weeks} weeks"));
            }
            Ok(ExpireRule::DelayWeekCountDown { weeks, secs })
        }
        ExpireType::DateTime => {
            let text = params.first().map_or("", String::as_str);
            let at = LocalTime::parse(text).ok_or(format!("date time {text:?}"))?;
            Ok(ExpireRule::DateTime { at })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/MaterialDelete.json";
    const CRYSTAL: u32 = 101001;
    const SEED: u32 = 101002;
    const MORA: u32 = 202;

    fn materials() -> Vec<MaterialRow> {
        let row = |id, item_type, material_type| MaterialRow {
            id: ItemId(id),
            item_type,
            material_type,
            ..MaterialRow::default()
        };
        vec![
            row(CRYSTAL, ItemType::Material, MaterialType::default()),
            row(SEED, ItemType::Material, MaterialType::HomeSeed),
            row(MORA, ItemType::Virtual, MaterialType::default()),
        ]
    }

    fn load(json: &str) -> Result<Table<MaterialDeleteRow>, PackError> {
        let rows = serde_json::from_str(json).unwrap();
        material_deletes(PATH, &materials(), rows)
    }

    #[test]
    fn each_expire_type_reads_its_params() {
        let table = load(
            r#"[
            {"id": 101001, "expireType": "DelayWeekCountDown", "expireTimeParam": ["2", "3600"],
             "returnItemMap": {"202": 1.5}, "roundType": "ROUND_TYPE_CEIL", "source": "Extracted"},
            {"id": 101002, "expireType": "DateTime", "expireTimeParam": ["2026-12-01 04:00:00"]}
        ]"#,
        )
        .unwrap();

        let crystal = table.get(ItemId(CRYSTAL)).unwrap();
        assert_eq!(
            crystal.rule,
            ExpireRule::DelayWeekCountDown {
                weeks: 2,
                secs: 3600
            }
        );
        assert_eq!(crystal.returns, [(ItemId(MORA), 1.5)]);
        assert_eq!(crystal.round, RoundType::Ceil);
        let seed = table.get(ItemId(SEED)).unwrap();
        let at = LocalTime::parse("2026-12-01 04:00:00").unwrap();
        assert_eq!(seed.rule, ExpireRule::DateTime { at });
        assert_eq!(seed.round, RoundType::Floor);
        let count_down =
            load(r#"[{"id": 101001, "expireType": "CountDown", "expireTimeParam": ["60"]}]"#);
        let rule = count_down.unwrap().get(ItemId(CRYSTAL)).unwrap().rule;
        assert_eq!(rule, ExpireRule::CountDown { secs: 60 });
    }

    #[test]
    fn rows_official_refuses_fail_the_load() {
        let refused = [
            r#"{"id": 202, "expireType": "CountDown", "expireTimeParam": ["60"]}"#,
            r#"{"id": 101001, "expireType": "CountDown", "expireTimeParam": ["0"]}"#,
            r#"{"id": 101001, "expireType": "DelayWeekCountDown", "expireTimeParam": ["55", "0"]}"#,
            r#"{"id": 101001, "expireType": "DelayWeekCountDown", "expireTimeParam": ["1"]}"#,
            r#"{"id": 101001, "expireType": "DateTime", "expireTimeParam": ["2026-12-01"]}"#,
            r#"{"id": 101002, "expireType": "CountDown", "expireTimeParam": ["60"],
                "returnItemMap": {"202": 1}}"#,
            r#"{"id": 101001, "expireType": "CountDown", "expireTimeParam": ["60"],
                "returnItemMap": {"202": -1}}"#,
            r#"{"id": 101001, "expireType": "CountDown", "expireTimeParam": ["60"],
                "returnItemMap": {"999": 1}}"#,
        ];
        for row in refused {
            let result = load(&format!("[{row}]"));
            assert!(matches!(result, Err(PackError::Invalid { .. })), "{row}");
        }
    }
}
