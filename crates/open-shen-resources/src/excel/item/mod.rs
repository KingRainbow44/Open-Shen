pub(crate) mod miracle_ring;
pub(crate) mod reliquary_dust;
pub(crate) mod reliquary_lock;
pub(crate) mod reliquary_offer;
pub(crate) mod weapon;
pub(crate) mod wisp_cage;

use std::collections::BTreeMap;

use open_shen_types::{EquipType, FightProp, GadgetId, ItemId, ItemType};
use serde::{Deserialize, Deserializer};

use crate::error::PackError;
use crate::excel::avatar::{AddProp, add_props};
use crate::table::Row;

/// `MaterialExcelConfigData`, which also holds the virtual items (`ITEM_VIRTUAL`).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MaterialRow {
    pub id: ItemId,
    /// The client's sprite name, such as `UI_ItemIcon_202`.
    pub icon: String,
    pub item_type: ItemType,
    /// 0 on the few 7.2 rows that omit it.
    pub stack_limit: u32,
    /// The most the player may ever obtain. 0 caps nothing.
    pub global_item_limit: u32,
    pub use_on_gain: bool,
    /// Hints a used-on-gain item anyway. Off when absent.
    pub is_force_get_hint: bool,
    /// The drop's model. 0 means the default material gadget.
    pub gadget_id: GadgetId,
    pub is_split_drop: bool,
    pub material_type: MaterialType,
    /// Star rarity, 1 to 5. 0 on the materials that omit it.
    pub rank_level: u32,
    /// The reading set a book belongs to. 0 for none.
    #[serde(rename = "setID")]
    pub set_id: u32,
    /// The pack's 3.4-seeded column. `None` on an older pack, which `Server/DropMaterial` fills.
    pub auto_enter_bag: Option<bool>,
    #[serde(deserialize_with = "item_uses")]
    pub item_use: Vec<ItemUse>,
    /// The most one `UseItemReq` may use. Absent means 0.
    pub max_use_count: u32,
    pub use_target: ItemUseTarget,
    /// The player level the item needs. 0 means none.
    pub use_level: u32,
    pub cd_group: u32,
    #[serde(rename = "cdTime")]
    pub cd_time_s: u32,
    /// Non-empty on dishes that fill satiation.
    pub satiation_params: Vec<f32>,
    pub destroy_rule: DestroyRule,
    /// Pairs with `destroy_return_material_count` by position. No 7.2 material carries any.
    pub destroy_return_material: Vec<ItemId>,
    pub destroy_return_material_count: Vec<u32>,
}

/// `useTarget`.
///
/// Absent means no target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ItemUseTarget {
    #[default]
    #[serde(rename = "ITEM_USE_TARGET_NONE")]
    None,
    #[serde(rename = "ITEM_USE_TARGET_CUR_AVATAR")]
    CurAvatar,
    #[serde(rename = "ITEM_USE_TARGET_CUR_TEAM")]
    CurTeam,
    #[serde(rename = "ITEM_USE_TARGET_SPECIFY_AVATAR")]
    SpecifyAvatar,
    #[serde(rename = "ITEM_USE_TARGET_SPECIFY_ALIVE_AVATAR")]
    SpecifyAliveAvatar,
    #[serde(rename = "ITEM_USE_TARGET_SPECIFY_DEAD_AVATAR")]
    SpecifyDeadAvatar,
    #[serde(rename = "ITEM_USE_TARGET_PLAYER_AVATAR")]
    PlayerAvatar,
    #[serde(other)]
    Other,
}

/// `materialType`: the 7.2 client's names, each with its code.
///
/// An unknown name is `Other`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum MaterialType {
    #[serde(rename = "MATERIAL_FOOD")]
    Food,
    #[serde(rename = "MATERIAL_QUEST")]
    Quest,
    #[serde(rename = "MATERIAL_EXCHANGE")]
    Exchange,
    #[serde(rename = "MATERIAL_CONSUME")]
    Consume,
    #[serde(rename = "MATERIAL_EXP_FRUIT")]
    ExpFruit,
    #[serde(rename = "MATERIAL_AVATAR")]
    Avatar,
    #[serde(rename = "MATERIAL_ADSORBATE")]
    Adsorbate,
    #[serde(rename = "MATERIAL_CRICKET")]
    Cricket,
    #[serde(rename = "MATERIAL_ELEM_CRYSTAL")]
    ElemCrystal,
    #[serde(rename = "MATERIAL_WEAPON_EXP_STONE")]
    WeaponExpStone,
    #[serde(rename = "MATERIAL_CHEST")]
    Chest,
    #[serde(rename = "MATERIAL_RELIQUARY_MATERIAL")]
    ReliquaryMaterial,
    #[serde(rename = "MATERIAL_AVATAR_MATERIAL")]
    AvatarMaterial,
    #[serde(rename = "MATERIAL_NOTICE_ADD_HP")]
    NoticeAddHp,
    #[serde(rename = "MATERIAL_SEA_LAMP")]
    SeaLamp,
    #[serde(rename = "MATERIAL_SELECTABLE_CHEST")]
    SelectableChest,
    #[serde(rename = "MATERIAL_FLYCLOAK")]
    Flycloak,
    #[serde(rename = "MATERIAL_NAMECARD")]
    Namecard,
    #[serde(rename = "MATERIAL_TALENT")]
    Talent,
    #[serde(rename = "MATERIAL_WIDGET")]
    Widget,
    #[serde(rename = "MATERIAL_CHEST_BATCH_USE")]
    ChestBatchUse,
    #[serde(rename = "MATERIAL_FAKE_ABSORBATE")]
    FakeAbsorbate,
    #[serde(rename = "MATERIAL_CONSUME_BATCH_USE")]
    ConsumeBatchUse,
    #[serde(rename = "MATERIAL_WOOD")]
    Wood,
    #[serde(rename = "MATERIAL_FURNITURE_FORMULA")]
    FurnitureFormula,
    #[serde(rename = "MATERIAL_CHANNELLER_SLAB_BUFF")]
    ChannellerSlabBuff,
    #[serde(rename = "MATERIAL_FURNITURE_SUITE_FORMULA")]
    FurnitureSuiteFormula,
    #[serde(rename = "MATERIAL_COSTUME")]
    Costume,
    #[serde(rename = "MATERIAL_HOME_SEED")]
    HomeSeed,
    #[serde(rename = "MATERIAL_FISH_BAIT")]
    FishBait,
    #[serde(rename = "MATERIAL_FISH_ROD")]
    FishRod,
    #[serde(rename = "MATERIAL_SUMO_BUFF")]
    SumoBuff,
    #[serde(rename = "MATERIAL_FIREWORKS")]
    Fireworks,
    #[serde(rename = "MATERIAL_BGM")]
    Bgm,
    #[serde(rename = "MATERIAL_SPICE_FOOD")]
    SpiceFood,
    #[serde(rename = "MATERIAL_ACTIVITY_ROBOT")]
    ActivityRobot,
    #[serde(rename = "MATERIAL_ACTIVITY_GEAR")]
    ActivityGear,
    #[serde(rename = "MATERIAL_ACTIVITY_JIGSAW")]
    ActivityJigsaw,
    #[serde(rename = "MATERIAL_ARANARA")]
    Aranara,
    #[serde(rename = "MATERIAL_GCG_CARD")]
    GcgCard,
    #[serde(rename = "MATERIAL_GCG_CARD_FACE")]
    GcgCardFace,
    #[serde(rename = "MATERIAL_GCG_CARD_BACK")]
    GcgCardBack,
    #[serde(rename = "MATERIAL_GCG_FIELD")]
    GcgField,
    #[serde(rename = "MATERIAL_DESHRET_MANUAL")]
    DeshretManual,
    #[serde(rename = "MATERIAL_RENAME_ITEM")]
    RenameItem,
    #[serde(rename = "MATERIAL_GCG_EXCHANGE_ITEM")]
    GcgExchangeItem,
    #[serde(rename = "MATERIAL_QUEST_EVENT_BOOK")]
    QuestEventBook,
    #[serde(rename = "MATERIAL_PROFILE_PICTURE")]
    ProfilePicture,
    #[serde(rename = "MATERIAL_RAINBOW_PRINCE_HAND_BOOK")]
    RainbowPrinceHandBook,
    #[serde(rename = "MATERIAL_PHOTO_DISPLAY_BOOK")]
    PhotoDisplayBook,
    #[serde(rename = "MATERIAL_REMUS_MUSIC_BOX")]
    RemusMusicBox,
    #[serde(rename = "MATERIAL_GREATEFESTIVALV2_INVITE")]
    Greatefestivalv2Invite,
    #[serde(rename = "MATERIAL_PHOTOGRAPH_POSE")]
    PhotographPose,
    #[serde(rename = "MATERIAL_AVATAR_TRACE")]
    AvatarTrace,
    #[serde(rename = "MATERIAL_PHOTOV5_HAND_BOOK")]
    Photov5HandBook,
    #[serde(rename = "MATERIAL_FIRE_MASTER_AVATAR_TALENT_ITEM")]
    FireMasterAvatarTalentItem,
    #[serde(rename = "MATERIAL_MUSIC_GAME_BOOK_THEME")]
    MusicGameBookTheme,
    #[serde(rename = "MATERIAL_CHEST_BATCH_USE_WITH_GROUP")]
    ChestBatchUseWithGroup,
    #[serde(rename = "MATERIAL_NATLAN_RELATION_A")]
    NatlanRelationA,
    #[serde(rename = "MATERIAL_NATLAN_RELATION_B")]
    NatlanRelationB,
    #[serde(rename = "MATERIAL_NATLAN_RACE_ALBUM")]
    NatlanRaceAlbum,
    #[serde(rename = "MATERIAL_NATLAN_RACE_ENVELOPE")]
    NatlanRaceEnvelope,
    #[serde(rename = "MATERIAL_LANV5_PAIMON_GREETING_CARD")]
    Lanv5PaimonGreetingCard,
    #[serde(rename = "MATERIAL_QUEST_ALBUM")]
    QuestAlbum,
    #[serde(rename = "MATERIAL_MIKAWA_FLOWER_INVITE")]
    MikawaFlowerInvite,
    #[serde(rename = "MATERIAL_WEAPON_SKIN")]
    WeaponSkin,
    #[serde(rename = "MATERIAL_HOLIDAY_MEMORY_BOOK")]
    HolidayMemoryBook,
    #[serde(rename = "MATERIAL_PHOTOV6_HAND_BOOK")]
    Photov6HandBook,
    #[serde(rename = "MATERIAL_ROBO_GIFT")]
    RoboGift,
    #[serde(rename = "MATERIAL_HOLIDAY_RESORT_INVITE")]
    HolidayResortInvite,
    #[serde(rename = "MATERIAL_AGENT_RECON_PHOTO")]
    AgentReconPhoto,
    #[serde(rename = "MATERIAL_RARE_GROWTH_MATERIAL")]
    RareGrowthMaterial,
    #[serde(rename = "MATERIAL_AVATAR_TALENT_MATERIAL")]
    AvatarTalentMaterial,
    #[serde(rename = "MATERIAL_PROFILE_FRAME")]
    ProfileFrame,
    #[serde(rename = "MATERIAL_CLUE_SHOP_HANDBOOK")]
    ClueShopHandbook,
    #[serde(rename = "MATERIAL_MOON_NIGHT_CARD")]
    MoonNightCard,
    #[serde(rename = "MATERIAL_MAGIC_STORY_BOOK")]
    MagicStoryBook,
    #[serde(rename = "MATERIAL_BRONZE_CARRIAGE_BOX")]
    BronzeCarriageBox,
    #[serde(rename = "MATERIAL_BEYOND_COSTUME_SELECTABLE_CHEST")]
    BeyondCostumeSelectableChest,
    #[serde(rename = "MATERIAL_BUBBLE_DRAMA_INVITE")]
    BubbleDramaInvite,
    #[serde(rename = "MATERIAL_NATURALIST_CODEX")]
    NaturalistCodex,
    #[serde(rename = "MATERIAL_SUMERU_ADVENTURE_GLOSSARY")]
    SumeruAdventureGlossary,
    #[serde(rename = "MATERIAL_MARIONETTE_TEA_TIME_INVITE")]
    MarionetteTeaTimeInvite,
    #[serde(rename = "MATERIAL_ODETTE_QUEST_MANGA_BOOK")]
    OdetteQuestMangaBook,
    #[serde(rename = "MATERIAL_ODETTE_QUEST_PHOTO_BOOK")]
    OdetteQuestPhotoBook,
    #[serde(rename = "MATERIAL_ZDAQ_BOOK_PHOTO")]
    ZdaqBookPhoto,
    #[serde(rename = "MATERIAL_TPS_ACCESSORY")]
    TpsAccessory,
    #[serde(rename = "MATERIAL_TPS_CLOAK_UPGRADE")]
    TpsCloakUpgrade,
    #[serde(rename = "MATERIAL_LUNARITEV2_INVITE")]
    Lunaritev2Invite,
    #[serde(rename = "MATERIAL_VESNA_FASHION")]
    VesnaFashion,
    #[serde(rename = "MATERIAL_VODYANITSA_OUTLOOK")]
    VodyanitsaOutlook,
    #[serde(rename = "MATERIAL_WORKER_NOTEBOOK")]
    WorkerNotebook,
    #[serde(rename = "MATERIAL_CHANGE_ORNAMENT")]
    ChangeOrnament,
    #[default]
    #[serde(other)]
    Other,
}

