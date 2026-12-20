use open_shen_types::{ItemCount, ItemId};
use serde::Deserialize;

use crate::excel::item_counts;
use crate::table::Row;

/// Plus the 7.2 chronicled wish, which has no 3.4 code.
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
    #[serde(rename = "GACHA_TYPE_ACTIVITY_CITY")]
    ActivityCity,
    /// Any other name: the gacha crate drops such a banner with `warn!`.
    #[serde(other)]
    Unknown,
}

impl GachaType {
    pub const ALL: [Self; 9] = [
        Self::Newbie,
        Self::Standard,
        Self::StandardAvatar,
        Self::StandardWeapon,
        Self::Activity,
        Self::ActivityAvatar,
        Self::ActivityWeapon,
        Self::SpecialActivityAvatar,
        Self::ActivityCity,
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
            // The 7.2 client's; feature-gacha pins it to `v72/client_codes.toml`.
            Self::ActivityCity => 500,
            Self::Unknown => 0,
        }
    }

    /// Never returns `Unknown`.
    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }
}

/// The star rarity a roll picks first.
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

/// When a guarantee applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum GuaranteeKind {
    #[serde(rename = "GACHA_GUARANTEE_SPECIFIED_COUNT")]
    SpecifiedCount,
    #[serde(rename = "GACHA_GUARANTEE_LOOP_COUNT")]
    LoopCount,
    #[serde(rename = "GACHA_GUARANTEE_N_COUNT")]
    NCount,
    #[serde(rename = "GACHA_GUARANTEE_LOOP_COUNT_WITH_CHILDS")]
    LoopCountWithChilds,
    #[serde(rename = "GACHA_GUARANTEE_N_COUNT_WITH_CHILDS")]
    NCountWithChilds,
}

/// When a guarantee resets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum GuaranteeReset {
    #[serde(rename = "GACHA_GUARANTEE_RESET_NONE")]
    Never,
    #[serde(rename = "GACHA_GUARANTEE_RESET_ACTIVITY_CHANGE")]
    ScheduleChange,
}

/// `prob` is in thousandths, as the 3.4 database held it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaUpRow {
    #[serde(rename = "itemParentType")]
    pub rarity: GachaItemParentType,
    pub prob: u32,
    #[serde(rename = "itemList")]
    pub items: Vec<ItemId>,
}

/// One parent type of a `GACHA_GUARANTEE_LOOP_COUNT` rule.
///
/// `itemTypes` only for `_WITH_CHILDS`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaRuleWeight {
    #[serde(rename = "itemParentType")]
    pub rarity: GachaItemParentType,
    pub weight: u32,
    #[serde(default)]
    pub item_types: Vec<GachaItemType>,
}

/// A gacha rule row, its string params typed by kind.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaRuleRow {
    /// Pity counters follow it across banners and reruns.
    pub id: u32,
    /// Lowest first: the first rule that fires decides the pull.
    pub priority: u32,
    #[serde(rename = "gachaGuaranteeType")]
    pub kind: GuaranteeKind,
    #[serde(rename = "gachaGuaranteeTimes")]
    pub times: u32,
    /// `SPECIFIED_COUNT`: the pool item it hands out.
    #[serde(default, rename = "gachaGuaranteeItem")]
    pub item: Option<ItemId>,
    /// `N_COUNT` and `N_COUNT_WITH_CHILDS`.
    #[serde(default, rename = "gachaGuaranteeItemParentType")]
    pub rarity: Option<GachaItemParentType>,
    /// `N_COUNT_WITH_CHILDS`: the item types its pull may draw.
    #[serde(default)]
    pub item_types: Vec<GachaItemType>,
    /// `LOOP_COUNT` and `LOOP_COUNT_WITH_CHILDS`.
    #[serde(default)]
    pub parent_type_weights: Vec<GachaRuleWeight>,
    #[serde(rename = "gachaGuaranteeResetType")]
    pub reset: GuaranteeReset,
}

