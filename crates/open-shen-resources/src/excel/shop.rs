use std::collections::BTreeSet;

use open_shen_types::{ItemCount, ItemId, RewardId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use tracing::warn;

use super::item_counts;
use super::tower::LocalTime;
use super::watcher::TriggerConfig;
use crate::error::PackError;
use crate::json::{Presence, read_rows};
use crate::pack::PackDir;
use crate::server::reward_plan::{RewardPlan, attach_reward_plans};
use crate::table::{MultiTable, Row, Table};

const SHOP_EXCEL: &str = "ExcelBinOutput/ShopExcelConfigData.json";
const SHOP_GOODS_EXCEL: &str = "ExcelBinOutput/ShopGoodsExcelConfigData.json";
const SHOPMALL_ENTRANCE_EXCEL: &str = "ExcelBinOutput/ShopmallEntranceExcelConfigData.json";
const SHOPMALL_RECOMMEND_EXCEL: &str = "ExcelBinOutput/ShopmallRecommendConfigData.json";
const SHOP_ROTATE_EXCEL: &str = "ExcelBinOutput/ShopRotateExcelConfigData.json";
const SHOP_SPECIAL_KEYS_EXCEL: &str = "ExcelBinOutput/ShopSpecialKeysDataExcelConfigData.json";
const BATTLE_PASS_SCHEDULE_EXCEL: &str = "ExcelBinOutput/BattlePassScheduleExcelConfigData.json";
const BATTLE_PASS_LEVEL_EXCEL: &str = "ExcelBinOutput/BattlePassLevelExcelConfigData.json";
const BATTLE_PASS_MISSION_EXCEL: &str = "ExcelBinOutput/BattlePassMissionExcelConfigData.json";
const BATTLE_PASS_REWARD_EXCEL: &str = "ExcelBinOutput/BattlePassRewardExcelConfigData.json";
const PRODUCT_ID_EXCEL: &str = "ExcelBinOutput/ProductIdConfigData.json";
const PRODUCT_MCOIN_EXCEL: &str = "ExcelBinOutput/ProductMcoinDetailConfigData.json";
const PRODUCT_CARD_EXCEL: &str = "ExcelBinOutput/ProductCardDetailConfigData.json";
const PRODUCT_PLAY_EXCEL: &str = "ExcelBinOutput/ProductPlayDetailConfigData.json";
const ACTIVITY_SHOP_OVERALL_EXCEL: &str = "ExcelBinOutput/ActivityShopOverallExcelConfigData.json";
const ACTIVITY_SHOP_SHEET_EXCEL: &str = "ExcelBinOutput/ActivityShopSheetExcelConfigData.json";
const REWARD_PLAN_OVERLAY: &str = "Server/BattlePassRewardPlan.json";

/// `ShopType` codes by excel name, each as the 7.2 client's enum has it.
const SHOP_TYPES: [(&str, u32); 207] = [
    ("SHOP_TYPE_RECOMMEND", 900),
    ("SHOP_TYPE_HCOIN", 901),
    ("SHOP_TYPE_PACKAGE", 902),
    ("SHOP_TYPE_MCOIN", 903),
    ("SHOP_TYPE_PAIMON", 1001),
    ("SHOP_TYPE_CITY", 1002),
    ("SHOP_TYPE_BLACKSMITH", 1003),
    ("SHOP_TYPE_GROCERY", 1004),
    ("SHOP_TYPE_FOOD", 1005),
    ("SHOP_TYPE_SEA_LAMP", 1006),
    ("SHOP_TYPE_VIRTUAL_SHOP", 1007),
    ("SHOP_TYPE_LIYUE_GROCERY", 1008),
    ("SHOP_TYPE_LIYUE_SOUVENIR", 1009),
    ("SHOP_TYPE_LIYUE_RESTAURANT", 1010),
    ("SHOP_TYPE_NPC_Flora", 1011),
    ("SHOP_TYPE_NPC_Charles", 1012),
    ("SHOP_TYPE_NPC_Shiliu", 1013),
    ("SHOP_TYPE_NPC_Schulz", 1014),
    ("SHOP_TYPE_NPC_Brook", 1015),
    ("SHOP_TYPE_NPC_Hopkins", 1016),
    ("SHOP_TYPE_NPC_Draff", 1017),
    ("SHOP_TYPE_NPC_Chloris", 1018),
    ("SHOP_TYPE_NPC_Licai", 1019),
    ("SHOP_TYPE_NPC_Yueshu", 1020),
    ("SHOP_TYPE_NPC_Gui", 1021),
    ("SHOP_TYPE_NPC_Gao", 1022),
    ("SHOP_TYPE_NPC_Sun", 1023),
    ("SHOP_TYPE_NPC_Qiming", 1024),
    ("SHOP_TYPE_NPC_Zhangshun", 1025),
    ("SHOP_TYPE_NPC_Chen", 1026),
    ("SHOP_TYPE_NPC_ErNiang", 1027),
    ("SHOP_TYPE_NPC_Shitou", 1028),
    ("SHOP_TYPE_NPC_Jifang", 1029),
    ("SHOP_TYPE_NPC_Zhu", 1030),
    ("SHOP_TYPE_NPC_Bai", 1031),
    ("SHOP_TYPE_NPC_Kai", 1032),
    ("SHOP_TYPE_NPC_Linglang", 1033),
    ("SHOP_TYPE_NPC_VerrGoldet", 1034),
    ("SHOP_TYPE_NPC_Zhou", 1035),
    ("SHOP_TYPE_TASK_Ekaterina", 1036),
    ("SHOP_TYPE_ACTIVITY_ASTER", 1037),
    ("SHOP_TYPE_TASK_Tartaglia", 1038),
    ("SHOP_TYPE_NPC_Harris", 1039),
    ("SHOP_TYPE_ACTIVITY_DRAGON_SPINE", 1040),
    ("SHOP_TYPE_ACTIVITY_TREASURE_MAP", 1041),
    ("SHOP_TYPE_NPC_Yinian", 1042),
    ("SHOP_TYPE_ACTIVITY_SEA_LAMP", 1043),
    ("SHOP_TYPE_ACTIVITY_FLEUR_FAIR", 1044),
    ("SHOP_TYPE_NPC_Changshun", 1045),
    ("SHOP_TYPE_NPC_Bolai", 1046),
    ("SHOP_TYPE_NPC_Ashanpo", 1047),
    ("SHOP_TYPE_HOME", 1048),
    ("SHOP_TYPE_HOME_LIMIT", 1049),
    ("SHOP_TYPE_NPC_MasterLu", 1050),
    ("SHOP_TYPE_NPC_Goth", 1051),
    ("SHOP_TYPE_COSTUME", 1052),
    ("SHOP_TYPE_NPC_Obata", 1053),
    ("SHOP_TYPE_NPC_Qiuyue", 1054),
    ("SHOP_TYPE_NPC_Ryouko", 1055),
    ("SHOP_TYPE_INAZUMA_GROCERY", 1056),
    ("SHOP_TYPE_INAZUMA_SOUVENIR", 1057),
    ("SHOP_TYPE_INAZUMA_RESTAURANT", 1058),
    ("SHOP_TYPE_NPC_Kuroda", 1059),
    ("SHOP_TYPE_NPC_KiminamiAnna", 1060),
    ("SHOP_TYPE_NPC_Tomoki", 1061),
    ("SHOP_TYPE_NPC_Karpillia", 1062),
    ("SHOP_TYPE_BLACKSMITH_INAZUMA", 1063),
    ("SHOP_TYPE_FISH", 1064),
    ("SHOP_TYPE_FISH_LIYUE", 1065),
    ("SHOP_TYPE_FISH_INAZUMA", 1066),
    ("SHOP_TYPE_NPC_Kiyoko", 1067),
    ("SHOP_TYPE_EXPIRED_WIDGET_MENGDE", 1068),
    ("SHOP_TYPE_CAPTURE_ANIMAL_SHOP", 1069),
    ("SHOP_TYPE_NPC_YamashiroKenta", 1070),
    ("SHOP_TYPE_FISH_SUMERU", 1071),
    ("SHOP_TYPE_NPC_Pam", 1072),
    ("SHOP_TYPE_NPC_Lambad", 1073),
    ("SHOP_TYPE_NPC_Hamawi", 1074),
    ("SHOP_TYPE_NPC_Khalid", 1075),
    ("SHOP_TYPE_NPC_Ahangar", 1076),
    ("SHOP_TYPE_NPC_Afshin", 1077),
    ("SHOP_TYPE_NPC_Jut", 1078),
    ("SHOP_TYPE_NPC_Butrus", 1079),
    ("SHOP_TYPE_NPC_Jahangir", 1080),
    ("SHOP_TYPE_NPC_Qiuwei", 1081),
    ("SHOP_TYPE_NPC_Babak", 1082),
    ("SHOP_TYPE_NPC_Rama", 1083),
    ("SHOP_TYPE_NPC_Ashpazi", 1084),
    ("SHOP_TYPE_NPC_Aramani", 1085),
    ("SHOP_TYPE_NPC_Aravinay", 1086),
    ("SHOP_TYPE_NPC_Enteka", 1087),
    ("SHOP_TYPE_NPC_Azalai", 1088),
    ("SHOP_TYPE_EXPIRED_WIDGET_INAZUMA", 1089),
    ("SHOP_TYPE_FISH_FONTAINE", 1090),
    ("SHOP_TYPE_NPC_Establet", 1091),
    ("SHOP_TYPE_NPC_Mequignon", 1092),
    ("SHOP_TYPE_NPC_Boucicaut", 1093),
    ("SHOP_TYPE_NPC_Sanguinetti", 1094),
    ("SHOP_TYPE_NPC_Hubel", 1095),
    ("SHOP_TYPE_NPC_Eugene", 1096),
    ("SHOP_TYPE_NPC_Louis", 1097),
    ("SHOP_TYPE_NPC_Crassa", 1098),
    ("SHOP_TYPE_NPC_Xana", 1099),
    ("SHOP_TYPE_NPC_Arouet", 1100),
    ("SHOP_TYPE_NPC_Hinterman", 1101),
    ("SHOP_TYPE_NPC_Alvard_01", 1102),
    ("SHOP_TYPE_NPC_Alvard_02", 1103),
    ("SHOP_TYPE_NPC_Wolsey", 1104),
    ("SHOP_TYPE_NPC_Pitot", 1105),
    ("SHOP_TYPE_NPC_Fonta_make_meka", 1106),
    ("SHOP_TYPE_NPC_Pahsiv_01", 1107),
    ("SHOP_TYPE_NPC_Pahsiv_02", 1108),
    ("SHOP_TYPE_NPC_Lianfang", 1109),
    ("SHOP_TYPE_NPC_Fengtai", 1110),
    ("SHOP_TYPE_NPC_Zhenyuan", 1111),
    ("SHOP_TYPE_NPC_Siyah", 1112),
    ("SHOP_TYPE_NPC_Chanca", 1113),
    ("SHOP_TYPE_NPC_Alom", 1114),
    ("SHOP_TYPE_NPC_Echuah", 1115),
    ("SHOP_TYPE_NPC_Cipac", 1116),
    ("SHOP_TYPE_NPC_Bounama", 1117),
    ("SHOP_TYPE_NPC_Cintli", 1118),
    ("SHOP_TYPE_NPC_Imix", 1119),
    ("SHOP_TYPE_NPC_Amazolli", 1120),
    ("SHOP_TYPE_NPC_Oroluk", 1121),
    ("SHOP_TYPE_FISH_NATLAN", 1122),
    ("SHOP_TYPE_NPC_Anchieta", 1123),
    ("SHOP_TYPE_EXPIRED_WIDGET_FONTAIN", 1124),
    ("SHOP_TYPE_NPC_Macuahuitl", 1125),
    ("SHOP_TYPE_NPC_Teuciztli", 1126),
    ("SHOP_TYPE_NPC_Fournier", 1127),
    ("SHOP_TYPE_NPC_Motolinia", 1128),
    ("SHOP_TYPE_FISH_NODKRAI", 1129),
    ("SHOP_TYPE_NPC_Katya", 1130),
    ("SHOP_TYPE_NPC_Lyulka", 1131),
    ("SHOP_TYPE_NPC_Reko", 1132),
    ("SHOP_TYPE_NPC_Limppu", 1133),
    ("SHOP_TYPE_NPC_CaiRuo", 1134),
    ("SHOP_TYPE_NPC_Thabit", 1135),
    ("SHOP_TYPE_NPC_Richeza", 1136),
    ("SHOP_TYPE_NPC_Hedvika", 1137),
    ("SHOP_TYPE_NPC_Demyan", 1138),
    ("SHOP_TYPE_NPC_Tarno", 1139),
    ("SHOP_TYPE_NPC_Punchkickduck", 1140),
    ("SHOP_TYPE_NPC_Nataba", 1141),
    ("SHOP_TYPE_NPC_Kofitse", 1142),
    ("SHOP_TYPE_NPC_Kuzmich01", 1143),
    ("SHOP_TYPE_NPC_Kuzmich02", 1144),
    ("SHOP_TYPE_NPC_Kuzmich03", 1145),
    ("SHOP_TYPE_NPC_Josephus", 1146),
    ("SHOP_TYPE_NPC_Frith", 1147),
    ("SHOP_TYPE_NPC_Benthem", 1148),
    ("SHOP_TYPE_NPC_SNOW_FAIRY", 1149),
    ("SHOP_TYPE_NPC_Kuzmichev", 1150),
    ("SHOP_TYPE_NPC_Buturlina", 1151),
    ("SHOP_TYPE_NPC_Zyryanov", 1152),
    ("SHOP_TYPE_NPC_Grigory", 1153),
    ("SHOP_TYPE_NPC_Moes", 1154),
    ("SHOP_TYPE_NPC_Blyushko", 1155),
    ("SHOP_TYPE_NPC_Zherebtsov", 1156),
    ("SHOP_TYPE_NPC_Yaroslav", 1157),
    ("SHOP_TYPE_NPC_Knyazev", 1158),
    ("SHOP_TYPE_NPC_Zheleznov", 1159),
    ("SHOP_TYPE_NPC_Tolstaya", 1160),
    ("SHOP_TYPE_NPC_Sapieha", 1161),
    ("SHOP_TYPE_NPC_Kranov", 1162),
    ("SHOP_TYPE_NPC_Prazhna", 1163),
    ("SHOP_TYPE_NPC_Vlasta", 1164),
    ("SHOP_TYPE_NPC_Parnov", 1165),
    ("SHOP_TYPE_NPC_Neklan", 1166),
    ("SHOP_TYPE_GCG_CARD", 2000),
    ("SHOP_TYPE_GCG_CARD_FACE", 2001),
    ("SHOP_TYPE_GCG_APPEARANCE", 2002),
    ("SHOP_TYPE_GCG_EXCHANGE", 2003),
    ("SHOP_TYPE_NPC_WOLF_POSE", 2100),
    ("SHOP_TYPE_NPC_WOLF_BOOK", 2101),
    ("SHOP_TYPE_MUSIC_GAME_BOOK", 2200),
    ("SHOP_TYPE_ACTIVITY_CHANNELLER_SLAB", 15001),
    ("SHOP_TYPE_ACTIVITY_SUMMER_TIME", 16001),
    ("SHOP_TYPE_ACTIVITY_BOUNCE_CONJURING", 16002),
    ("SHOP_TYPE_ACTIVITY_BLITZ_RUSH", 20001),
    ("SHOP_TYPE_ACTIVITY_CHESS", 20002),
    ("SHOP_TYPE_ACTIVITY_ROGUELIKE_DUNGEON", 20003),
    ("SHOP_TYPE_ACTIVITY_WINTER_CAMP", 20004),
    ("SHOP_TYPE_ACTIVITY_LANTERN_RITE", 20005),
    ("SHOP_TYPE_ACTIVITY_ROGUE_DIARY", 27001),
    ("SHOP_TYPE_ACTIVITY_SUMMER_TIME_V2", 28001),
    ("SHOP_TYPE_ACTIVITY_GRAVEN_INNOCENCE", 30001),
    ("SHOP_TYPE_ACTIVITY_TREASURE_SEELIE", 30002),
    ("SHOP_TYPE_ACTIVITY_VINTAGE_ANGEL_S_SHARE", 31001),
    ("SHOP_TYPE_ACTIVITY_FUNGUS_FIGHTER", 32001),
    ("SHOP_TYPE_ACTIVITY_EFFIGY_V2", 32002),
    ("SHOP_TYPE_ACTIVITY_BRICK_BREAKER", 33001),
    ("SHOP_TYPE_ACTIVITY_FLEURFAIR_V2", 35001),
    ("SHOP_TYPE_ACTIVITY_JOURNEY", 37001),
    ("SHOP_TYPE_ACTIVITY_TOY_BATTLE", 40001),
    ("SHOP_TYPE_ACTIVITY_TREASURE_HUNT_V4", 43001),
    ("SHOP_TYPE_ACTIVITY_FILMFEST", 43002),
    ("SHOP_TYPE_ACTIVITY_ALCHEMY_SIM", 45001),
    ("SHOP_TYPE_ACTIVITY_GREAT_FESTIVAL_V2_NPC", 46001),
    ("SHOP_TYPE_ACTIVITY_LANTERN_RITE_V6", 63001),
    ("SHOP_TYPE_BEYOND_MCOIN", 100000),
    ("SHOP_TYPE_BEYOND_COSTUME", 101000),
    ("SHOP_TYPE_BEYOND_FACE_PART", 102000),
    ("SHOP_TYPE_BEYOND_EXCHANGE", 103000),
    ("SHOP_TYPE_BEYOND_RECOMMEND", 104000),
    ("SHOP_TYPE_BEYOND_RERUN", 105000),
];

/// The `OPEN_STATE_*` names `ShopExcelConfigData` uses, with their codes.
const SHOP_OPEN_STATES: [(&str, u32); 16] = [
    ("OPEN_STATE_SHOP_TYPE_RECOMMANDED", 901),
    ("OPEN_STATE_SHOP_TYPE_GENESISCRYSTAL", 902),
    ("OPEN_STATE_SHOP_TYPE_GIFTPACKAGE", 903),
    ("OPEN_STATE_SHOP_TYPE_PAIMON", 1001),
    ("OPEN_STATE_SHOP_TYPE_CITY", 1002),
    ("OPEN_STATE_SHOP_TYPE_BLACKSMITH", 1003),
    ("OPEN_STATE_SHOP_TYPE_GROCERY", 1004),
    ("OPEN_STATE_SHOP_TYPE_FOOD", 1005),
    ("OPEN_STATE_SHOP_TYPE_SEA_LAMP", 1006),
    ("OPEN_STATE_SHOP_TYPE_VIRTUAL_SHOP", 1007),
    ("OPEN_STATE_SHOP_TYPE_LIYUE_GROCERY", 1008),
    ("OPEN_STATE_SHOP_TYPE_LIYUE_SOUVENIR", 1009),
    ("OPEN_STATE_SHOP_TYPE_LIYUE_RESTAURANT", 1010),
    ("OPEN_STATE_SHOP_TYPE_INAZUMA_SOUVENIR", 1011),
    ("OPEN_STATE_SHOP_TYPE_NPC_TOMOKI", 1012),
    ("OPEN_STATE_HOME", 1500),
];

/// `SHOP_REFRESH_*`.
///
/// An absent column is `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ShopRefreshType {
    #[default]
    #[serde(rename = "SHOP_REFRESH_NONE")]
    None,
    #[serde(rename = "SHOP_REFRESH_DAILY")]
    Daily,
    #[serde(rename = "SHOP_REFRESH_WEEKLY")]
    Weekly,
    #[serde(rename = "SHOP_REFRESH_MONTHLY")]
    Monthly,
    #[serde(other)]
    Unknown,
}