impl MaterialType {
    /// The client's `MaterialType` code, which watcher params name.
    ///
    /// 3.4's, then 7.2's from 49.
    pub const fn code(self) -> Option<u32> {
        match self {
            Self::Food => Some(1),
            Self::Quest => Some(2),
            Self::Exchange => Some(4),
            Self::Consume => Some(5),
            Self::ExpFruit => Some(6),
            Self::Avatar => Some(7),
            Self::Adsorbate => Some(8),
            Self::Cricket => Some(9),
            Self::ElemCrystal => Some(10),
            Self::WeaponExpStone => Some(11),
            Self::Chest => Some(12),
            Self::ReliquaryMaterial => Some(13),
            Self::AvatarMaterial => Some(14),
            Self::NoticeAddHp => Some(15),
            Self::SeaLamp => Some(16),
            Self::SelectableChest => Some(17),
            Self::Flycloak => Some(18),
            Self::Namecard => Some(19),
            Self::Talent => Some(20),
            Self::Widget => Some(21),
            Self::ChestBatchUse => Some(22),
            Self::FakeAbsorbate => Some(23),
            Self::ConsumeBatchUse => Some(24),
            Self::Wood => Some(25),
            Self::FurnitureFormula => Some(27),
            Self::ChannellerSlabBuff => Some(28),
            Self::FurnitureSuiteFormula => Some(29),
            Self::Costume => Some(30),
            Self::HomeSeed => Some(31),
            Self::FishBait => Some(32),
            Self::FishRod => Some(33),
            Self::SumoBuff => Some(34),
            Self::Fireworks => Some(35),
            Self::Bgm => Some(36),
            Self::SpiceFood => Some(37),
            Self::ActivityRobot => Some(38),
            Self::ActivityGear => Some(39),
            Self::ActivityJigsaw => Some(40),
            Self::Aranara => Some(41),
            Self::GcgCard => Some(42),
            Self::GcgCardFace => Some(43),
            Self::GcgCardBack => Some(44),
            Self::GcgField => Some(45),
            Self::DeshretManual => Some(46),
            Self::RenameItem => Some(47),
            Self::GcgExchangeItem => Some(48),
            Self::QuestEventBook => Some(49),
            Self::ProfilePicture => Some(50),
            Self::RainbowPrinceHandBook => Some(51),
            Self::PhotoDisplayBook => Some(52),
            Self::RemusMusicBox => Some(4601),
            Self::Greatefestivalv2Invite => Some(4602),
            Self::PhotographPose => Some(53),
            Self::AvatarTrace => Some(54),
            Self::Photov5HandBook => Some(55),
            Self::FireMasterAvatarTalentItem => Some(56),
            Self::MusicGameBookTheme => Some(57),
            Self::ChestBatchUseWithGroup => Some(58),
            Self::NatlanRelationA => Some(59),
            Self::NatlanRelationB => Some(60),
            Self::NatlanRaceAlbum => Some(61),
            Self::NatlanRaceEnvelope => Some(62),
            Self::Lanv5PaimonGreetingCard => Some(63),
            Self::QuestAlbum => Some(64),
            Self::MikawaFlowerInvite => Some(65),
            Self::WeaponSkin => Some(66),
            Self::HolidayMemoryBook => Some(67),
            Self::Photov6HandBook => Some(68),
            Self::RoboGift => Some(69),
            Self::HolidayResortInvite => Some(70),
            Self::AgentReconPhoto => Some(71),
            Self::RareGrowthMaterial => Some(72),
            Self::AvatarTalentMaterial => Some(73),
            Self::ProfileFrame => Some(74),
            Self::ClueShopHandbook => Some(75),
            Self::MoonNightCard => Some(76),
            Self::MagicStoryBook => Some(77),
            Self::BronzeCarriageBox => Some(78),
            Self::BeyondCostumeSelectableChest => Some(79),
            Self::BubbleDramaInvite => Some(80),
            Self::NaturalistCodex => Some(81),
            Self::SumeruAdventureGlossary => Some(82),
            Self::MarionetteTeaTimeInvite => Some(83),
            Self::OdetteQuestMangaBook => Some(84),
            Self::OdetteQuestPhotoBook => Some(85),
            Self::ZdaqBookPhoto => Some(86),
            Self::TpsAccessory => Some(87),
            Self::TpsCloakUpgrade => Some(88),
            Self::Lunaritev2Invite => Some(89),
            Self::VesnaFashion => Some(90),
            Self::VodyanitsaOutlook => Some(91),
            Self::WorkerNotebook => Some(92),
            Self::ChangeOrnament => Some(93),
            Self::Other => None,
        }
    }
}

/// `destroyRule`.
///
/// Absent or unknown is `None`, which only the one rule differs from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum DestroyRule {
    #[serde(rename = "DESTROY_RETURN_MATERIAL")]
    ReturnMaterial,
    #[default]
    #[serde(other)]
    None,
}