impl Row for GachaRuleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// The newbie costs and limit.
///
/// The first ten-pull may cost less.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaNewbieCost {
    pub single_cost_item_id: ItemId,
    pub single_cost_item_num: u32,
    pub ten_cost_item_id: ItemId,
    pub ten_cost_item_num: u32,
    pub first_ten_cost_item_id: ItemId,
    pub first_ten_cost_item_num: u32,
    pub gacha_times_limit: u32,
}

/// A default window in Unix seconds, overridden by calendar entries with the same id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GachaSchedule {
    pub id: u32,
    pub begin: u32,
    pub end: u32,
}

/// A banner in the resource pack.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaBannerRow {
    pub id: u32,
    pub gacha_type: GachaType,
    #[serde(rename = "gachaSortId")]
    pub sort_id: u32,
    /// A ten-pull costs ten times `costItemNum`.
    pub cost_item_id: ItemId,
    pub cost_item_num: u32,
    #[serde(rename = "gachaPoolId")]
    pub pool_id: u32,
    #[serde(rename = "gachaProbRuleId")]
    pub prob_rule_id: u32,
    #[serde(rename = "gachaUpConfig")]
    pub up: Vec<GachaUpRow>,
    /// `GachaRule` ids.
    #[serde(rename = "gachaRuleConfig")]
    pub rules: Vec<u32>,
    #[serde(rename = "displayUp4ItemList")]
    pub display_up4: Vec<ItemId>,
    #[serde(rename = "gachaPrefabPath")]
    pub prefab_path: String,
    #[serde(rename = "gachaPreviewPrefabPath")]
    pub preview_prefab_path: String,
    pub title_textmap: String,
    /// `{schedule}`, `{type}` and `{banner}` are filled in per banner.
    #[serde(rename = "gachaRecordUrl")]
    pub record_url: String,
    #[serde(rename = "gachaProbUrl")]
    pub prob_url: String,
    /// Set and required on the `GACHA_TYPE_NEWBIE` row only.
    #[serde(default)]
    pub newbie: Option<GachaNewbieCost>,
    /// Set: open for everyone under this schedule id unless a calendar entry on it says otherwise.
    #[serde(default)]
    pub permanent_schedule_id: Option<u32>,
    #[serde(default)]
    pub default_schedule: Option<GachaSchedule>,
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
    /// Percent: the result card flashes when `below(100)` lands under it.
    #[serde(default)]
    pub flash_card_prob: u32,
}

impl Row for GachaPoolRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.pool_id
    }
}

/// The probability rule for one item type.
///
/// The parent row is summed from these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaProbRow {
    #[serde(rename = "gachaItemType")]
    pub item_type: GachaItemType,
    #[serde(rename = "roundTablePriority")]
    pub priority: u32,
    /// Ten-thousandths.
    #[serde(rename = "baseProb")]
    pub base: u32,
    #[serde(rename = "isGuaranteed")]
    pub guaranteed: bool,
    #[serde(rename = "startGuaranteeCount")]
    pub start: u32,
    #[serde(rename = "incGuaranteeProb")]
    pub inc: u32,
}

/// Capturing Radiance: the chance a lost 50/50 turns, by lost 50/50s in a row.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaRadianceRow {
    /// Ten-thousandths: the last entry covers every longer streak.
    pub chance_by_streak: Vec<u32>,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaProbRuleRow {
    #[serde(rename = "gachaProbRuleId")]
    pub id: u32,
    pub item_types: Vec<GachaProbRow>,
    #[serde(default)]
    pub radiance: Option<GachaRadianceRow>,
}

impl Row for GachaProbRuleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `GachaRestrictConfigData`, keyed by gacha type code.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GachaRestrictRow {
    pub gacha_type: u32,
    /// 7.2 scrambles both limits. The other key is 2000 on every 7.2 row too.
    #[serde(rename = "GGFNIEKPCJJ")]
    pub general_limit_count: u32,
}

impl Row for GachaRestrictRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.gacha_type
    }
}