/// The preconditions the shop evaluates itself.
///
/// Every other one reads another feature's state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ShopPrecondition {
    #[default]
    #[serde(rename = "SHOP_PRECONDITION_NONE")]
    None,
    #[serde(rename = "SHOP_PRECONDITION_QUEST_FINISH")]
    QuestFinish,
    #[serde(rename = "SHOP_PRECONDITION_QUEST_FINISH_ALL")]
    QuestFinishAll,
    #[serde(rename = "SHOP_PRECONDITION_QUEST_FINISH_ANY")]
    QuestFinishAny,
    /// The trust rank at least the param, which a realm depot read installs.
    #[serde(rename = "SHOP_PRECONDITION_HOME_LEVEL")]
    HomeLevel,
    /// The Invokation level at least slot 0 of the list.
    #[serde(rename = "SHOP_PRECONDITION_GCG_LEVEL")]
    GcgLevel,
    /// The region in slot 0 of the list done in the treasure hunt V4 activity. 7.2 misspells it.
    #[serde(rename = "SHOP_PRECONDITION_DONE_TEASURE_HUNT_V4_REGION")]
    DoneTreasureHuntV4Region,
    /// The goods in slot 0 of the list bought up to its limit, or once when unlimited.
    #[serde(rename = "SHOP_PRECONDITION_SPECIFY")]
    Specify,
    /// Every other goods of the shop outside a sheet bought out, as `Specify`.
    #[serde(rename = "SHOP_PRECONDITION_REST")]
    Rest,
    /// Every other goods of the sheet bought out, as `Specify`.
    #[serde(rename = "SHOP_PRECONDITION_SHEET_REST")]
    SheetRest,
    #[serde(other)]
    Other,
}