/// `{"useOp": "ITEM_USE_ADD_EXP", "useParam": ["1000", "", "", "", ""]}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ItemUse {
    pub use_op: ItemUseOp,
    pub use_param: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ItemUseOp {
    /// The dump's padding entries carry no `useOp`.
    #[default]
    #[serde(rename = "ITEM_USE_NONE")]
    None,
    #[serde(rename = "ITEM_USE_ADD_EXP")]
    AddExp,
    #[serde(rename = "ITEM_USE_ADD_WEAPON_EXP")]
    AddWeaponExp,
    #[serde(rename = "ITEM_USE_ADD_RELIQUARY_EXP")]
    AddReliquaryExp,
    #[serde(rename = "ITEM_USE_ADD_ITEM")]
    AddItem,
    #[serde(rename = "ITEM_USE_OPEN_RANDOM_CHEST")]
    OpenRandomChest,
    /// Param 0 is the gadget, made a metre ahead of the current avatar.
    #[serde(rename = "ITEM_USE_MAKE_GADGET")]
    MakeGadget,
    /// Element, then the energy for an avatar of that element and for any other.
    #[serde(rename = "ITEM_USE_ADD_ELEM_ENERGY")]
    AddElemEnergy,
    #[serde(rename = "ITEM_USE_ADD_ALL_ENERGY")]
    AddAllEnergy,
    /// 7.2 only: param 0 is the phlogiston each ball gives.
    #[serde(rename = "ITEM_USE_ADD_PHLOGISTON")]
    AddPhlogiston,
    /// Param 0 is the Kresnik energy each ball gives.
    #[serde(rename = "ITEM_USE_ADD_SNEZHNAYA_ENERGY")]
    AddSnezhnayaEnergy,
    /// Param 0 is the ice creature material each ball gives.
    #[serde(rename = "ITEM_USE_ADD_SNEZHNAYA_ICE_CREATURE_MATERIAL")]
    AddIceCreatureMaterial,
    /// Param 0 is the magnet skill charge each ball gives.
    #[serde(rename = "ITEM_USE_ADD_MAGNET_POWER")]
    AddMagnetPower,
    #[serde(rename = "ITEM_USE_ADD_CUR_STAMINA")]
    AddCurStamina,
    /// Param 0 is the stamina each use adds to the limit.
    #[serde(rename = "ITEM_USE_ADD_PERSIST_STAMINA")]
    AddPersistStamina,
    #[serde(rename = "ITEM_USE_ADD_CUR_HP")]
    AddCurHp,
    #[serde(rename = "ITEM_USE_RELIVE_AVATAR")]
    ReliveAvatar,
    /// The buff, then its time in seconds. Blank takes the buff row's `time`.
    #[serde(rename = "ITEM_USE_ADD_SERVER_BUFF")]
    AddServerBuff,
    /// The item id is the name card's.
    #[serde(rename = "ITEM_USE_GAIN_NAME_CARD")]
    GainNameCard,
    /// The profile picture id.
    #[serde(rename = "ITEM_USE_UNLOCK_PROFILE_PICTURE")]
    UnlockProfilePicture,
    /// The avatar id, its initial level, then its initial promote level. Blanks are defaults.
    #[serde(rename = "ITEM_USE_GAIN_AVATAR")]
    GainAvatar,
    /// Param 0 is a comma list of weapon skin ids.
    #[serde(rename = "ITEM_USE_ADD_WEAPON_SKIN")]
    AddWeaponSkin,
    /// 7.2 only: the trace effect id, the item's own.
    #[serde(rename = "ITEM_USE_UNLOCK_AVATAR_TRACE")]
    UnlockAvatarTrace,
    /// The costume id.
    #[serde(rename = "ITEM_USE_GAIN_COSTUME")]
    GainCostume,
    /// The wind glider id.
    #[serde(rename = "ITEM_USE_GAIN_FLYCLOAK")]
    GainFlycloak,
    /// 7.2 only: the avatar id whose constellation material it turns into.
    #[serde(rename = "ITEM_USE_GAIN_AVATAR_TALENT_MATERIAL")]
    GainAvatarTalentMaterial,
    /// The cook recipe id.
    #[serde(rename = "ITEM_USE_UNLOCK_COOK_RECIPE")]
    UnlockCookRecipe,
    /// The forge id.
    #[serde(rename = "ITEM_USE_UNLOCK_FORGE")]
    UnlockForge,
    /// The combine id.
    #[serde(rename = "ITEM_USE_UNLOCK_COMBINE")]
    UnlockCombine,
    /// The `BooksCodexExcelConfigData` id, not the book's material id.
    #[serde(rename = "ITEM_USE_UNLOCK_CODEX")]
    UnlockCodex,
    /// The realm (home module) id.
    #[serde(rename = "ITEM_USE_UNLOCK_HOME_MODULE")]
    UnlockHomeModule,
    /// The furniture item id, not the formula's config id.
    #[serde(rename = "ITEM_USE_UNLOCK_FURNITURE_FORMULA")]
    UnlockFurnitureFormula,
    /// The furniture suite id.
    #[serde(rename = "ITEM_USE_UNLOCK_FURNITURE_SUITE")]
    UnlockFurnitureSuite,
    /// The home bgm id.
    #[serde(rename = "ITEM_USE_UNLOCK_HOME_BGM")]
    UnlockHomeBgm,
    /// The card id.
    #[serde(rename = "ITEM_USE_GAIN_GCG_CARD")]
    GainGcgCard,
    /// The card id. The face is the `GCGCardFaceExcelConfigData` row whose `itemId` is the item.
    #[serde(rename = "ITEM_USE_GAIN_GCG_CARD_FACE")]
    GainGcgCardFace,
    /// The back is the `GCGDeckBackExcelConfigData` row whose `itemId` is the item.
    #[serde(rename = "ITEM_USE_GAIN_GCG_CARD_BACK")]
    GainGcgCardBack,
    /// The field is the `GCGDeckFieldExcelConfigData` row whose `itemId` is the item.
    #[serde(rename = "ITEM_USE_GAIN_GCG_CARD_FIELD")]
    GainGcgCardField,
    /// 7.2 only: the chain, then the levels each use adds.
    #[serde(rename = "ITEM_USE_ADD_GADGET_CHAIN_LEVEL")]
    AddGadgetChainLevel,
    /// The dungeon play type (0 any), then the seconds each use adds to the run's time limit.
    #[serde(rename = "ITEM_USE_ADD_DUNGEON_COND_TIME")]
    AddDungeonCondTime,
    /// 7.2 only: the pose's own `fetterId`.
    #[serde(rename = "ITEM_USE_UNLOCK_PHOTOGRAPH_POSE")]
    UnlockPhotographPose,
    /// The `ChannellerSlabBuffExcelConfigData` id.
    #[serde(rename = "ITEM_USE_ADD_CHANNELLER_SLAB_BUFF")]
    AddChannellerSlabBuff,
    /// The `AvatarExtraPropExcelConfigData` id. One use per count.
    #[serde(rename = "ITEM_USE_ADD_AVATAR_EXTRA_PROPERTY")]
    AddAvatarExtraProperty,
    /// The var's `RegionalPlayVarType` name, then the amount each use adds.
    #[serde(rename = "ITEM_USE_ADD_REGIONAL_PLAY_VAR")]
    AddRegionalPlayVar,
    /// Param 0 is a comma list of `item:count`. The request's `option_idx` picks one, 1-based.
    #[serde(rename = "ITEM_USE_CHEST_SELECT_ITEM")]
    ChestSelectItem,
    /// The count used at once, then the item it makes and how many.
    #[serde(rename = "ITEM_USE_COMBINE_ITEM")]
    CombineItem,
    /// Param 0 is a comma list of reward ids, picked as `ChestSelectItem` picks.
    #[serde(rename = "ITEM_USE_GRANT_SELECT_REWARD")]
    GrantSelectReward,
    /// Param 0 lists item ids, picked as `ChestSelectItem` picks. One per request, not per use.
    #[serde(rename = "ITEM_USE_ADD_SELECT_ITEM")]
    AddSelectItem,
    /// 7.2 only: param 0 is the music game book theme.
    #[serde(rename = "ITEM_USE_MUSIC_GAME_BOOK_UNLOCK_THEME")]
    MusicGameBookUnlockTheme,
    /// 7.2 only: param 0 is the profile frame.
    #[serde(rename = "ITEM_USE_UNLOCK_PROFILE_FRAME")]
    UnlockProfileFrame,
    /// 7.2 only, the alchemy simulation activity's.
    #[serde(rename = "ITEM_USE_ADD_ALCHEMY_SIM_ITEM")]
    AddAlchemySimItem,
    /// 7.2 only: param 0 is the ice creature's gadget.
    #[serde(rename = "ITEM_USE_UNLOCK_ICE_CREATURE_GADGET")]
    UnlockIceCreatureGadget,
    /// 7.2 only, no params: runs the Welkin card as a purchase would.
    #[serde(rename = "ITEM_USE_GAIN_CARD_PRODUCT")]
    GainCardProduct,
    /// No params: unlocks the running season's paid track as buying it would.
    #[serde(rename = "ITEM_USE_UNLOCK_PAID_BATTLE_PASS_NORMAL")]
    UnlockPaidBattlePassNormal,
    #[serde(other)]
    Other,
}

/// An `itemUse` column without its padding entries.
fn item_uses<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<ItemUse>, D::Error> {
    let mut uses = Vec::<ItemUse>::deserialize(deserializer)?;
    uses.retain(|item_use| item_use.use_op != ItemUseOp::None);

    Ok(uses)
}

