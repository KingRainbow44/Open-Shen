use open_shen_types::{AvatarId, ItemId, RewardId};
use serde::{Deserialize, Deserializer};

use crate::table::Row;

/// `NPCIntelligenceExcelConfigData`: an NPC with something to tell, once per player.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NpcIntelligenceRow {
    pub id: u32,
    pub reward_id: RewardId,
}

impl Row for NpcIntelligenceRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `IntelligenceShopExcelConfigData`: a piece of intel Katheryne sells, each opening a quest.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct IntelligenceGoodsRow {
    pub id: u32,
    /// How many of `IntelligenceRules::item` it costs.
    #[serde(rename = "KOPGPHKIMBN", alias = "LNDBPEMDGDP")]
    pub cost: u32,
    /// All must hold. Padding dropped.
    #[serde(
        rename = "HOMCJPOPPLH",
        alias = "OEDBEKPHMEL",
        deserialize_with = "goods_conds"
    )]
    pub conds: Vec<IntelligenceGoodsCond>,
}

impl Row for IntelligenceGoodsRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `{"type": "INTELLIGENCE_SHOP_ITEM_HAS_BOUGHT", "param": ["1,2,3,4"]}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntelligenceGoodsCond {
    pub kind: IntelligenceCondType,
    pub ids: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum IntelligenceCondType {
    #[default]
    #[serde(skip)]
    None,
    #[serde(rename = "INTELLIGENCE_SHOP_ITEM_HAS_BOUGHT")]
    HasBought,
    #[serde(rename = "HAS_FORMAL_AVATAR")]
    HasFormalAvatar,
    #[serde(other)]
    Unknown,
}

fn goods_conds<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<IntelligenceGoodsCond>, D::Error> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Raw {
        #[serde(rename = "type")]
        kind: IntelligenceCondType,
        param: Vec<String>,
    }

    let rows = Vec::<Raw>::deserialize(deserializer)?;
    let named = rows
        .into_iter()
        .filter(|row| row.kind != IntelligenceCondType::None);

    named
        .map(|row| {
            let ids = row.param.first().map_or("", String::as_str).split(',');
            let ids = ids.map(|id| id.trim().parse()).collect::<Result<_, _>>();

            Ok(IntelligenceGoodsCond {
                kind: row.kind,
                ids: ids.map_err(serde::de::Error::custom)?,
            })
        })
        .collect()
}

/// `IntelligenceConstExcelConfigData`: `{"type": "REFRESH_COUNT", "paramList": ["6", ""]}`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct IntelligenceConstRow {
    #[serde(rename = "type")]
    kind: IntelligenceConstType,
    param_list: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
enum IntelligenceConstType {
    #[serde(rename = "REFRESH_COUNT")]
    RefreshCount,
    #[serde(rename = "ITEM_ID")]
    Item,
    #[serde(rename = "OPEN_AVATAR_ID")]
    OpenAvatar,
    #[default]
    #[serde(other)]
    Unknown,
}

/// What the const rows say of scanning and buying.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntelligenceRules {
    pub scans_per_week: u32,
    /// What the goods are paid in.
    pub item: ItemId,
    /// Who can scan an NPC.
    pub avatars: Vec<AvatarId>,
}

impl IntelligenceRules {
    pub(crate) fn of(rows: &[IntelligenceConstRow]) -> Self {
        let numbers = |kind| {
            let row = rows.iter().find(|row| row.kind == kind);
            let params = row.map_or(&[][..], |row| &row.param_list);
            params.iter().filter_map(|param| param.parse::<u32>().ok())
        };

        Self {
            scans_per_week: numbers(IntelligenceConstType::RefreshCount)
                .next()
                .unwrap_or(0),
            item: ItemId(numbers(IntelligenceConstType::Item).next().unwrap_or(0)),
            avatars: numbers(IntelligenceConstType::OpenAvatar)
                .map(AvatarId)
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goods_read_their_cost_and_conds_by_the_7_2_and_the_7_3_keys() {
        let free = r#"{"id": 5, "HOMCJPOPPLH": [
            {"param": ["1,2,3,4"], "type": "INTELLIGENCE_SHOP_ITEM_HAS_BOUGHT"},
            {"param": ["10000122"], "type": "HAS_FORMAL_AVATAR"}]}"#;
        let paid = r#"{"id": 1, "LNDBPEMDGDP": 5,
            "OEDBEKPHMEL": [{"param": [""]}, {"param": [""]}]}"#;

        let free: IntelligenceGoodsRow = serde_json::from_str(free).unwrap();
        let paid: IntelligenceGoodsRow = serde_json::from_str(paid).unwrap();

        let cond = |kind, ids: &[u32]| IntelligenceGoodsCond { kind, ids: ids.to_vec() };
        assert_eq!(
            (free.cost, free.conds),
            (
                0,
                vec![
                    cond(IntelligenceCondType::HasBought, &[1, 2, 3, 4]),
                    cond(IntelligenceCondType::HasFormalAvatar, &[10000122]),
                ]
            )
        );
        assert_eq!((paid.cost, paid.conds), (5, vec![]));
    }

    #[test]
    fn a_goods_cond_without_numbers_is_refused() {
        let row = r#"{"id": 5, "HOMCJPOPPLH": [{"param": ["x"], "type": "HAS_FORMAL_AVATAR"}]}"#;

        assert!(serde_json::from_str::<IntelligenceGoodsRow>(row).is_err());
    }

    #[test]
    fn the_const_rows_give_the_rules() {
        let rows = r#"[
            {"paramList": ["990211", ""], "type": "REFRESH_POLICY"},
            {"paramList": ["6", ""], "type": "REFRESH_COUNT"},
            {"paramList": ["121330", ""], "type": "ITEM_ID"},
            {"paramList": ["10000122", "10000124", ""], "type": "OPEN_AVATAR_ID"}]"#;
        let rows: Vec<IntelligenceConstRow> = serde_json::from_str(rows).unwrap();

        let rules = IntelligenceRules {
            scans_per_week: 6,
            item: ItemId(121330),
            avatars: vec![AvatarId(10000122), AvatarId(10000124)],
        };
        assert_eq!(IntelligenceRules::of(&rows), rules);
    }
}