/// `limit_num` replaces a lower buy limit once its cond holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LimitStrategy {
    pub limit_cond_type: ShopPrecondition,
    pub limit_cond_param: u32,
    /// 7.2 scrambles the key. It is the strategy's only unknown one, as 3.4 has no 1048 rows.
    #[serde(alias = "PNPPNFOPPIJ")]
    pub limit_num: u32,
}

/// `ShopExcelConfigData`, keyed by shop type code.
///
/// A name without a known code is dropped.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShopRow {
    pub shop_id: u32,
    #[serde(deserialize_with = "shop_type_code")]
    pub shop_type: u32,
    /// 0 when the row names none, or a name this build has no code for.
    #[serde(rename = "openStateType", deserialize_with = "open_state_code")]
    pub open_state: u32,
    pub refresh_type: ShopRefreshType,
    pub refresh_param: u32,
    pub city_id: u32,
    /// The city's reputation level from which `scoin_discount_rate` applies. 0 is never.
    pub city_discount_level: u32,
    /// Percent of the Mora price charged: 0 or past 99 charges it whole.
    pub scoin_discount_rate: u32,
}

impl Row for ShopRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.shop_type
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShopGoodsRow {
    pub goods_id: u32,
    pub shop_type: u32,
    pub item_id: ItemId,
    pub item_count: u32,
    #[serde(deserialize_with = "item_counts")]
    pub cost_items: Vec<ItemCount>,
    pub cost_scoin: u32,
    pub cost_hcoin: u32,
    pub cost_mcoin: u32,
    /// 0 is unlimited.
    pub buy_limit: u32,
    /// `None` when the row has no time: unbounded on that side.
    #[serde(deserialize_with = "optional_time")]
    pub begin_time: Option<LocalTime>,
    #[serde(deserialize_with = "optional_time")]
    pub end_time: Option<LocalTime>,
    pub min_show_level: u32,
    pub min_player_level: u32,
    pub max_player_level: u32,
    pub precondition: ShopPrecondition,
    /// The trust rank of `HomeLevel`.
    pub precondition_param: u32,
    /// Slot 0 holds the quest ids, `"1200608,7218505"`.
    pub precondition_param_list: Vec<String>,
    pub refresh_type: ShopRefreshType,
    pub refresh_param: u32,
    /// 0 is not rotating.
    pub rotate_id: u32,
    pub secondary_sheet_id: u32,
    /// Read only for the realm depot.
    pub limit_strategy_list: Vec<LimitStrategy>,
    /// Goods of one group close together once one is bought. 0 is none.
    pub choose_one_group_id: u32,
}