/// `BuffExcelConfigData`: one server buff.
///
/// The client applies its ability modifier itself.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BuffRow {
    pub server_buff_id: u32,
    pub server_buff_type: ServerBuffType,
    /// Seconds: below 0 the buff never runs out.
    #[serde(rename = "time")]
    pub time_s: f32,
    /// 0 is no group.
    pub group_id: u32,
    pub is_persistent: bool,
    pub is_del_when_leave_scene: bool,
    pub stack_type: BuffStackType,
}

/// `serverBuffType`.
///
/// The code is what `ServerBuff.server_buff_type` carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ServerBuffType {
    #[default]
    #[serde(rename = "SERVER_BUFF_NONE")]
    None,
    #[serde(rename = "SERVER_BUFF_AVATAR")]
    Avatar,
    #[serde(rename = "SERVER_BUFF_TEAM")]
    Team,
    #[serde(other)]
    Other,
}

impl ServerBuffType {
    pub const fn code(self) -> u32 {
        match self {
            Self::None | Self::Other => 0,
            Self::Avatar => 1,
            Self::Team => 2,
        }
    }
}

/// `stackType`.
///
/// Absent is `BUFF_REFRESH`, the first value of the client's enum.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum BuffStackType {
    #[default]
    #[serde(rename = "BUFF_REFRESH")]
    Refresh,
    #[serde(rename = "BUFF_EXTEND")]
    Extend,
    #[serde(rename = "BUFF_STACK")]
    Stack,
}

/// `ShareCDExcelConfigData`: a cooldown several skills share, picked by `coolDownList` index.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShareCdRow {
    pub id: u32,
    pub cool_down_list: Vec<CoolDown>,
    /// 7.2 only: 3.4 holds one charge.
    pub max_charge_num: u32,
    /// 7.2 keys it `LPIIIIBBFKM`, set on row 20081 alone.
    #[serde(alias = "LPIIIIBBFKM")]
    pub is_use_real_time: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CoolDown {
    #[serde(rename = "coolDownTime")]
    pub cool_down_time_s: f32,
}

/// `ReliquaryExcelConfigData`: the depots a new artifact rolls its main and sub stats from.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliquaryRow {
    pub id: ItemId,
    /// The client's sprite name.
    pub icon: String,
    pub main_prop_depot_id: u32,
    pub append_prop_depot_id: u32,
    /// The sub stats it is created with. Absent means none.
    pub append_prop_num: u32,
    pub gadget_id: GadgetId,
    pub equip_type: EquipType,
    /// Star rarity, 1 to 5, the `rank` of its level rows.
    pub rank_level: u32,
    /// 0 for an artifact in no set.
    pub set_id: u32,
    /// Starts at 1, so 21 is shown as +20.
    pub max_level: u32,
    /// The exp it gives as food, before its own levelled exp.
    pub base_conv_exp: u32,
    /// Each level here rolls one sub stat on reaching it.
    pub add_prop_levels: Vec<u32>,
    pub destroy_rule: DestroyRule,
    /// Pairs with `destroy_return_material_count` by position.
    pub destroy_return_material: Vec<ItemId>,
    pub destroy_return_material_count: Vec<u32>,
}

/// `ReliquaryLevelExcelConfigData`: main stat values by prop type at one rank and level.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliquaryLevelRow {
    pub rank: u32,
    pub level: u32,
    pub exp: u32,
    #[serde(deserialize_with = "add_props")]
    pub add_props: Vec<AddProp>,
}

/// `ReliquarySetExcelConfigData`: bonus `i` is affix `equipAffixId * 10 + i` at `setNeedNum[i]`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliquarySetRow {
    pub set_id: u32,
    pub set_need_num: Vec<u32>,
    pub equip_affix_id: u32,
    /// 1 or 2, for the next pack to seed from 3.4. 0 until then and on newer sets.
    pub guarantee_depot_id: u32,
}

/// `EquipAffixExcelConfigData`, keyed by `affixId`: `id * 10` plus the refinement or set bonus.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EquipAffixRow {
    pub affix_id: u32,
    pub id: u32,
    pub level: u32,
    #[serde(deserialize_with = "add_props")]
    pub add_props: Vec<AddProp>,
    pub open_config: String,
    pub param_list: Vec<f32>,
}

/// `HomeWorldFurnitureExcelConfigData`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FurnitureRow {
    pub id: ItemId,
    /// The client's sprite name.
    pub icon: String,
    pub stack_limit: u32,
    pub special_furniture_type: SpecialFurnitureType,
}

/// `specialFurnitureType`.
///
/// Only the virtual kind is read, which stays out of the bag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum SpecialFurnitureType {
    /// The dump's own spelling.
    #[serde(rename = "VirtualFurnitrue")]
    Virtual,
    #[default]
    #[serde(other)]
    Other,
}

/// `ReliquaryMainPropExcelConfigData`.
///
/// `weight` comes from the server overlay, 0 without a row.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliquaryMainPropRow {
    pub id: u32,
    pub prop_depot_id: u32,
    pub prop_type: FightProp,
    #[serde(skip)]
    pub weight: u32,
}

/// `ReliquaryAffixExcelConfigData`.
///
/// A `group_id` is one sub stat, its rows the roll values.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliquaryAffixRow {
    pub id: u32,
    pub depot_id: u32,
    pub group_id: u32,
    pub prop_type: FightProp,
    pub prop_value: f32,
    /// This and `upgrade_weight` come from the server overlay, 0 without a row.
    #[serde(skip)]
    pub weight: u32,
    #[serde(skip)]
    pub upgrade_weight: u32,
}

/// `ReliquaryPowerupExcelConfigData`: an artifact upgrade's exp multiple.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliquaryPowerupRow {
    pub powerup_multiple: u32,
    /// From the server overlay, 0 without a row. The roll is weighted by it.
    #[serde(skip)]
    pub weight: u32,
}

impl Row for BuffRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.server_buff_id
    }
}

impl Row for ShareCdRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for MaterialRow {
    type Key = ItemId;
    fn key(&self) -> ItemId {
        self.id
    }
}

impl Row for ReliquaryRow {
    type Key = ItemId;
    fn key(&self) -> ItemId {
        self.id
    }
}

impl Row for ReliquaryLevelRow {
    type Key = (u32, u32);
    fn key(&self) -> (u32, u32) {
        (self.rank, self.level)
    }
}

impl Row for ReliquarySetRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.set_id
    }
}

impl Row for EquipAffixRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.affix_id
    }
}

impl Row for FurnitureRow {
    type Key = ItemId;
    fn key(&self) -> ItemId {
        self.id
    }
}

impl Row for ReliquaryMainPropRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for ReliquaryAffixRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// One `ConstValueExcelConfigData` row: a name and six string slots, unused ones `""`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConstValueRow {
    pub name: String,
    pub value: Vec<String>,
}

/// The client's named constants, looked up by name.
#[derive(Debug, Default)]
pub struct ConstValues {
    by_name: BTreeMap<String, Vec<String>>,
}

/// Slot 0 the minimum sample window in ms, slots 1 to 5 the limits of move types 0 to 4.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeedLimits {
    pub min_window_ms: u32,
    pub limits: [f32; 5],
}

const MOVE_SPEED_CHECK_PARAM: &str = "CONST_VALUE_MOVE_SPEED_CHECK_PARAM";

impl ConstValues {
    pub fn from_rows(path: &str, rows: Vec<ConstValueRow>) -> Result<Self, PackError> {
        let mut by_name = BTreeMap::new();
        for (row, ConstValueRow { name, value }) in rows.into_iter().enumerate() {
            if by_name.contains_key(&name) {
                return Err(PackError::DuplicateKey { path: path.to_owned(), row, key: name });
            }
            by_name.insert(name, value);
        }

        Ok(Self { by_name })
    }

    pub fn get(&self, name: &str) -> Option<&[String]> {
        self.by_name.get(name).map(Vec::as_slice)
    }

    /// First slot parsed.
    ///
    /// `None` when missing or not a number.
    pub fn u32(&self, name: &str) -> Option<u32> {
        self.u32_at(name, 0)
    }

    /// Slot `slot` parsed.
    ///
    /// `None` when missing or not a number.
    pub fn u32_at(&self, name: &str, slot: usize) -> Option<u32> {
        self.get(name)?.get(slot)?.parse().ok()
    }

    /// `CONST_VALUE_MOVE_SPEED_CHECK_PARAM`.
    ///
    /// `None` unless all six slots parse.
    pub fn speed_limits(&self) -> Option<SpeedLimits> {
        let slots = self.get(MOVE_SPEED_CHECK_PARAM)?;
        let mut limits = [0.0; 5];
        for (limit, slot) in limits.iter_mut().zip(slots.get(1..6)?) {
            *limit = slot.parse().ok()?;
        }

        Some(SpeedLimits {
            min_window_ms: self.u32(MOVE_SPEED_CHECK_PARAM)?,
            limits,
        })
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: &str = r#"[
        {"name": "CONST_VALUE_GAME_TIME_PER_DAY", "value": ["24", "", "", "", "", ""]},
        {"name": "CONST_VALUE_INIT_GAME_TIME", "value": ["7.31", "", "", "", "", ""]},
        {"name": "CONST_VALUE_MOVE_SPEED_CHECK_PARAM",
         "value": ["1000", "40", "40", "40", "40", "40"]},
        {"name": "CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM",
         "value": ["3", "0.5", "3:133002259", "", "", ""]}
    ]"#;