/// The Epitomized Path of one gacha type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaWishRow {
    pub gacha_type: GachaType,
    pub wish_parent_type: GachaItemParentType,
    pub wish_max_progress: u32,
}

impl Row for GachaWishRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.gacha_type.code()
    }
}

/// Which pull a token drop row pays for.
///
/// An avatar is maxed at six constellations or more.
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
    fn a_restrict_row_reads_its_type_and_the_scrambled_general_limit() {
        let row: GachaRestrictRow = serde_json::from_str(
            r#"{"GGFNIEKPCJJ": 2000, "HILHKNLLKLD": 1500, "gachaType": 301,
                "generalDisplayCount": 100}"#,
        )
        .unwrap();

        assert_eq!((row.key(), row.general_limit_count), (301, 2000));
    }

    const BANNER: &str = r#"{ "id": 19, "gachaType": "GACHA_TYPE_ACTIVITY_AVATAR",
        "gachaSortId": 10000, "costItemId": 223, "costItemNum": 1, "gachaPoolId": 19,
        "gachaProbRuleId": 2,
        "gachaUpConfig": [ { "itemParentType": "GACHA_ITEM_PARENT_S5", "prob": 500,
            "itemList": [1022] } ],
        "gachaRuleConfig": [1, 2], "displayUp4ItemList": [1014],
        "gachaPrefabPath": "", "gachaPreviewPrefabPath": "", "titleTextmap": "",
        "gachaRecordUrl": "", "gachaProbUrl": "" }"#;

    #[test]
    fn a_banner_row_reads_the_schedule_config_shape() {
        let row: GachaBannerRow = serde_json::from_str(BANNER).unwrap();

        assert_eq!(row.gacha_type.code(), 301);
        assert_eq!(row.up[0].items, [ItemId(1022)]);
        assert_eq!(row.up[0].prob, 500);
        assert_eq!(row.rules, [1, 2]);
        assert_eq!((row.newbie, row.permanent_schedule_id), (None, None));
    }

    #[test]
    fn a_permanent_newbie_row_reads_its_costs_and_schedule_id() {
        let json = BANNER.replace(
            r#""gachaProbUrl": """#,
            r#""gachaProbUrl": "", "permanentScheduleId": 803, "newbie": {
                "singleCostItemId": 224, "singleCostItemNum": 1, "tenCostItemId": 224,
                "tenCostItemNum": 8, "firstTenCostItemId": 224, "firstTenCostItemNum": 8,
                "gachaTimesLimit": 20 }"#,
        );

        let row: GachaBannerRow = serde_json::from_str(&json).unwrap();

        assert_eq!(row.permanent_schedule_id, Some(803));

        let newbie = row.newbie.unwrap();
        assert_eq!(
            (newbie.first_ten_cost_item_num, newbie.gacha_times_limit),
            (8, 20)
        );
    }

    #[test]
    fn a_banner_row_of_the_2_6_shape_is_refused() {
        let json = r#"{ "id": 1, "sortId": 1000, "tenCostItemNum": 10 }"#;

        let error = serde_json::from_str::<GachaBannerRow>(json).unwrap_err();

        assert!(error.to_string().contains("unknown field"), "{error}");
    }

    #[test]
    fn an_unknown_gacha_type_reads_as_unknown() {
        let kind: GachaType = serde_json::from_str("\"GACHA_TYPE_CHRONICLED\"").unwrap();

        assert_eq!(kind, GachaType::Unknown);
        assert_eq!(GachaType::from_code(0), None);
    }

    #[test]
    fn the_chronicled_wish_reads_its_7_2_name_and_code() {
        let kind: GachaType = serde_json::from_str("\"GACHA_TYPE_ACTIVITY_CITY\"").unwrap();

        assert_eq!(kind, GachaType::ActivityCity);
        assert_eq!(kind.code(), 500);
        assert_eq!(GachaType::from_code(500), Some(kind));
    }

    #[test]
    fn a_prob_rule_reads_its_item_type_rows_and_radiance_table() {
        let json = r#"{ "gachaProbRuleId": 1,
            "itemTypes": [ { "gachaItemType": "GACHA_ITEM_AVATAR_S5", "roundTablePriority": 1,
                "baseProb": 60, "isGuaranteed": true, "startGuaranteeCount": 0,
                "incGuaranteeProb": 0 } ],
            "radiance": { "chanceByStreak": [1000], "source": "Recovered" } }"#;

        let row: GachaProbRuleRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.item_types[0].item_type, GachaItemType::AvatarS5);
        assert!(row.item_types[0].guaranteed);
        assert_eq!(row.radiance.unwrap().chance_by_streak, [1000]);
    }

    #[test]
    fn rule_rows_read_each_kind_of_param() {
        let specified = r#"{ "id": 1, "priority": 1,
            "gachaGuaranteeType": "GACHA_GUARANTEE_SPECIFIED_COUNT", "gachaGuaranteeTimes": 10,
            "gachaGuaranteeItem": 1034, "gachaGuaranteeResetType": "GACHA_GUARANTEE_RESET_NONE" }"#;
        let looped = r#"{ "id": 2, "priority": 2,
            "gachaGuaranteeType": "GACHA_GUARANTEE_LOOP_COUNT_WITH_CHILDS",
            "gachaGuaranteeTimes": 10,
            "parentTypeWeights": [ { "itemParentType": "GACHA_ITEM_PARENT_S4", "weight": 9940,
                "itemTypes": ["GACHA_ITEM_AVATAR_S4"] } ],
            "gachaGuaranteeResetType": "GACHA_GUARANTEE_RESET_ACTIVITY_CHANGE" }"#;

        let specified: GachaRuleRow = serde_json::from_str(specified).unwrap();
        let looped: GachaRuleRow = serde_json::from_str(looped).unwrap();

        assert_eq!(specified.item, Some(ItemId(1034)));
        assert_eq!(looped.kind, GuaranteeKind::LoopCountWithChilds);
        assert_eq!(looped.parent_type_weights[0].weight, 9940);
        assert_eq!(looped.reset, GuaranteeReset::ScheduleChange);
    }

    #[test]
    fn a_wish_row_is_keyed_by_its_gacha_type_code() {
        let json = r#"{ "gachaType": "GACHA_TYPE_ACTIVITY_WEAPON",
            "wishParentType": "GACHA_ITEM_PARENT_S5", "wishMaxProgress": 1 }"#;

        let row: GachaWishRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), 302);
    }

    #[test]
    fn pool_and_token_rows_read_their_shapes() {
        let pool = r#"{ "poolId": 1001, "itemId": 1089, "itemType": "GACHA_ITEM_AVATAR_S5",
            "weight": 1 }"#;
        let token = r#"{ "id": 1, "itemType": "GACHA_ITEM_WEAPON_S3",
            "items": [ { "itemId": 222, "count": 15 } ] }"#;

        let pool: GachaPoolRow = serde_json::from_str(pool).unwrap();
        let token: GachaTokenDropRow = serde_json::from_str(token).unwrap();

        assert_eq!(pool.item_type.rarity(), GachaItemParentType::S5);
        assert_eq!(pool.flash_card_prob, 0);
        assert_eq!(token.outcome, None);

        let stardust = ItemCount { item: ItemId(222), count: 15 };
        assert_eq!(token.items, [stardust]);
    }

    #[test]
    fn codes_match_the_3_4_server() {
        let types: Vec<u32> = GachaType::ALL.iter().map(|kind| kind.code()).collect();
        let items: Vec<u32> = GachaItemType::ALL.iter().map(|kind| kind.code()).collect();

        assert_eq!(types[..8], [100, 200, 201, 202, 300, 301, 302, 400]);
        assert_eq!(items, [11, 12, 13, 21, 22, 23, 31]);
        assert_eq!(GachaItemParentType::S3.code(), 3);
        assert_eq!(
            GachaType::from_code(400),
            Some(GachaType::SpecialActivityAvatar)
        );
    }
}
