use open_shen_types::{ItemCount, ItemId};
use serde::Deserialize;

use crate::excel::item_counts;
use crate::table::Row;

/// Official `GachaType`; the 7.2 chronicled wish has no 3.4 code, so it reads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum GachaType {
    #[serde(rename = "GACHA_TYPE_NEWBIE")]
    Newbie,
    #[serde(rename = "GACHA_TYPE_STANDARD")]
    Standard,
    #[serde(rename = "GACHA_TYPE_STANDARD_AVATAR")]
    StandardAvatar,
    #[serde(rename = "GACHA_TYPE_STANDARD_WEAPON")]
    StandardWeapon,
    #[serde(rename = "GACHA_TYPE_ACTIVITY")]
    Activity,
    #[serde(rename = "GACHA_TYPE_ACTIVITY_AVATAR")]
    ActivityAvatar,
    #[serde(rename = "GACHA_TYPE_ACTIVITY_WEAPON")]
    ActivityWeapon,
    #[serde(rename = "GACHA_TYPE_SPECIAL_ACTIVITY_AVATAR")]
    SpecialActivityAvatar,
    /// Any other name; the gacha crate drops such a banner with `warn!`.
    #[serde(other)]
    Unknown,
}

impl GachaType {
    pub const ALL: [Self; 8] = [
        Self::Newbie,
        Self::Standard,
        Self::StandardAvatar,
        Self::StandardWeapon,
        Self::Activity,
        Self::ActivityAvatar,
        Self::ActivityWeapon,
        Self::SpecialActivityAvatar,
    ];

    pub const fn code(self) -> u32 {
        match self {
            Self::Newbie => 100,
            Self::Standard => 200,
            Self::StandardAvatar => 201,
            Self::StandardWeapon => 202,
            Self::Activity => 300,
            Self::ActivityAvatar => 301,
            Self::ActivityWeapon => 302,
            Self::SpecialActivityAvatar => 400,
            Self::Unknown => 0,
        }
    }

    /// Never returns `Unknown`.
    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }
}

/// Official `GachaItemParentType`: the star rarity a roll picks first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum GachaItemParentType {
    #[serde(rename = "GACHA_ITEM_PARENT_S5")]
    S5,
    #[serde(rename = "GACHA_ITEM_PARENT_S4")]
    S4,
    #[serde(rename = "GACHA_ITEM_PARENT_S3")]
    S3,
}

impl GachaItemParentType {
    pub const ALL: [Self; 3] = [Self::S5, Self::S4, Self::S3];

    pub const fn code(self) -> u32 {
        match self {
            Self::S5 => 1,
            Self::S4 => 2,
            Self::S3 => 3,
        }
    }

    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|rarity| rarity.code() == code)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum GachaItemType {
    #[serde(rename = "GACHA_ITEM_AVATAR_S5")]
    AvatarS5,
    #[serde(rename = "GACHA_ITEM_AVATAR_S4")]
    AvatarS4,
    #[serde(rename = "GACHA_ITEM_AVATAR_S3")]
    AvatarS3,
    #[serde(rename = "GACHA_ITEM_WEAPON_S5")]
    WeaponS5,
    #[serde(rename = "GACHA_ITEM_WEAPON_S4")]
    WeaponS4,
    #[serde(rename = "GACHA_ITEM_WEAPON_S3")]
    WeaponS3,
    #[serde(rename = "GACHA_ITEM_COMMON_MATERIAL")]
    CommonMaterial,
}

impl GachaItemType {
    pub const ALL: [Self; 7] = [
        Self::AvatarS5,
        Self::AvatarS4,
        Self::AvatarS3,
        Self::WeaponS5,
        Self::WeaponS4,
        Self::WeaponS3,
        Self::CommonMaterial,
    ];

    pub const fn code(self) -> u32 {
        match self {
            Self::AvatarS5 => 11,
            Self::AvatarS4 => 12,
            Self::AvatarS3 => 13,
            Self::WeaponS5 => 21,
            Self::WeaponS4 => 22,
            Self::WeaponS3 => 23,
            Self::CommonMaterial => 31,
        }
    }

    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }

    /// A common material counts as three-star, the lowest parent type.
    pub const fn rarity(self) -> GachaItemParentType {
        match self {
            Self::AvatarS5 | Self::WeaponS5 => GachaItemParentType::S5,
            Self::AvatarS4 | Self::WeaponS4 => GachaItemParentType::S4,
            Self::AvatarS3 | Self::WeaponS3 | Self::CommonMaterial => GachaItemParentType::S3,
        }
    }

    pub const fn is_avatar(self) -> bool {
        matches!(self, Self::AvatarS5 | Self::AvatarS4 | Self::AvatarS3)
    }

    pub const fn is_weapon(self) -> bool {
        matches!(self, Self::WeaponS5 | Self::WeaponS4 | Self::WeaponS3)
    }
}