impl Row for ShopGoodsRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.goods_id
    }
}

/// A tab of the mall, keyed by its shop type code.
///
/// Ids repeat across the two malls.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShopmallEntranceRow {
    #[serde(deserialize_with = "shop_type_code")]
    pub shop_type: u32,
}

impl Row for ShopmallEntranceRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.shop_type
    }
}

/// `SHOPMALL_RECOMMEND_COND_*`.
///
/// `None` is the list's empty padding and holds, `Unknown` never does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RecommendCondType {
    #[default]
    None,
    #[serde(rename = "SHOPMALL_RECOMMEND_COND_PLAYER_LEVEL_GE")]
    PlayerLevelGe,
    #[serde(rename = "SHOPMALL_RECOMMEND_COND_TIME_BEGIN")]
    TimeBegin,
    #[serde(rename = "SHOPMALL_RECOMMEND_COND_TIME_END")]
    TimeEnd,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RecommendCond {
    #[serde(rename = "type")]
    pub cond_type: RecommendCondType,
    /// 3.4's `param1Str`, a level or unix seconds. 7.2 scrambles the key.
    #[serde(rename = "param1Str", alias = "LEEOGLHOKII")]
    pub param: String,
}

/// A row of the mall's recommend tab, shop type 900: goods and products shown while its conds hold.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShopmallRecommendRow {
    pub id: u32,
    pub cond_vec: Vec<RecommendCond>,
    pub goods_id_vec: Vec<u32>,
    /// Product config ids, as `ProductIdRow::config_id`.
    pub config_id_vec: Vec<u32>,
}

impl Row for ShopmallRecommendRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One item of a rotating goods row's list, keyed by `rotate_id`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShopRotateRow {
    pub rotate_id: u32,
    pub item_id: ItemId,
    pub rotate_order: u32,
}

impl Row for ShopRotateRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.rotate_id
    }
}

/// The most one buy of a goods may take, which the client's count picker stops at.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShopSpecialKeysRow {
    pub goods_id: u32,
    /// 7.2 scrambles the key. 3.4's rows match it by value.
    #[serde(alias = "MLLJAOFLIBO")]
    pub single_limit: u32,
}

impl Row for ShopSpecialKeysRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.goods_id
    }
}

/// An activity shop's sheets for one activity schedule, keyed by the schedule id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityShopOverallRow {
    pub schedule_id: u32,
    #[serde(deserialize_with = "shop_type_code")]
    pub shop_type: u32,
    pub sheet_list: Vec<u32>,
}

impl Row for ActivityShopOverallRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

/// `ACTIVITY_SHOP_SHEET_COND_*`.
///
/// `None` is the list's empty padding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ActivityShopSheetCondType {
    #[default]
    None,
    #[serde(rename = "ACTIVITY_SHOP_SHEET_COND_TIME_EQUAL_GREATER")]
    TimeEqualGreater,
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ActivityShopSheetCond {
    #[serde(rename = "type")]
    pub cond_type: ActivityShopSheetCondType,
    pub param: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityShopSheetRow {
    pub id: u32,
    pub cond: Vec<ActivityShopSheetCond>,
    pub is_ahead_preview: bool,
}

impl Row for ActivityShopSheetRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

impl ActivityShopSheetRow {
    /// Day 1, or the last time cond's first param.
    pub fn open_day(&self) -> u32 {
        let timed = self.cond.iter().rev().find(|cond| {
            cond.cond_type == ActivityShopSheetCondType::TimeEqualGreater && !cond.param.is_empty()
        });
        timed.map_or(1, |cond| cond.param[0])
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BattlePassScheduleRow {
    pub id: u32,
    /// `None` for the client's 1998 placeholder, which has no time of day.
    #[serde(rename = "beginDateStr", deserialize_with = "real_time")]
    pub begin: Option<LocalTime>,
    #[serde(rename = "endDateStr", deserialize_with = "real_time")]
    pub end: Option<LocalTime>,
    pub buy_level_cost_coin_num: u32,
    /// Day counts of the schedule's cycles, from the Monday of its begin week.
    pub cycle_list: Vec<u32>,
    pub level_reward_index_id: u32,
    pub mail_config_id: u32,
    /// Days after the season begin that the reminder mail goes out.
    pub mail_day_count: u32,
    /// Daily, cycle and cross mission points a cycle may add. 7.2's two scrambled keys agree.
    #[serde(alias = "KJCEFNKLGBO")]
    pub cycle_point_upper_limit: u32,
    /// The Gnostic Chorus reward, which the extra and upgrade products grant.
    pub extra_paid_reward_id: RewardId,
    /// Points the extra and upgrade products add. 7.2's other scrambled key, 10000 on every row.
    #[serde(alias = "KMGNKDNHNOM")]
    pub extra_paid_add_point: u32,
    /// Server-only 3.4 column seeded into the pack, the mail a full bag gets the Chorus by.
    pub over_limit_mail_id: u32,
    /// Server-only, from `Server/BattlePassRewardPlan.json`. None without a row there.
    #[serde(skip)]
    pub reward_plan: Option<RewardPlan>,
}

impl Row for BattlePassScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Keyed by level.
///
/// The level 0 row is real and names the points to reach level 1.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BattlePassLevelRow {
    pub level: u32,
    pub level_up_need_point: u32,
    /// The reward plan band holding this level (7.2: 1 is levels 1 to 10). 0 on the level 0 row.
    #[serde(rename = "DFNKAOGBKEB")]
    pub band: u32,
}

impl Row for BattlePassLevelRow {
    type Key = u32;
    const ZERO_KEY_VALID: bool = true;

    fn key(&self) -> u32 {
        self.level
    }
}

/// `BATTLE_PASS_MISSION_REFRESH_*`.
///
/// An absent column is the default, `Daily`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum BattlePassMissionRefresh {
    #[default]
    #[serde(rename = "BATTLE_PASS_MISSION_REFRESH_DAILY")]
    Daily,
    #[serde(rename = "BATTLE_PASS_MISSION_REFRESH_CYCLE")]
    Cycle,
    #[serde(rename = "BATTLE_PASS_MISSION_REFRESH_SCHEDULE")]
    Schedule,
    #[serde(rename = "BATTLE_PASS_MISSION_REFRESH_CYCLE_CROSS_SCHEDULE")]
    CycleCrossSchedule,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BattlePassMissionRow {
    pub id: u32,
    pub add_point: u32,
    pub progress: u32,
    pub trigger_config: TriggerConfig,
    pub refresh_type: BattlePassMissionRefresh,
    /// 0 belongs to every schedule.
    pub schedule_id: u32,
    pub is_disuse: bool,
    pub is_force: bool,
}

impl Row for BattlePassMissionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// 3.4 names.
///
/// 7.2 scrambles all but `level`, which the aliases below read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BattlePassRewardRow {
    /// The 7.2 binout scrambles these three keys, matched by value.
    #[serde(alias = "GKOBCLIJOGM")]
    pub index_id: u32,
    pub level: u32,
    #[serde(alias = "JEEPPKEEOOK")]
    pub free_reward_id_list: Vec<RewardId>,
    #[serde(alias = "NEILENHEHNH")]
    pub paid_reward_id_list: Vec<RewardId>,
}

impl Row for BattlePassRewardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level
    }
}