    fn values(json: &str) -> ConstValues {
        ConstValues::from_rows(
            "ConstValueExcelConfigData.json",
            serde_json::from_str(json).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn const_values_look_up_by_name_and_parse_the_first_slot() {
        let values = values(ROWS);

        assert_eq!(values.u32("CONST_VALUE_GAME_TIME_PER_DAY"), Some(24));
        assert_eq!(values.get("CONST_VALUE_INIT_GAME_TIME").unwrap()[0], "7.31");
        assert_eq!(values.u32("CONST_VALUE_INIT_GAME_TIME"), None);
        assert_eq!(values.u32("CONST_VALUE_ABSENT"), None);
    }

    #[test]
    fn const_values_parse_a_later_slot() {
        let values = values(ROWS);
        let weekly = "CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM";

        assert_eq!(values.u32_at(weekly, 0), Some(3));
        assert_eq!(values.get(weekly).unwrap()[2], "3:133002259");
        assert_eq!(values.u32_at(weekly, 2), None);
        assert_eq!(values.u32_at(weekly, 3), None);
        assert_eq!(values.u32_at(weekly, 6), None);
        assert_eq!(values.u32_at(MOVE_SPEED_CHECK_PARAM, 5), Some(40));
    }

    #[test]
    fn speed_limits_read_the_window_then_five_limits() {
        let limits = values(ROWS).speed_limits();

        assert_eq!(
            limits,
            Some(SpeedLimits { min_window_ms: 1000, limits: [40.0; 5] })
        );
    }

    #[test]
    fn speed_limits_take_the_window_first_then_one_limit_per_move_type() {
        let distinct = r#"[{"name": "CONST_VALUE_MOVE_SPEED_CHECK_PARAM",
                            "value": ["1000", "11", "12", "13", "14", "15"]}]"#;
        let limits = values(distinct).speed_limits();
        let by_move_type = [11.0, 12.0, 13.0, 14.0, 15.0];
        assert_eq!(
            limits,
            Some(SpeedLimits { min_window_ms: 1000, limits: by_move_type })
        );
    }