/// Official `GachaGuaranteeType`, without the `_WITH_CHILDS` forms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum GuaranteeKind {
    #[serde(rename = "GACHA_GUARANTEE_SPECIFIED_COUNT")]
    SpecifiedCount,
    #[serde(rename = "GACHA_GUARANTEE_LOOP_COUNT")]
    LoopCount,
    #[serde(rename = "GACHA_GUARANTEE_N_COUNT")]
    NCount,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum GuaranteeReset {
    #[serde(rename = "GACHA_GUARANTEE_RESET_NONE")]
    Never,
    #[serde(rename = "GACHA_GUARANTEE_RESET_ACTIVITY_CHANGE")]
    ScheduleChange,
}

/// `{"rarity": "GACHA_ITEM_PARENT_S5", "prob": 5000, "items": [10000089]}`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaUpRow {
    pub rarity: GachaItemParentType,
    pub prob: u32,
    pub items: Vec<ItemId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaGuaranteeRow {
    /// Official `gacha_rule_id`: pity counters follow it across banners and reruns.
    pub id: u32,
    pub kind: GuaranteeKind,
    pub count: u32,
    pub rarity: GachaItemParentType,
    pub reset: GuaranteeReset,
}

/// A banner definition; operator calendar entries give its windows unless it is permanent.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaBannerRow {
    pub id: u32,
    pub gacha_type: GachaType,
    pub sort_id: u32,
    pub cost_item_id: ItemId,
    pub cost_item_num: u32,
    pub ten_cost_item_id: ItemId,
    pub ten_cost_item_num: u32,
    pub pool_id: u32,
    pub prob_rule_id: u32,
    /// 0 is unlimited.
    pub gacha_times_limit: u32,
    /// 0 is a banner without Epitomized Path.
    pub wish_max_progress: u32,
    pub up: Vec<GachaUpRow>,
    pub display_up4: Vec<ItemId>,
    pub display_up5: Vec<ItemId>,
    pub guarantees: Vec<GachaGuaranteeRow>,
    pub prefab_path: String,
    pub preview_prefab_path: String,
    pub title_textmap: String,
    /// `{schedule}`, `{type}` and `{banner}` are filled in per banner.
    pub record_url: String,
    pub prob_url: String,
    /// Set: open for everyone at all times under this schedule id, with no calendar entry.
    #[serde(default)]
    pub permanent_schedule_id: Option<u32>,
}

impl Row for GachaBannerRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaPoolRow {
    pub pool_id: u32,
    pub item_id: ItemId,
    pub item_type: GachaItemType,
    pub weight: u32,
}

impl Row for GachaPoolRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.pool_id
    }
}

/// Official `base_prob + inc_guarantee_prob * (times - start_guarantee_count)`, ten-thousandths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaProbRow<T> {
    pub key: T,
    pub base: u32,
    pub start: u32,
    pub inc: u32,
}

/// Capturing Radiance, reconstructed: the chance a lost 50/50 turns, by lost 50/50s in a row.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaRadianceRow {
    /// The last entry covers every longer streak.
    pub chance_by_streak: Vec<u32>,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaProbRuleRow {
    pub id: u32,
    /// Priority order, highest first; the last absorbs whatever the others leave of 10000.
    pub rarities: Vec<GachaProbRow<GachaItemParentType>>,
    pub item_types: Vec<GachaProbRow<GachaItemType>>,
    #[serde(default)]
    pub radiance: Option<GachaRadianceRow>,
}

impl Row for GachaProbRuleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Which pull a token drop row pays for; an avatar is maxed at six constellations or more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum TokenOutcome {
    New,
    Duplicate,
    Maxed,
}

/// `{"id": 1, "itemType": "GACHA_ITEM_AVATAR_S5", "outcome": "Maxed", "items": [{..}]}`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaTokenDropRow {
    pub id: u32,
    pub item_type: GachaItemType,
    /// Absent matches every outcome.
    #[serde(default)]
    pub outcome: Option<TokenOutcome>,
    #[serde(deserialize_with = "item_counts")]
    pub items: Vec<ItemCount>,
}