/// One platform's product id.
///
/// A config id has a row per platform.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProductIdRow {
    pub config_id: u32,
    pub product_id: String,
    pub is_internal: bool,
}

impl Row for ProductIdRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.config_id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProductMcoinRow {
    pub config_id: u32,
    pub price_tier: String,
    /// 7.2 scrambles this and `mcoin_first`. The two keys agree on every row, so either fits.
    #[serde(alias = "JOFJIBOPADH")]
    pub mcoin_num: u32,
    #[serde(alias = "LLGFGIFNACC")]
    pub mcoin_first: u32,
    pub mcoin_non_first: u32,
}

impl Row for ProductMcoinRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.config_id
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum CardProductType {
    #[serde(rename = "CARD_PRODUCT_TYPE_HCOIN")]
    Hcoin,
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProductCardRow {
    pub config_id: u32,
    pub card_product_type: CardProductType,
    pub price_tier: String,
    pub mcoin_base: u32,
    pub hcoin_per_day: u32,
    pub days: u32,
    pub total_limit_days: u32,
    /// Crystals granted instead of the card once it would pass `total_limit_days`.
    pub replace_mcoin_num: u32,
}

impl Row for ProductCardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.config_id
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ProductPlayType {
    #[serde(rename = "PRODUCT_PLAY_TYPE_BATTLE_PASS_NORMAL")]
    BattlePassNormal,
    #[serde(rename = "PRODUCT_PLAY_TYPE_BATTLE_PASS_EXTRA")]
    BattlePassExtra,
    #[serde(rename = "PRODUCT_PLAY_TYPE_BATTLE_PASS_UPGRADE")]
    BattlePassUpgrade,
    /// 7.2's discount types, which 3.4 lacks. No code of theirs is recovered.
    #[serde(rename = "PRODUCT_PLAY_TYPE_BATTLE_PASS_NORMAL_DISCOUNT")]
    BattlePassNormalDiscount,
    #[serde(rename = "PRODUCT_PLAY_TYPE_BATTLE_PASS_EXTRA_DISCOUNT")]
    BattlePassExtraDiscount,
    #[default]
    #[serde(other)]
    Other,
}

impl ProductPlayType {
    /// 3.4 product play type codes, as `GetBattlePassProductReq` carries them.
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            1 => Some(Self::BattlePassNormal),
            2 => Some(Self::BattlePassExtra),
            3 => Some(Self::BattlePassUpgrade),
            _ => None,
        }
    }

    /// 0 for 7.2's discount types.
    pub const fn code(self) -> u32 {
        match self {
            Self::BattlePassNormal => 1,
            Self::BattlePassExtra => 2,
            Self::BattlePassUpgrade => 3,
            Self::BattlePassNormalDiscount | Self::BattlePassExtraDiscount | Self::Other => 0,
        }
    }
}

/// A battle pass product: `ProductPlayDetailConfigData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProductPlayRow {
    pub config_id: u32,
    pub play_type: ProductPlayType,
    pub price_tier: String,
}

impl Row for ProductPlayRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.config_id
    }
}

/// The shop, battle pass and recharge tables, `Area::Shop`.
#[derive(Debug, Default)]
pub struct ShopTables {
    pub shops: Table<ShopRow>,
    pub goods: Table<ShopGoodsRow>,
    pub mall_entrances: Table<ShopmallEntranceRow>,
    pub mall_recommends: Table<ShopmallRecommendRow>,
    pub rotates: MultiTable<ShopRotateRow>,
    pub special_keys: Table<ShopSpecialKeysRow>,
    pub battle_pass_schedules: Table<BattlePassScheduleRow>,
    pub battle_pass_levels: Table<BattlePassLevelRow>,
    pub battle_pass_missions: Table<BattlePassMissionRow>,
    pub battle_pass_rewards: MultiTable<BattlePassRewardRow>,
    pub product_ids: MultiTable<ProductIdRow>,
    pub mcoin_products: Table<ProductMcoinRow>,
    pub card_products: Table<ProductCardRow>,
    pub play_products: Table<ProductPlayRow>,
    pub activity_shop_overalls: Table<ActivityShopOverallRow>,
    pub activity_shop_sheets: Table<ActivityShopSheetRow>,
}

impl ShopTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut errors = Vec::new();
        let battle_pass_levels = table(pack, BATTLE_PASS_LEVEL_EXCEL, &mut errors);
        let tables = Self {
            shops: table(pack, SHOP_EXCEL, &mut errors),
            goods: table(pack, SHOP_GOODS_EXCEL, &mut errors),
            mall_entrances: table(pack, SHOPMALL_ENTRANCE_EXCEL, &mut errors),
            mall_recommends: table(pack, SHOPMALL_RECOMMEND_EXCEL, &mut errors),
            rotates: MultiTable::from_rows(
                SHOP_ROTATE_EXCEL,
                rows(pack, SHOP_ROTATE_EXCEL, &mut errors),
            ),
            special_keys: table(pack, SHOP_SPECIAL_KEYS_EXCEL, &mut errors),
            battle_pass_schedules: schedules(pack, &battle_pass_levels, &mut errors),
            battle_pass_levels,
            battle_pass_missions: table(pack, BATTLE_PASS_MISSION_EXCEL, &mut errors),
            battle_pass_rewards: MultiTable::from_rows(
                BATTLE_PASS_REWARD_EXCEL,
                rows(pack, BATTLE_PASS_REWARD_EXCEL, &mut errors),
            ),
            product_ids: MultiTable::from_rows(
                PRODUCT_ID_EXCEL,
                rows(pack, PRODUCT_ID_EXCEL, &mut errors),
            ),
            mcoin_products: table(pack, PRODUCT_MCOIN_EXCEL, &mut errors),
            card_products: table(pack, PRODUCT_CARD_EXCEL, &mut errors),
            play_products: table(pack, PRODUCT_PLAY_EXCEL, &mut errors),
            activity_shop_overalls: table(pack, ACTIVITY_SHOP_OVERALL_EXCEL, &mut errors),
            activity_shop_sheets: table(pack, ACTIVITY_SHOP_SHEET_EXCEL, &mut errors),
        };

        if errors.is_empty() {
            Ok(tables)
        } else {
            Err(errors)
        }
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.shops.len(),
            self.goods.len(),
            self.mall_entrances.len(),
            self.mall_recommends.len(),
            self.rotates.len(),
            self.special_keys.len(),
            self.battle_pass_schedules.len(),
            self.battle_pass_levels.len(),
            self.battle_pass_missions.len(),
            self.battle_pass_rewards.len(),
            self.product_ids.len(),
            self.mcoin_products.len(),
            self.card_products.len(),
            self.play_products.len(),
            self.activity_shop_overalls.len(),
            self.activity_shop_sheets.len(),
        ]
    }

    /// The rotate list of `rotate_id` in `rotateOrder`.
    pub fn rotate_list(&self, rotate_id: u32) -> Vec<ItemId> {
        let mut rows: Vec<&ShopRotateRow> = self.rotates.get(rotate_id).iter().collect();
        rows.sort_by_key(|row| row.rotate_order);

        rows.into_iter().map(|row| row.item_id).collect()
    }

    /// The first non-internal product id of `config_id`: the global client's.
    pub fn product_id(&self, config_id: u32) -> Option<&str> {
        let rows = self.product_ids.get(config_id);
        let row = rows.iter().find(|row| !row.is_internal)?;

        Some(&row.product_id)
    }

    /// Looked up by product id, which accepts the internal ids too.
    pub fn config_id(&self, product_id: &str) -> Option<u32> {
        let mut rows = self.product_ids.iter();
        let row = rows.find(|row| row.product_id == product_id)?;

        Some(row.config_id)
    }

    /// The rows of a known play type, the 7.2 discounts included.
    pub fn battle_pass_products(&self) -> impl Iterator<Item = &ProductPlayRow> {
        let rows = self.play_products.iter();
        rows.filter(|row| row.play_type != ProductPlayType::Other)
    }

    /// The first product of a play type, with that product's price tier.
    pub fn play_product(&self, play_type: ProductPlayType) -> Option<(&str, &str)> {
        let mut rows = self.play_products.iter();
        let row = rows.find(|row| row.play_type == play_type)?;

        Some((self.product_id(row.config_id)?, &row.price_tier))
    }
}