    #[test]
    fn speed_limits_need_all_six_slots() {
        let short = r#"[{"name": "CONST_VALUE_MOVE_SPEED_CHECK_PARAM",
                         "value": ["1000", "40", "40", "40", "40", ""]}]"#;

        assert_eq!(values(short).speed_limits(), None);
        assert_eq!(values("[]").speed_limits(), None);
    }

    #[test]
    fn a_material_row_reads_its_type_stack_limit_and_use_on_gain() {
        let rows: Vec<MaterialRow> = serde_json::from_str(
            r#"[{"id": 104013, "itemType": "ITEM_MATERIAL", "stackLimit": 99999,
                 "materialType": "MATERIAL_WEAPON_EXP_STONE", "gadgetId": 70600033},
                {"id": 202, "itemType": "ITEM_VIRTUAL"},
                {"id": 1101, "itemType": "ITEM_MATERIAL", "stackLimit": 1, "useOnGain": true},
                {"id": 7, "itemType": "ITEM_FROM_A_LATER_CLIENT"}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].key(), ItemId(104013));
        assert_eq!(rows[0].item_type, ItemType::Material);
        assert_eq!((rows[0].stack_limit, rows[0].use_on_gain), (99999, false));
        assert_eq!(
            (rows[1].item_type, rows[1].stack_limit),
            (ItemType::Virtual, 0)
        );
        assert!(rows[2].use_on_gain);
        assert_eq!(rows[3].item_type, ItemType::Unknown);
    }

    #[test]
    fn energy_item_uses_read_their_ops_and_keep_their_params() {
        let rows: Vec<MaterialRow> = serde_json::from_str(
            r#"[{"id": 2017, "itemUse": [{"useOp": "ITEM_USE_ADD_ELEM_ENERGY",
                                          "useParam": ["1", "3", "1", "", ""]}, {}]},
                {"id": 2024, "itemUse": [{"useOp": "ITEM_USE_ADD_ALL_ENERGY",
                                          "useParam": ["2", "", "", "", ""]}]},
                {"id": 2030, "itemUse": [{"useOp": "ITEM_USE_ADD_PHLOGISTON",
                                          "useParam": ["20"]}]}]"#,
        )
        .unwrap();
        let ops: Vec<ItemUseOp> = rows.iter().map(|row| row.item_use[0].use_op).collect();
        assert_eq!(
            ops,
            [
                ItemUseOp::AddElemEnergy,
                ItemUseOp::AddAllEnergy,
                ItemUseOp::AddPhlogiston
            ]
        );
        assert_eq!(rows[0].item_use.len(), 1);
        assert_eq!(rows[0].item_use[0].use_param[..3], ["1", "3", "1"]);
    }

    #[test]
    fn a_material_row_reads_its_drop_gadget_split_flag_and_material_type() {
        let rows: Vec<MaterialRow> = serde_json::from_str(
            r#"[{"id": 101001, "itemType": "ITEM_MATERIAL", "materialType": "MATERIAL_EXCHANGE",
                 "gadgetId": 70560002, "isSplitDrop": true},
                {"id": 145, "itemType": "ITEM_VIRTUAL", "materialType": "MATERIAL_FAKE_ABSORBATE",
                 "gadgetId": 70590029},
                {"id": 101301, "itemType": "ITEM_MATERIAL", "materialType": "MATERIAL_WOOD"},
                {"id": 131, "itemType": "ITEM_VIRTUAL"},
                {"id": 1021, "itemType": "ITEM_MATERIAL", "materialType": "MATERIAL_AVATAR"}]"#,
        )
        .unwrap();
        let read = |row: &MaterialRow| (row.gadget_id, row.is_split_drop, row.material_type);
        assert_eq!(
            read(&rows[0]),
            (GadgetId(70560002), true, MaterialType::Exchange)
        );
        assert_eq!(
            read(&rows[1]),
            (GadgetId(70590029), false, MaterialType::FakeAbsorbate)
        );
        assert_eq!(read(&rows[2]), (GadgetId(0), false, MaterialType::Wood));
        assert_eq!(read(&rows[3]), (GadgetId(0), false, MaterialType::Other));
        assert_eq!(read(&rows[4]), (GadgetId(0), false, MaterialType::Avatar));
        assert!(rows.iter().all(|row| row.auto_enter_bag.is_none()));
    }

    #[test]
    fn a_material_type_carries_its_3_4_code_and_an_unknown_name_none() {
        let types: Vec<MaterialType> = serde_json::from_str(
            r#"["MATERIAL_FISH_ROD", "MATERIAL_GCG_CARD", "MATERIAL_EXCHANGE", "MATERIAL_LATER"]"#,
        )
        .unwrap();
        let codes: Vec<Option<u32>> = types.into_iter().map(MaterialType::code).collect();

        assert_eq!(codes, [Some(33), Some(42), Some(4), None]);
    }

    /// The 7.2 client's `MaterialType` past 3.4's, in its declaration order.
    const POST_3_4_CODES: [(&str, u32); 47] = [
        ("MATERIAL_QUEST_EVENT_BOOK", 49),
        ("MATERIAL_PROFILE_PICTURE", 50),
        ("MATERIAL_RAINBOW_PRINCE_HAND_BOOK", 51),
        ("MATERIAL_PHOTO_DISPLAY_BOOK", 52),
        ("MATERIAL_REMUS_MUSIC_BOX", 4601),
        ("MATERIAL_GREATEFESTIVALV2_INVITE", 4602),
        ("MATERIAL_PHOTOGRAPH_POSE", 53),
        ("MATERIAL_AVATAR_TRACE", 54),
        ("MATERIAL_PHOTOV5_HAND_BOOK", 55),
        ("MATERIAL_FIRE_MASTER_AVATAR_TALENT_ITEM", 56),
        ("MATERIAL_MUSIC_GAME_BOOK_THEME", 57),
        ("MATERIAL_CHEST_BATCH_USE_WITH_GROUP", 58),
        ("MATERIAL_NATLAN_RELATION_A", 59),
        ("MATERIAL_NATLAN_RELATION_B", 60),
        ("MATERIAL_NATLAN_RACE_ALBUM", 61),
        ("MATERIAL_NATLAN_RACE_ENVELOPE", 62),
        ("MATERIAL_LANV5_PAIMON_GREETING_CARD", 63),
        ("MATERIAL_QUEST_ALBUM", 64),
        ("MATERIAL_MIKAWA_FLOWER_INVITE", 65),
        ("MATERIAL_WEAPON_SKIN", 66),
        ("MATERIAL_HOLIDAY_MEMORY_BOOK", 67),
        ("MATERIAL_PHOTOV6_HAND_BOOK", 68),
        ("MATERIAL_ROBO_GIFT", 69),
        ("MATERIAL_HOLIDAY_RESORT_INVITE", 70),
        ("MATERIAL_AGENT_RECON_PHOTO", 71),
        ("MATERIAL_RARE_GROWTH_MATERIAL", 72),
        ("MATERIAL_AVATAR_TALENT_MATERIAL", 73),
        ("MATERIAL_PROFILE_FRAME", 74),
        ("MATERIAL_CLUE_SHOP_HANDBOOK", 75),
        ("MATERIAL_MOON_NIGHT_CARD", 76),
        ("MATERIAL_MAGIC_STORY_BOOK", 77),
        ("MATERIAL_BRONZE_CARRIAGE_BOX", 78),
        ("MATERIAL_BEYOND_COSTUME_SELECTABLE_CHEST", 79),
        ("MATERIAL_BUBBLE_DRAMA_INVITE", 80),
        ("MATERIAL_NATURALIST_CODEX", 81),
        ("MATERIAL_SUMERU_ADVENTURE_GLOSSARY", 82),
        ("MATERIAL_MARIONETTE_TEA_TIME_INVITE", 83),
        ("MATERIAL_ODETTE_QUEST_MANGA_BOOK", 84),
        ("MATERIAL_ODETTE_QUEST_PHOTO_BOOK", 85),
        ("MATERIAL_ZDAQ_BOOK_PHOTO", 86),
        ("MATERIAL_TPS_ACCESSORY", 87),
        ("MATERIAL_TPS_CLOAK_UPGRADE", 88),
        ("MATERIAL_LUNARITEV2_INVITE", 89),
        ("MATERIAL_VESNA_FASHION", 90),
        ("MATERIAL_VODYANITSA_OUTLOOK", 91),
        ("MATERIAL_WORKER_NOTEBOOK", 92),
        ("MATERIAL_CHANGE_ORNAMENT", 93),
    ];

    #[test]
    fn a_post_3_4_material_type_carries_the_7_2_client_s_code() {
        for (name, code) in POST_3_4_CODES {
            let material_type: MaterialType = serde_json::from_value(name.into()).unwrap();

            assert_eq!(material_type.code(), Some(code), "{name}");
        }
    }

    #[test]
    fn a_material_row_reads_its_rank_level() {
        let rows: Vec<MaterialRow> = serde_json::from_str(
            r#"[{"id": 1022, "materialType": "MATERIAL_AVATAR", "rankLevel": 5},
                {"id": 131, "itemType": "ITEM_VIRTUAL"}]"#,
        )
        .unwrap();

        assert_eq!((rows[0].rank_level, rows[1].rank_level), (5, 0));
    }

    #[test]
    fn a_material_row_reads_its_reading_set_under_its_excel_spelling() {
        let rows: Vec<MaterialRow> = serde_json::from_str(
            r#"[{"id": 100178, "materialType": "MATERIAL_QUEST", "setID": 3},
                {"id": 101001}]"#,
        )
        .unwrap();

        assert_eq!((rows[0].set_id, rows[1].set_id), (3, 0));
    }

    #[test]
    fn a_material_row_reads_auto_enter_bag_under_its_3_4_name() {
        let rows: Vec<MaterialRow> = serde_json::from_str(
            r#"[{"id": 221001, "autoEnterBag": true}, {"id": 101001, "autoEnterBag": false}]"#,
        )
        .unwrap();
        let read: Vec<_> = rows.iter().map(|row| row.auto_enter_bag).collect();
        assert_eq!(read, [Some(true), Some(false)]);
    }

    #[test]
    fn a_material_row_reads_its_global_item_limit_and_absent_means_0() {
        let rows: Vec<MaterialRow> =
            serde_json::from_str(r#"[{"id": 101501, "globalItemLimit": 10}, {"id": 101001}]"#)
                .unwrap();

        assert_eq!(
            (rows[0].global_item_limit, rows[1].global_item_limit),
            (10, 0)
        );
    }

    #[test]
    fn a_material_row_reads_is_force_get_hint_and_defaults_it_off() {
        let rows: Vec<MaterialRow> =
            serde_json::from_str(r#"[{"id": 210001, "isForceGetHint": true}, {"id": 340000}]"#)
                .unwrap();

        assert_eq!(
            (rows[0].is_force_get_hint, rows[1].is_force_get_hint),
            (true, false)
        );
    }

    #[test]
    fn reliquary_rows_read_their_depots_and_sub_stat_count() {
        let rows: Vec<ReliquaryRow> = serde_json::from_str(
            r#"[{"id": 81544, "mainPropDepotId": 4000, "appendPropDepotId": 501,
                 "appendPropNum": 4, "rankLevel": 5, "equipType": "EQUIP_BRACER",
                 "gadgetId": 70600043},
                {"id": 20002, "mainPropDepotId": 2000, "appendPropDepotId": 101}]"#,
        )
        .unwrap();
        let read = |row: &ReliquaryRow| {
            (
                row.id,
                row.main_prop_depot_id,
                row.append_prop_depot_id,
                row.append_prop_num,
            )
        };

        assert_eq!(read(&rows[0]), (ItemId(81544), 4000, 501, 4));
        assert_eq!(read(&rows[1]), (ItemId(20002), 2000, 101, 0));
        assert_eq!(rows[0].gadget_id, GadgetId(70600043));
        assert_eq!(rows[1].gadget_id, GadgetId(0));
    }

    #[test]
    fn reliquary_rows_read_their_max_level_food_exp_and_sub_stat_levels() {
        let rows: Vec<ReliquaryRow> = serde_json::from_str(
            r#"[{"id": 81514, "maxLevel": 21, "baseConvExp": 3780,
                 "addPropLevels": [5, 9, 13, 17, 21]}]"#,
        )
        .unwrap();
        assert_eq!((rows[0].max_level, rows[0].base_conv_exp), (21, 3780));
        assert_eq!(rows[0].add_prop_levels, [5, 9, 13, 17, 21]);
    }

    #[test]
    fn upgrade_material_ops_are_read_by_name() {
        let rows: Vec<MaterialRow> = serde_json::from_str(
            r#"[{"id": 104013, "itemUse": [
                    {"useOp": "ITEM_USE_ADD_WEAPON_EXP", "useParam": ["10000", ""]},
                    {"useParam": ["", ""]}]},
                {"id": 105003, "itemUse": [
                    {"useOp": "ITEM_USE_ADD_RELIQUARY_EXP", "useParam": ["2500"]}]}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].item_use.len(), 1);
        assert_eq!(rows[0].item_use[0].use_op, ItemUseOp::AddWeaponExp);
        assert_eq!(rows[1].item_use[0].use_op, ItemUseOp::AddReliquaryExp);
    }

    #[test]
    fn main_prop_and_affix_rows_read_their_depot_and_prop_with_no_weight() {
        let main: Vec<ReliquaryMainPropRow> = serde_json::from_str(
            r#"[{"id": 10002, "propDepotId": 1000, "propType": "FIGHT_PROP_HP_PERCENT",
                 "affixName": "Reliquary_Main_Affix_STRONG", "weight": 1334}]"#,
        )
        .unwrap();
        let main = &main[0];
        assert_eq!(
            (main.key(), main.prop_depot_id, main.prop_type, main.weight),
            (10002, 1000, FightProp::HpPercent, 0)
        );

        let affix: Vec<ReliquaryAffixRow> = serde_json::from_str(
            r#"[{"id": 501024, "depotId": 501, "groupId": 2, "propType": "FIGHT_PROP_HP",
                 "propValue": 298.75}]"#,
        )
        .unwrap();
        let affix = &affix[0];
        assert_eq!(
            (affix.key(), affix.depot_id, affix.group_id, affix.prop_type),
            (501024, 501, 2, FightProp::Hp)
        );
        assert_eq!((affix.weight, affix.upgrade_weight), (0, 0));
    }

    #[test]
    fn a_furniture_row_reads_its_stack_limit() {
        let rows: Vec<FurnitureRow> = serde_json::from_str(
            r#"[{"id": 369101, "itemType": "ITEM_FURNITURE", "stackLimit": 9999, "comfort": 100}]"#,
        )
        .unwrap();
        assert_eq!((rows[0].id, rows[0].stack_limit), (ItemId(369101), 9999));
        assert_eq!(rows[0].special_furniture_type, SpecialFurnitureType::Other);
    }

    #[test]
    fn a_furniture_row_reads_the_virtual_kind_and_folds_the_others() {
        let rows: Vec<FurnitureRow> = serde_json::from_str(
            r#"[{"id": 376102, "specialFurnitureType": "VirtualFurnitrue"},
                {"id": 363101, "specialFurnitureType": "NPC"}]"#,
        )
        .unwrap();
        let kinds: Vec<_> = rows.iter().map(|row| row.special_furniture_type).collect();
        assert_eq!(
            kinds,
            [SpecialFurnitureType::Virtual, SpecialFurnitureType::Other]
        );
    }

    #[test]
    fn a_duplicate_const_name_names_file_and_row() {
        let rows = r#"[{"name": "A", "value": ["1"]}, {"name": "A", "value": ["2"]}]"#;

        let error = ConstValues::from_rows(
            "ConstValueExcelConfigData.json",
            serde_json::from_str(rows).unwrap(),
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "ConstValueExcelConfigData.json: row 1: duplicate key A"
        );
    }

    #[test]
    fn an_exp_book_reads_its_one_use_and_drops_the_padding_uses() {
        let row: MaterialRow = serde_json::from_str(
            r#"{"id": 104003, "itemType": "ITEM_MATERIAL", "materialType": "MATERIAL_EXP_FRUIT",
                "itemUse": [{"useOp": "ITEM_USE_ADD_EXP", "useParam": ["20000", "", "", "", ""]},
                            {"useParam": ["", "", ""]}, {"useParam": ["", ""]}]}"#,
        )
        .unwrap();
        let ore: MaterialRow = serde_json::from_str(
            r#"{"id": 104300, "materialType": "MATERIAL_RARE_GROWTH_MATERIAL",
                "itemUse": [{"useOp": "ITEM_USE_NOT_BUILT", "useParam": ["1"]}]}"#,
        )
        .unwrap();

        assert_eq!(row.material_type, MaterialType::ExpFruit);
        assert_eq!(row.item_use.len(), 1);
        assert_eq!(row.item_use[0].use_op, ItemUseOp::AddExp);
        assert_eq!(row.item_use[0].use_param[0], "20000");
        assert_eq!(ore.material_type, MaterialType::RareGrowthMaterial);
        assert_eq!(ore.item_use[0].use_op, ItemUseOp::Other);
    }

    #[test]
    fn a_food_reads_its_use_count_target_cooldown_and_satiation() {
        let food: MaterialRow = serde_json::from_str(
            r#"{"id": 108034, "itemUse": [{"useOp": "ITEM_USE_ADD_CUR_STAMINA", "useParam": ["40"]}],
                "maxUseCount": 1, "useTarget": "ITEM_USE_TARGET_CUR_TEAM", "cdGroup": 98,
                "cdTime": 300, "useLevel": 5, "satiationParams": [30, 3000]}"#,
        )
        .unwrap();
        let bare: MaterialRow = serde_json::from_str(r#"{"id": 104013}"#).unwrap();

        assert_eq!(food.item_use[0].use_op, ItemUseOp::AddCurStamina);
        assert_eq!((food.max_use_count, food.use_level), (1, 5));
        assert_eq!(food.use_target, ItemUseTarget::CurTeam);
        assert_eq!((food.cd_group, food.cd_time_s), (98, 300));
        assert_eq!(food.satiation_params, [30.0, 3000.0]);
        assert_eq!(bare.use_target, ItemUseTarget::None);
        assert!(bare.satiation_params.is_empty());
    }

    #[test]
    fn a_quest_hp_item_reads_its_add_cur_hp_op() {
        let row: MaterialRow = serde_json::from_str(
            r#"{"id": 100145, "itemUse": [{"useOp": "ITEM_USE_ADD_CUR_HP", "useParam": ["0"]}],
                "maxUseCount": 1, "useTarget": "ITEM_USE_TARGET_CUR_TEAM"}"#,
        )
        .unwrap();

        assert_eq!(row.item_use[0].use_op, ItemUseOp::AddCurHp);
        assert_eq!(row.use_target, ItemUseTarget::CurTeam);
    }

    #[test]
    fn a_chain_item_reads_its_gadget_chain_op() {
        let row: MaterialRow = serde_json::from_str(
            r#"{"id": 121615, "itemUse": [
                {"useOp": "ITEM_USE_ADD_GADGET_CHAIN_LEVEL", "useParam": ["100010", "1", ""]},
                {"useOp": "ITEM_USE_UPGRADE_ITEM", "useParam": ["121616", "121630", "1"]}]}"#,
        )
        .unwrap();

        assert_eq!(row.item_use[0].use_op, ItemUseOp::AddGadgetChainLevel);
        assert_eq!(row.item_use[0].use_param[..2], ["100010", "1"]);
        assert_eq!(row.item_use[1].use_op, ItemUseOp::Other);
    }

    #[test]
    fn a_gadget_item_reads_its_make_gadget_op() {
        let row: MaterialRow = serde_json::from_str(
            r#"{"id": 100225, "materialType": "MATERIAL_CONSUME", "itemUse": [
                {"useOp": "ITEM_USE_MAKE_GADGET", "useParam": ["70300080", "", "", "", ""]}]}"#,
        )
        .unwrap();

        assert_eq!(row.item_use[0].use_op, ItemUseOp::MakeGadget);
        assert_eq!(row.item_use[0].use_param[0], "70300080");
    }

    #[test]
    fn the_7_2_only_unlock_ops_read_as_their_own_ops() {
        let ops = [
            ("ITEM_USE_MUSIC_GAME_BOOK_UNLOCK_THEME", 319001),
            ("ITEM_USE_UNLOCK_PROFILE_FRAME", 216001),
            ("ITEM_USE_ADD_ALCHEMY_SIM_ITEM", 120815),
            ("ITEM_USE_UNLOCK_ICE_CREATURE_GADGET", 121713),
        ];
        let read = |(op, id)| {
            let json = format!(
                r#"{{"id": {id}, "useOnGain": true, "itemUse": [{{"useOp": "{op}",
                    "useParam": ["1", "", "", "", ""]}}]}}"#
            );
            let row: MaterialRow = serde_json::from_str(&json).unwrap();

            row.item_use[0].use_op
        };

        let read_ops = ops.map(read);

        let expected = [
            ItemUseOp::MusicGameBookUnlockTheme,
            ItemUseOp::UnlockProfileFrame,
            ItemUseOp::AddAlchemySimItem,
            ItemUseOp::UnlockIceCreatureGadget,
        ];
        assert_eq!(read_ops, expected);
    }

    #[test]
    fn a_light_stone_energy_material_reads_its_regional_play_var_op() {
        let row: MaterialRow = serde_json::from_str(
            r#"{"id": 101713, "useOnGain": true, "materialType": "MATERIAL_CONSUME",
                "itemUse": [{"useOp": "ITEM_USE_ADD_REGIONAL_PLAY_VAR",
                "useParam": ["LightStoneEnergy", "1", "", "", ""]}]}"#,
        )
        .unwrap();
        assert_eq!(row.item_use[0].use_op, ItemUseOp::AddRegionalPlayVar);
        assert_eq!(row.item_use[0].use_param[..2], ["LightStoneEnergy", "1"]);
    }

    #[test]
    fn selector_chests_read_their_ops_and_keep_their_option_lists() {
        let rows: Vec<MaterialRow> = serde_json::from_str(
            r#"[{"id": 115013, "materialType": "MATERIAL_CHEST_BATCH_USE",
                 "itemUse": [{"useOp": "ITEM_USE_CHEST_SELECT_ITEM",
                 "useParam": ["104112:1,104122:1,104132:1", "", "", "", ""]}]},
                {"id": 116004, "materialType": "MATERIAL_SELECTABLE_CHEST",
                 "itemUse": [{"useOp": "ITEM_USE_GRANT_SELECT_REWARD",
                 "useParam": ["750000,750001,750002", "", "", "", ""]}]},
                {"id": 116002, "materialType": "MATERIAL_SELECTABLE_CHEST",
                 "itemUse": [{"useOp": "ITEM_USE_ADD_SELECT_ITEM",
                 "useParam": ["11435,12435,14435", "", "", "", ""]}]}]"#,
        )
        .unwrap();

        let ops: Vec<ItemUseOp> = rows.iter().map(|row| row.item_use[0].use_op).collect();
        assert_eq!(
            ops,
            [
                ItemUseOp::ChestSelectItem,
                ItemUseOp::GrantSelectReward,
                ItemUseOp::AddSelectItem
            ]
        );
        assert_eq!(
            rows[0].item_use[0].use_param[0],
            "104112:1,104122:1,104132:1"
        );
        assert_eq!(rows[0].use_target, ItemUseTarget::None);
    }

    #[test]
    fn a_stamina_limit_material_reads_its_persist_stamina_op() {
        let row: MaterialRow = serde_json::from_str(
            r#"{"id": 106000, "useTarget": "ITEM_USE_TARGET_CUR_TEAM",
                "itemUse": [{"useOp": "ITEM_USE_ADD_PERSIST_STAMINA",
                "useParam": ["20", "", "", "", ""]}]}"#,
        )
        .unwrap();

        assert_eq!(row.item_use[0].use_op, ItemUseOp::AddPersistStamina);
        assert_eq!(row.item_use[0].use_param[0], "20");
    }

    #[test]
    fn a_slab_buff_material_reads_its_buff_op() {
        let row: MaterialRow = serde_json::from_str(
            r#"{"id": 200241, "useOnGain": true, "materialType": "MATERIAL_CHANNELLER_SLAB_BUFF",
                "itemUse": [{"useOp": "ITEM_USE_ADD_CHANNELLER_SLAB_BUFF",
                "useParam": ["38", "", "", "", ""]}, {"useParam": ["", "", ""]}]}"#,
        )
        .unwrap();

        assert_eq!(row.item_use[0].use_op, ItemUseOp::AddChannellerSlabBuff);
        assert_eq!(row.item_use[0].use_param[0], "38");
    }

    #[test]
    fn a_maze_time_item_reads_its_dungeon_cond_time_op() {
        let row: MaterialRow = serde_json::from_str(
            r#"{"id": 2026, "useOnGain": true, "materialType": "MATERIAL_ADSORBATE",
                "itemUse": [{"useOp": "ITEM_USE_ADD_DUNGEON_COND_TIME",
                "useParam": ["1", "20", "", "", ""]}, {"useParam": ["", "", ""]}]}"#,
        )
        .unwrap();

        assert_eq!(row.item_use.len(), 1);
        assert_eq!(row.item_use[0].use_op, ItemUseOp::AddDungeonCondTime);
        assert_eq!(row.item_use[0].use_param[..2], ["1", "20"]);
    }

    #[test]
    fn a_weapon_skin_item_reads_its_skin_list_op() {
        let row: MaterialRow = serde_json::from_str(
            r#"{"id": 341801, "useOnGain": true, "materialType": "MATERIAL_WEAPON_SKIN",
                "itemUse": [{"useOp": "ITEM_USE_ADD_WEAPON_SKIN", "useParam": ["380001", ""]},
                {"useParam": ["", "", ""]}]}"#,
        )
        .unwrap();

        assert_eq!(row.item_use.len(), 1);
        assert_eq!(row.item_use[0].use_op, ItemUseOp::AddWeaponSkin);
        assert_eq!(row.item_use[0].use_param[0], "380001");
    }

    #[test]
    fn a_photograph_pose_item_reads_its_unlock_op() {
        let row: MaterialRow = serde_json::from_str(
            r#"{"id": 318001, "useOnGain": true, "materialType": "MATERIAL_PHOTOGRAPH_POSE",
                "itemUse": [{"useOp": "ITEM_USE_UNLOCK_PHOTOGRAPH_POSE",
                             "useParam": ["12304", "", "", "", ""]},
                {"useParam": ["", "", ""]}, {"useParam": ["", ""]}]}"#,
        )
        .unwrap();

        assert_eq!(row.item_use.len(), 1);
        assert_eq!(row.item_use[0].use_op, ItemUseOp::UnlockPhotographPose);
        assert_eq!(row.item_use[0].use_param[0], "12304");
    }

    #[test]
    fn a_trace_effect_item_reads_its_unlock_op() {
        let row: MaterialRow = serde_json::from_str(
            r#"{"id": 215006, "useOnGain": true, "materialType": "MATERIAL_AVATAR_TRACE",
                "itemUse": [{"useOp": "ITEM_USE_UNLOCK_AVATAR_TRACE",
                             "useParam": ["215006", "", "", "", ""]},
                {"useParam": ["", "", ""]}]}"#,
        )
        .unwrap();

        assert_eq!(row.item_use.len(), 1);
        assert_eq!(row.item_use[0].use_op, ItemUseOp::UnlockAvatarTrace);
        assert_eq!(row.item_use[0].use_param[0], "215006");
    }

    #[test]
    fn recipe_and_formula_items_read_their_unlock_ops() {
        let rows: Vec<MaterialRow> = serde_json::from_str(
            r#"[{"id": 109101, "itemUse": [{"useOp": "ITEM_USE_UNLOCK_COOK_RECIPE",
                                            "useParam": ["1001", "", "", "", ""]}]},
                {"id": 100865, "itemUse": [{"useOp": "ITEM_USE_UNLOCK_FORGE",
                                            "useParam": ["15004", "", "", "", ""]}]},
                {"id": 221001, "itemUse": [{"useOp": "ITEM_USE_UNLOCK_COMBINE",
                                            "useParam": ["22001", "", "", "", ""]}]}]"#,
        )
        .unwrap();

        let ops: Vec<ItemUseOp> = rows.iter().map(|row| row.item_use[0].use_op).collect();
        assert_eq!(
            ops,
            [
                ItemUseOp::UnlockCookRecipe,
                ItemUseOp::UnlockForge,
                ItemUseOp::UnlockCombine
            ]
        );
        assert_eq!(rows[1].item_use[0].use_param[0], "15004");
    }

    #[test]
    fn a_book_reads_the_unlock_codex_op() {
        let row: MaterialRow = serde_json::from_str(
            r#"{"id": 100178, "itemUse": [{"useOp": "ITEM_USE_UNLOCK_CODEX",
                "useParam": ["50001001", "", "", "", ""]}, {"useParam": ["", "", ""]},
                {"useParam": ["", ""]}], "useOnGain": true}"#,
        )
        .unwrap();

        assert_eq!(row.item_use.len(), 1);
        assert_eq!(row.item_use[0].use_op, ItemUseOp::UnlockCodex);
        assert_eq!(row.item_use[0].use_param[0], "50001001");
        assert!(row.use_on_gain);
    }

    #[test]
    fn dishes_read_the_relive_and_server_buff_ops() {
        let row: MaterialRow = serde_json::from_str(
            r#"{"id": 108005, "itemUse": [{"useOp": "ITEM_USE_RELIVE_AVATAR", "useParam": [""]},
                {"useOp": "ITEM_USE_ADD_SERVER_BUFF", "useParam": ["200102", "", ""]},
                {"useParam": ["", ""]}], "useTarget": "ITEM_USE_TARGET_SPECIFY_DEAD_AVATAR"}"#,
        )
        .unwrap();

        let ops: Vec<_> = row
            .item_use
            .iter()
            .map(|item_use| item_use.use_op)
            .collect();
        assert_eq!(ops, [ItemUseOp::ReliveAvatar, ItemUseOp::AddServerBuff]);
        assert_eq!(row.use_target, ItemUseTarget::SpecifyDeadAvatar);
    }

    #[test]
    fn a_buff_row_reads_its_type_time_group_and_stack_type() {
        let row: BuffRow = serde_json::from_str(
            r#"{"abilityName": "Def_Team", "groupId": 12, "isPersistent": true,
                "modifierName": "SERVER_Shield_Team_Modifier_lv4_1", "serverBuffId": 150401,
                "serverBuffType": "SERVER_BUFF_TEAM", "time": 300.0, "stackType": "BUFF_STACK"}"#,
        )
        .unwrap();
        let bare: BuffRow = serde_json::from_str(
            r#"{"serverBuffId": 1, "serverBuffType": "SERVER_BUFF_AVATAR", "time": -1.0,
                "isDelWhenLeaveScene": true}"#,
        )
        .unwrap();

        assert_eq!(row.key(), 150401);
        assert_eq!(
            (row.server_buff_type, row.server_buff_type.code()),
            (ServerBuffType::Team, 2)
        );
        assert_eq!(
            (row.time_s, row.group_id, row.is_persistent),
            (300.0, 12, true)
        );
        assert_eq!(row.stack_type, BuffStackType::Stack);
        assert_eq!(bare.server_buff_type.code(), 1);
        assert_eq!((bare.time_s, bare.group_id), (-1.0, 0));
        assert_eq!(bare.stack_type, BuffStackType::Refresh);
        assert!(bare.is_del_when_leave_scene && !bare.is_persistent);
    }

    #[test]
    fn a_share_cd_row_reads_its_list_and_real_time_flag() {
        let row: ShareCdRow = serde_json::from_str(
            r#"{"LPIIIIBBFKM": true, "coolDownList": [{"coolDownTime": 300.0, "token": 1},
                {"coolDownTime": 300.0}], "id": 20081, "maxChargeNum": 1}"#,
        )
        .unwrap();
        let bare: ShareCdRow =
            serde_json::from_str(r#"{"coolDownList": [{"coolDownTime": 4.0}, {}], "id": 20603}"#)
                .unwrap();

        assert_eq!(row.key(), 20081);
        assert!(row.is_use_real_time);
        assert_eq!(row.max_charge_num, 1);
        assert_eq!(row.cool_down_list[1].cool_down_time_s, 300.0);

        assert!(!bare.is_use_real_time);
        assert_eq!(bare.max_charge_num, 0);

        let times: Vec<f32> = bare
            .cool_down_list
            .iter()
            .map(|cd| cd.cool_down_time_s)
            .collect();
        assert_eq!(times, [4.0, 0.0]);
    }

    #[test]
    fn an_artifact_row_reads_its_slot_set_and_rank() {
        let row: ReliquaryRow = serde_json::from_str(
            r#"{"id": 51110, "equipType": "EQUIP_RING", "rankLevel": 1, "setId": 10001,
                "mainPropDepotId": 5000}"#,
        )
        .unwrap();
        let level: ReliquaryLevelRow = serde_json::from_str(
            r#"{"rank": 5, "level": 21, "exp": 40675,
                "addProps": [{"propType": "FIGHT_PROP_HP", "value": 4780.0}, {}]}"#,
        )
        .unwrap();

        assert_eq!(row.equip_type, EquipType::Ring);
        assert_eq!((row.rank_level, row.set_id), (1, 10001));
        assert_eq!(level.key(), (5, 21));
        assert_eq!(level.add_props.len(), 1);
        assert_eq!(level.add_props[0].value, 4780.0);
    }

    #[test]
    fn an_equip_affix_keys_on_its_affix_id_and_drops_padding_props() {
        let row: EquipAffixRow = serde_json::from_str(
            r#"{"affixId": 1115010, "id": 111501, "openConfig": "Weapon_Sword_Legend_Falcon",
                "addProps": [{"propType": "FIGHT_PROP_ATTACK_PERCENT", "value": 0.2}, {}, {}],
                "paramList": [0.2, 1.0]}"#,
        )
        .unwrap();
        let set: ReliquarySetRow = serde_json::from_str(
            r#"{"setId": 10001, "setNeedNum": [2, 4], "equipAffixId": 210001,
                "DMGCKAOCJLD": 4}"#,
        )
        .unwrap();

        assert_eq!((row.key(), row.level), (1115010, 0));
        assert_eq!(row.add_props.len(), 1);
        assert_eq!(row.add_props[0].prop_type, FightProp::AttackPercent);
        assert_eq!(set.set_need_num, [2, 4]);
        assert_eq!(set.equip_affix_id, 210001);
    }
}