impl Row for GachaTokenDropRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_banner_row_reads_the_overlay_shape() {
        let json = r#"{ "id": 1001, "gachaType": "GACHA_TYPE_ACTIVITY_AVATAR", "sortId": 1000,
            "costItemId": 223, "costItemNum": 1, "tenCostItemId": 223, "tenCostItemNum": 10,
            "poolId": 1001, "probRuleId": 1, "gachaTimesLimit": 0, "wishMaxProgress": 0,
            "up": [ { "rarity": "GACHA_ITEM_PARENT_S5", "prob": 5000, "items": [10000089] } ],
            "displayUp4": [], "displayUp5": [10000089],
            "guarantees": [ { "id": 1, "kind": "GACHA_GUARANTEE_SPECIFIED_COUNT", "count": 10,
                "rarity": "GACHA_ITEM_PARENT_S4", "reset": "GACHA_GUARANTEE_RESET_NONE" } ],
            "prefabPath": "", "previewPrefabPath": "", "titleTextmap": "",
            "recordUrl": "", "probUrl": "" }"#;

        let row: GachaBannerRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.gacha_type.code(), 301);
        assert_eq!(row.up[0].items, [ItemId(10000089)]);
        assert_eq!(row.guarantees[0].kind, GuaranteeKind::SpecifiedCount);
        assert_eq!(row.guarantees[0].rarity, GachaItemParentType::S4);
        assert_eq!(row.permanent_schedule_id, None);
    }

    #[test]
    fn a_permanent_banner_row_reads_its_schedule_id() {
        let json = r#"{ "id": 22, "gachaType": "GACHA_TYPE_STANDARD", "sortId": 1000,
            "costItemId": 224, "costItemNum": 1, "tenCostItemId": 224, "tenCostItemNum": 10,
            "poolId": 22, "probRuleId": 1, "gachaTimesLimit": 0, "wishMaxProgress": 0,
            "up": [], "displayUp4": [], "displayUp5": [], "guarantees": [],
            "prefabPath": "", "previewPrefabPath": "", "titleTextmap": "",
            "recordUrl": "", "probUrl": "", "permanentScheduleId": 893 }"#;

        let row: GachaBannerRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.permanent_schedule_id, Some(893));
    }

    #[test]
    fn an_unknown_gacha_type_reads_as_unknown() {
        let kind: GachaType = serde_json::from_str("\"GACHA_TYPE_CHRONICLED\"").unwrap();

        assert_eq!(kind, GachaType::Unknown);
        assert_eq!(GachaType::from_code(0), None);
    }

    #[test]
    fn a_banner_row_with_a_window_is_refused() {
        let json = r#"{ "id": 1, "beginTime": "2026-11-16 04:00:00" }"#;

        let error = serde_json::from_str::<GachaBannerRow>(json).unwrap_err();

        assert!(error.to_string().contains("unknown field"), "{error}");
    }

    #[test]
    fn a_prob_rule_reads_its_radiance_table() {
        let json = r#"{ "id": 1,
            "rarities": [ { "key": "GACHA_ITEM_PARENT_S5", "base": 60, "start": 73, "inc": 600 } ],
            "itemTypes": [ { "key": "GACHA_ITEM_AVATAR_S5", "base": 10000, "start": 0, "inc": 0 } ],
            "radiance": { "chanceByStreak": [1000], "source": "Recovered" } }"#;

        let row: GachaProbRuleRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.rarities[0].key, GachaItemParentType::S5);
        assert_eq!(row.item_types[0].key, GachaItemType::AvatarS5);
        assert_eq!(row.radiance.unwrap().chance_by_streak, [1000]);
    }

    #[test]
    fn pool_and_token_rows_read_their_shapes() {
        let pool = r#"{ "poolId": 1001, "itemId": 10000089, "itemType": "GACHA_ITEM_AVATAR_S5",
            "weight": 1 }"#;
        let token = r#"{ "id": 1, "itemType": "GACHA_ITEM_WEAPON_S3",
            "items": [ { "itemId": 222, "count": 15 } ] }"#;

        let pool: GachaPoolRow = serde_json::from_str(pool).unwrap();
        let token: GachaTokenDropRow = serde_json::from_str(token).unwrap();

        assert_eq!(pool.item_type.rarity(), GachaItemParentType::S5);
        assert_eq!(token.outcome, None);
        let stardust = ItemCount {
            item: ItemId(222),
            count: 15,
        };
        assert_eq!(token.items, [stardust]);
    }

    #[test]
    fn codes_match_the_3_4_server() {
        let types: Vec<u32> = GachaType::ALL.iter().map(|kind| kind.code()).collect();
        let items: Vec<u32> = GachaItemType::ALL.iter().map(|kind| kind.code()).collect();

        assert_eq!(types, [100, 200, 201, 202, 300, 301, 302, 400]);
        assert_eq!(items, [11, 12, 13, 21, 22, 23, 31]);
        assert_eq!(GachaItemParentType::S3.code(), 3);
        assert_eq!(
            GachaType::from_code(400),
            Some(GachaType::SpecialActivityAvatar)
        );
    }
}