fn rows<R: DeserializeOwned>(pack: &PackDir, path: &str, errors: &mut Vec<PackError>) -> Vec<R> {
    read_rows(pack, path, Presence::Required).unwrap_or_else(|error| {
        errors.push(error);
        Vec::new()
    })
}

/// The schedule excel with each `Server/BattlePassRewardPlan.json` row written onto its schedule.
fn schedules(
    pack: &PackDir,
    levels: &Table<BattlePassLevelRow>,
    errors: &mut Vec<PackError>,
) -> Table<BattlePassScheduleRow> {
    let mut schedules: Vec<BattlePassScheduleRow> = rows(pack, BATTLE_PASS_SCHEDULE_EXCEL, errors);
    let bands: BTreeSet<u32> = levels
        .iter()
        .map(|row| row.band)
        .filter(|&band| band > 0)
        .collect();
    let planned = read_rows(pack, REWARD_PLAN_OVERLAY, Presence::Optional)
        .and_then(|rows| attach_reward_plans(REWARD_PLAN_OVERLAY, &mut schedules, rows, &bands));
    errors.extend(planned.err());

    Table::from_rows(BATTLE_PASS_SCHEDULE_EXCEL, schedules).unwrap_or_else(|error| {
        errors.push(error);
        Table::default()
    })
}

fn table<R: Row + DeserializeOwned>(
    pack: &PackDir,
    path: &str,
    errors: &mut Vec<PackError>,
) -> Table<R> {
    let rows = rows(pack, path, errors);
    Table::from_rows(path, rows).unwrap_or_else(|error| {
        errors.push(error);
        Table::default()
    })
}

fn real_time<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<LocalTime>, D::Error> {
    Ok(LocalTime::parse(&String::deserialize(deserializer)?))
}

/// A name without a code reads as 0, which `Table` drops with a `warn!`.
fn shop_type_code<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let name = String::deserialize(deserializer)?;
    let code = code_of(&SHOP_TYPES, &name);
    if code.is_none() {
        warn!("shop type {name} has no code in this build");
    }

    Ok(code.unwrap_or(0))
}

fn open_state_code<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let name = String::deserialize(deserializer)?;
    let code = code_of(&SHOP_OPEN_STATES, &name);
    if code.is_none() {
        warn!("shop open state {name} has no code in this build; the shop reads as open");
    }

    Ok(code.unwrap_or(0))
}

fn code_of(table: &[(&str, u32)], name: &str) -> Option<u32> {
    let found = table.iter().find(|(known, _)| *known == name);
    found.map(|&(_, code)| code)
}

fn optional_time<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<LocalTime>, D::Error> {
    let text = String::deserialize(deserializer)?;
    let time = LocalTime::parse(&text)
        .ok_or_else(|| serde::de::Error::custom(format!("unparsable time {text:?}")))?;

    Ok(Some(time))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn shop_type_codes_and_names_are_unique() {
        let names: BTreeSet<_> = SHOP_TYPES.iter().map(|(name, _)| name).collect();
        let codes: BTreeSet<_> = SHOP_TYPES.iter().map(|(_, code)| code).collect();

        assert_eq!(names.len(), SHOP_TYPES.len());
        assert_eq!(codes.len(), SHOP_TYPES.len());
    }

    #[test]
    fn the_7_2_client_s_shop_types_carry_its_codes() {
        let later = [
            ("SHOP_TYPE_HCOIN", 901),
            ("SHOP_TYPE_NPC_Pahsiv_01", 1107),
            ("SHOP_TYPE_NPC_Oroluk", 1121),
            ("SHOP_TYPE_NPC_Macuahuitl", 1125),
            ("SHOP_TYPE_FISH_NODKRAI", 1129),
            ("SHOP_TYPE_NPC_Kofitse", 1142),
            ("SHOP_TYPE_NPC_Kuzmich01", 1143),
            ("SHOP_TYPE_NPC_Kuzmich02", 1144),
            ("SHOP_TYPE_NPC_Kuzmich03", 1145),
            ("SHOP_TYPE_NPC_Sapieha", 1161),
            ("SHOP_TYPE_NPC_Kranov", 1162),
            ("SHOP_TYPE_NPC_Prazhna", 1163),
            ("SHOP_TYPE_NPC_Vlasta", 1164),
            ("SHOP_TYPE_NPC_Parnov", 1165),
            ("SHOP_TYPE_NPC_Neklan", 1166),
            ("SHOP_TYPE_NPC_WOLF_BOOK", 2101),
            ("SHOP_TYPE_ACTIVITY_TREASURE_SEELIE", 30002),
            ("SHOP_TYPE_ACTIVITY_TOY_BATTLE", 40001),
            ("SHOP_TYPE_ACTIVITY_TREASURE_HUNT_V4", 43001),
            ("SHOP_TYPE_ACTIVITY_FILMFEST", 43002),
            ("SHOP_TYPE_ACTIVITY_ALCHEMY_SIM", 45001),
            ("SHOP_TYPE_ACTIVITY_GREAT_FESTIVAL_V2_NPC", 46001),
            ("SHOP_TYPE_ACTIVITY_LANTERN_RITE_V6", 63001),
        ];

        for (name, code) in later {
            assert_eq!(code_of(&SHOP_TYPES, name), Some(code), "{name}");
        }
    }

    #[test]
    fn a_shop_row_reads_its_type_and_open_state_as_codes() {
        let json = r#"{"shopId": 102, "shopType": "SHOP_TYPE_PAIMON",
            "openStateType": "OPEN_STATE_SHOP_TYPE_PAIMON", "refreshType": "SHOP_REFRESH_MONTHLY",
            "refreshParam": 1, "HPLFCDJIFJF": "SHOP_TYPE_PAIMON"}"#;

        let row: ShopRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.shop_type, row.open_state), (1001, 1001));
        assert_eq!(row.refresh_type, ShopRefreshType::Monthly);
        assert_eq!(row.refresh_param, 1);
    }

    #[test]
    fn a_city_shop_row_reads_its_reputation_discount() {
        let json = r#"{"cityDiscountLevel": 4, "cityId": 1, "scoinDiscountRate": 90,
            "shopId": 203, "shopType": "SHOP_TYPE_GROCERY"}"#;

        let row: ShopRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.city_id, 1);
        assert_eq!((row.city_discount_level, row.scoin_discount_rate), (4, 90));
    }

    #[test]
    fn an_activity_shop_row_reads_its_shop_type_as_a_code() {
        let json = r#"{"scheduleId": 2001001, "sheetList": [1, 2],
            "shopType": "SHOP_TYPE_ACTIVITY_ASTER"}"#;

        let row: ActivityShopOverallRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.schedule_id, row.shop_type), (2001001, 1037));
        assert_eq!(row.sheet_list, [1, 2]);
    }

    #[test]
    fn a_sheet_opens_on_its_last_time_cond_s_day_and_on_day_one_without_one() {
        let sheet = |json: &str| serde_json::from_str::<ActivityShopSheetRow>(json).unwrap();
        let timed = sheet(
            r#"{"id": 2, "cond": [
                {"param": [8], "type": "ACTIVITY_SHOP_SHEET_COND_TIME_EQUAL_GREATER"},
                {"param": [3], "type": "ACTIVITY_SHOP_SHEET_COND_TIME_EQUAL_GREATER"}]}"#,
        );
        let padded = sheet(r#"{"id": 1, "cond": [{}, {}], "isAheadPreview": true}"#);
        let other = sheet(
            r#"{"id": 40, "cond": [
                {"param": [2], "type": "ACTIVITY_SHOP_SHEET_COND_ALCHEMY_SIM_PHASE"}]}"#,
        );
        let no_param = sheet(
            r#"{"id": 41, "cond": [{"type": "ACTIVITY_SHOP_SHEET_COND_TIME_EQUAL_GREATER"}]}"#,
        );

        assert_eq!(timed.open_day(), 3);
        assert_eq!(padded.open_day(), 1);
        assert_eq!(other.open_day(), 1);
        assert_eq!(no_param.open_day(), 1);
    }

    #[test]
    fn a_sheet_reads_its_ahead_preview_flag() {
        let sheet = |json: &str| serde_json::from_str::<ActivityShopSheetRow>(json).unwrap();

        let previewed = sheet(r#"{"id": 2, "cond": [{}], "isAheadPreview": true}"#);
        let hidden = sheet(r#"{"id": 22, "cond": [{}]}"#);

        assert!(previewed.is_ahead_preview);
        assert!(!hidden.is_ahead_preview);
    }

    #[test]
    fn a_7_2_battle_pass_reward_row_reads_its_scrambled_keys() {
        let json = r#"{"BLGNCOFBHEA": true, "GKOBCLIJOGM": 4, "JEEPPKEEOOK": [1004050],
            "NEILENHEHNH": [1004150, 1010050], "level": 50}"#;

        let row: BattlePassRewardRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.index_id, row.level), (4, 50));
        assert_eq!(row.free_reward_id_list, [RewardId(1004050)]);
        assert_eq!(
            row.paid_reward_id_list,
            [RewardId(1004150), RewardId(1010050)]
        );
    }

    #[test]
    fn a_7_2_battle_pass_schedule_reads_its_scrambled_cycle_point_cap() {
        let json = r#"{"KJCEFNKLGBO": 10000, "KMGNKDNHNOM": 10000, "id": 7200,
            "cycleList": [7, 7], "mailConfigId": 14, "mailDayCount": 39}"#;

        let row: BattlePassScheduleRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.cycle_point_upper_limit), (7200, 10000));
    }

    #[test]
    fn a_7_2_battle_pass_schedule_reads_its_extra_reward_and_scrambled_extra_points() {
        let json = r#"{"KJCEFNKLGBO": 9000, "KMGNKDNHNOM": 10000, "id": 7200,
            "extraPaidRewardId": 1000072}"#;

        let row: BattlePassScheduleRow = serde_json::from_str(json).unwrap();

        let extra = (row.extra_paid_reward_id, row.extra_paid_add_point);
        assert_eq!(extra, (RewardId(1000072), 10000));
    }

    #[test]
    fn a_7_2_mcoin_row_reads_its_scrambled_base_and_first_purchase_amounts() {
        let json = r#"{"JOFJIBOPADH": 6480, "LLGFGIFNACC": 6480, "configId": 6,
            "mcoinNonFirst": 1600, "priceTier": "Tier_60", "shopType": "SHOP_TYPE_MCOIN"}"#;

        let row: ProductMcoinRow = serde_json::from_str(json).unwrap();

        let amounts = (row.mcoin_num, row.mcoin_first, row.mcoin_non_first);
        assert_eq!((row.config_id, amounts), (6, (6480, 6480, 1600)));
    }

    #[test]
    fn a_mall_entrance_reads_its_shop_type_code() {
        let json = r#"{"id": 4, "order": 2, "shopType": "SHOP_TYPE_PAIMON", "subTabList": [2, 3]}"#;

        let row: ShopmallEntranceRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.shop_type, 1001);
    }

    #[test]
    fn a_7_2_recommend_row_reads_its_scrambled_cond_param_and_padding() {
        let json = r#"{"condVec": [{"LEEOGLHOKII": "1",
            "type": "SHOPMALL_RECOMMEND_COND_PLAYER_LEVEL_GE"}, {}], "configIdVec": [101],
            "id": 1, "order": 3, "shopType": "SHOP_TYPE_PACKAGE", "subTabId": 4}"#;

        let row: ShopmallRecommendRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, &row.config_id_vec[..]), (1, &[101][..]));
        assert!(row.goods_id_vec.is_empty());

        let level = RecommendCond {
            cond_type: RecommendCondType::PlayerLevelGe,
            param: "1".to_owned(),
        };

        assert_eq!(row.cond_vec, [level, RecommendCond::default()]);
    }

    #[test]
    fn a_shop_name_without_a_code_is_dropped_from_the_table() {
        let json = r#"[{"shopId": 102, "shopType": "SHOP_TYPE_PAIMON"},
            {"shopId": 999, "shopType": "SHOP_TYPE_NPC_Nobody"}]"#;
        let rows: Vec<ShopRow> = serde_json::from_str(json).unwrap();

        let table = Table::from_rows("shops", rows).unwrap();

        assert_eq!(table.len(), 1);
        assert!(table.get(1001).is_some());
    }

    #[test]
    fn a_goods_row_reads_its_window_costs_and_quest_list() {
        let json = r#"{"beginTime": "2020-10-01 04:00:01", "endTime": "2035-01-01 00:00:00",
            "costItems": [{"count": 34, "id": 221}, {}, {}, {}], "costScoin": 500,
            "goodsId": 408005, "itemCount": 2, "itemId": 104003, "shopType": 1001,
            "precondition": "SHOP_PRECONDITION_QUEST_FINISH_ANY",
            "preconditionParamList": ["1200608,7218505", ""], "rotateId": 10201,
            "refreshType": "SHOP_REFRESH_WEEKLY", "refreshParam": 4, "buyLimit": 5}"#;

        let row: ShopGoodsRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.begin_time, LocalTime::parse("2020-10-01 04:00:01"));
        assert_eq!(row.end_time, LocalTime::parse("2035-01-01 00:00:00"));

        let cost = ItemCount { item: ItemId(221), count: 34 };
        assert_eq!(row.cost_items, [cost]);
        assert_eq!(row.precondition, ShopPrecondition::QuestFinishAny);
        assert_eq!(row.precondition_param_list[0], "1200608,7218505");
        assert_eq!(
            (row.refresh_type, row.refresh_param),
            (ShopRefreshType::Weekly, 4)
        );
        assert_eq!(
            (row.rotate_id, row.buy_limit, row.cost_scoin),
            (10201, 5, 500)
        );
    }

    #[test]
    fn a_goods_row_without_times_or_precondition_is_unbounded_and_open() {
        let json = r#"{"goodsId": 1002001, "shopType": 20005, "itemId": 101, "itemCount": 1,
            "precondition": "SHOP_PRECONDITION_LAN_V6_REST"}"#;

        let row: ShopGoodsRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.begin_time, row.end_time), (None, None));
        assert_eq!(row.precondition, ShopPrecondition::Other);
        assert_eq!(row.refresh_type, ShopRefreshType::None);
    }

    #[test]
    fn a_card_shop_row_reads_its_card_game_level_precondition() {
        let json = r#"{"goodsId": 219002, "shopType": 2002, "itemId": 107020, "itemCount": 1,
            "precondition": "SHOP_PRECONDITION_GCG_LEVEL", "preconditionParamList": ["3", ""]}"#;

        let row: ShopGoodsRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.precondition, ShopPrecondition::GcgLevel);
        assert_eq!(row.precondition_param_list, ["3", ""]);
    }

    #[test]
    fn a_7_2_realm_depot_row_reads_its_home_level_gates_and_scrambled_limit_num() {
        let json = r#"{"buyLimit": 5, "goodsId": 213201, "shopType": 1048,
            "limitStrategyList": [{"PNPPNFOPPIJ": 10, "limitCondParam": 10,
                "limitCondType": "SHOP_PRECONDITION_HOME_LEVEL"}],
            "precondition": "SHOP_PRECONDITION_HOME_LEVEL", "preconditionParam": 1}"#;

        let row: ShopGoodsRow = serde_json::from_str(json).unwrap();

        let raised = LimitStrategy {
            limit_cond_type: ShopPrecondition::HomeLevel,
            limit_cond_param: 10,
            limit_num: 10,
        };

        assert_eq!(row.limit_strategy_list, [raised]);
        assert_eq!(
            (row.precondition, row.precondition_param),
            (ShopPrecondition::HomeLevel, 1)
        );
    }

    #[test]
    fn a_7_2_pick_one_row_reads_its_treasure_hunt_region_precondition() {
        let json = r#"{"chooseOneGroupId": 1003001, "goodsId": 1003105, "shopType": 1041,
            "precondition": "SHOP_PRECONDITION_DONE_TEASURE_HUNT_V4_REGION",
            "preconditionParam": 1, "preconditionParamList": ["6", ""]}"#;

        let row: ShopGoodsRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.precondition, ShopPrecondition::DoneTreasureHuntV4Region);
        assert_eq!(row.precondition_param_list[0], "6");
    }

    #[test]
    fn souvenir_and_bargain_rows_read_their_bought_out_preconditions() {
        let precondition = |name: &str| {
            let json = format!(r#"{{"goodsId": 1, "precondition": "{name}"}}"#);
            serde_json::from_str::<ShopGoodsRow>(&json)
                .unwrap()
                .precondition
        };

        assert_eq!(
            precondition("SHOP_PRECONDITION_SPECIFY"),
            ShopPrecondition::Specify
        );
        assert_eq!(
            precondition("SHOP_PRECONDITION_REST"),
            ShopPrecondition::Rest
        );
        assert_eq!(
            precondition("SHOP_PRECONDITION_SHEET_REST"),
            ShopPrecondition::SheetRest
        );
    }

    #[test]
    fn a_7_2_special_keys_row_reads_its_scrambled_single_limit() {
        let json = r#"{"MLLJAOFLIBO": 300, "goodsId": 201013}"#;

        let row: ShopSpecialKeysRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.goods_id, row.single_limit), (201013, 300));
    }

    #[test]
    fn a_mission_row_without_a_refresh_type_is_daily() {
        let json = r#"{"addPoint": 120, "id": 72001, "progress": 1,
            "triggerConfig": {"paramList": ["", "", "", ""], "triggerType": "TRIGGER_LOGIN"}}"#;

        let row: BattlePassMissionRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.refresh_type, BattlePassMissionRefresh::Daily);
        assert_eq!((row.add_point, row.schedule_id), (120, 0));
    }

    #[test]
    fn the_level_zero_row_stays_in_the_level_table() {
        let json = r#"[{"levelUpNeedPoint": 1000}, {"level": 1, "levelUpNeedPoint": 1000}]"#;
        let rows: Vec<BattlePassLevelRow> = serde_json::from_str(json).unwrap();

        let table = Table::from_rows("levels", rows).unwrap();

        assert_eq!(table.len(), 2);
        assert!(table.get(0).is_some());
    }

    #[test]
    fn play_type_codes_follow_3_4_and_the_discount_types_have_none() {
        assert_eq!(
            ProductPlayType::from_code(1),
            Some(ProductPlayType::BattlePassNormal)
        );
        assert_eq!(
            ProductPlayType::from_code(2),
            Some(ProductPlayType::BattlePassExtra)
        );
        assert_eq!(
            ProductPlayType::from_code(3),
            Some(ProductPlayType::BattlePassUpgrade)
        );
        assert_eq!(ProductPlayType::from_code(0), None);
        assert_eq!(ProductPlayType::from_code(4), None);
    }

    #[test]
    fn a_play_product_is_the_first_row_of_its_type_with_an_outside_id() {
        let json = r#"[
            {"configId": 201, "playType": "PRODUCT_PLAY_TYPE_BATTLE_PASS_NORMAL",
                "priceTier": "Tier_10"},
            {"configId": 203, "playType": "PRODUCT_PLAY_TYPE_BATTLE_PASS_UPGRADE",
                "priceTier": "Tier_12"},
            {"configId": 204, "playType": "PRODUCT_PLAY_TYPE_BATTLE_PASS_NORMAL_DISCOUNT",
                "priceTier": "Tier_bp_5"}]"#;
        let plays: Vec<ProductPlayRow> = serde_json::from_str(json).unwrap();
        let id = |config_id, product_id: &str, is_internal| ProductIdRow {
            config_id,
            product_id: product_id.to_owned(),
            is_internal,
        };

        let ids = vec![
            id(201, "chn_bp_normal", true),
            id(201, "glb_bp_normal", false),
            id(203, "glb_bp_upgrade", false),
            id(204, "glb_bp_discount", false),
        ];
        let tables = ShopTables {
            play_products: Table::from_rows("plays", plays).unwrap(),
            product_ids: MultiTable::from_rows("ids", ids),
            ..ShopTables::default()
        };

        let normal = tables.play_product(ProductPlayType::BattlePassNormal);
        let upgrade = tables.play_product(ProductPlayType::BattlePassUpgrade);

        assert_eq!(normal, Some(("glb_bp_normal", "Tier_10")));
        assert_eq!(upgrade, Some(("glb_bp_upgrade", "Tier_12")));
        assert_eq!(tables.play_product(ProductPlayType::BattlePassExtra), None);

        let discount = tables.play_products.get(204).unwrap();
        assert_eq!(
            discount.play_type,
            ProductPlayType::BattlePassNormalDiscount
        );
    }

    #[test]
    fn a_level_row_reads_its_band_and_the_level_zero_row_has_none() {
        let json = r#"[{"levelUpNeedPoint": 1000},
            {"DFNKAOGBKEB": 2, "level": 11, "levelUpNeedPoint": 1000}]"#;

        let rows: Vec<BattlePassLevelRow> = serde_json::from_str(json).unwrap();

        assert_eq!(rows[0].band, 0);
        assert_eq!(rows[1].band, 2);
    }

    #[test]
    fn the_rotate_list_follows_rotate_order() {
        let row = |item, rotate_order| ShopRotateRow {
            rotate_id: 10201,
            item_id: ItemId(item),
            rotate_order,
        };

        let rows = vec![row(1022, 3), row(1020, 1), row(1021, 2)];
        let tables = ShopTables {
            rotates: MultiTable::from_rows("rotates", rows),
            ..ShopTables::default()
        };

        assert_eq!(
            tables.rotate_list(10201),
            [ItemId(1020), ItemId(1021), ItemId(1022)]
        );
        assert!(tables.rotate_list(1).is_empty());
    }

    #[test]
    fn the_product_id_is_the_first_one_not_internal() {
        let row = |product_id: &str, is_internal| ProductIdRow {
            config_id: 1,
            product_id: product_id.to_owned(),
            is_internal,
        };

        let rows = vec![
            row("ys_chn_primogem1ststall_tier1", true),
            row("ys_glb_primogem1ststall_tier1", false),
            row("YSPS4VC1STTIER01", false),
        ];
        let tables = ShopTables {
            product_ids: MultiTable::from_rows("product ids", rows),
            ..ShopTables::default()
        };

        assert_eq!(tables.product_id(1), Some("ys_glb_primogem1ststall_tier1"));
        assert_eq!(tables.product_id(2), None);
    }
}
