pub(crate) mod climate_area;
pub(crate) mod climate_config;
pub(crate) mod common_polygon;
pub(crate) mod environment_zone;
pub(crate) mod weather_area;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use open_shen_types::{
    DungeonId, ElementType, EquipType, FightProp, GroupId, ItemType, MonsterId, PointId, SceneId,
    SceneType, WeaponType,
};
use serde::de::DeserializeOwned;
use tracing::{debug, warn};

use crate::area::climate_area::ClimateAreaTypes;
use crate::area::climate_config::{ClimateConfig, read_climate};
use crate::area::common_polygon::{CommonPolygons, SceneOpenArea};
use crate::area::environment_zone::EnvironmentZones;
use crate::area::weather_area::WeatherAreaShapes;
use crate::binout::ability::group::AbilityGroupTable;
use crate::binout::entity::gadget::GadgetConfigs;
use crate::binout::scene::level_layout::LevelLayout;
use crate::binout::scene::npc_born::NpcBornGroups;
use crate::binout::scene::point::{
    FishpondPoint, ScenePointFile, ScenePointKind, ScenePoints, dungeon_entrances,
};
use crate::binout::scene::point_array::{PointArray, ScenePointArrays};
use crate::binout::scene::route::{RouteFile, SceneRoutes};
use crate::binout::scene::world_area::WorldAreaShapes;
use crate::binout::scene_of_file;
use crate::binout::talent::OpenConfigTable;
use crate::error::PackError;
use crate::excel::achievement::{
    AchievementGoalRow, AchievementRow, AnimalCodexRow, BooksCodexRow, MaterialCodexRow,
    PushTipsCodexRow, QuestCodexRow, ReliquaryCodexRow, ViewCodexRow, WeaponCodexRow,
};
use crate::excel::avatar::rename::{AvatarInappropriateNameRow, AvatarRenameRow};
use crate::excel::avatar::training::TrainingGuideGlobalRow;
use crate::excel::avatar::{
    AddProp, AvatarCostumeRow, AvatarCurveRow, AvatarExtraLevelRow, AvatarExtraPropRow,
    AvatarFlycloakRow, AvatarLevelRow, AvatarPromoteRow, AvatarReplaceCostumeRow, AvatarRow,
    AvatarSkillDepotRow, AvatarSkillRow, AvatarTalentRow, AvatarTraceEffectRow,
    AvatarWeaponSkinRow, CurveInfo, ExpeditionRow, FetterCardRow, FetterLevelRow, FetterRow,
    ProudSkillRow, QualityType, TrialAvatarRow, TrialAvatarTemplateRow, TrialReliquaryRow,
};
use crate::excel::char_master::{CharMasterKeyRow, CharMasterLevelRow, CharMasterOverallRow};
use crate::excel::craft::{
    CombineRow, CompoundBoostRow, CompoundRow, CookBonusRow, CookRecipeRow, ForgeRow,
    ForgeUpdateRow, ReliquaryDecomposeRow,
};
use crate::excel::dungeon::gallery::GalleryRow;
use crate::excel::dungeon::matching::{
    DraftRow, MatchNewRuleRow, MatchPunishRow, MatchRow, MpPlayAbilityGroupRow, MpPlayGroupRow,
    MpPlayMatchRow, MpPlayScoreRow, MpPlayWatcherRow,
};
use crate::excel::dungeon::multistage::MultistageRow;
use crate::excel::dungeon::pinball::PinballLevelRow;
use crate::excel::dungeon::{
    DailyDungeonRow, DungeonChallengeRow, DungeonElementChallengeRow, DungeonEntryRow,
    DungeonLevelEntityRow, DungeonPassRow, DungeonRosterRow, DungeonRow, DungeonSerialRow,
    check_prev_dungeons,
};
use crate::excel::exploration::aranara::AranaraCollectionRow;
use crate::excel::exploration::group_link::{GroupLinksBundleRewardRow, GroupLinksBundleRow};
use crate::excel::exploration::hunting::{
    HuntingClueGatherRow, HuntingClueMonsterRow, HuntingGroupRow, HuntingMonsterRow,
    HuntingRefreshRow, HuntingRegionRow,
};
use crate::excel::exploration::intelligence::{
    IntelligenceConstRow, IntelligenceGoodsRow, IntelligenceRules, NpcIntelligenceRow,
};
use crate::excel::exploration::region_search::{
    RegionSearchCondRow, RegionSearchRegionRow, RegionSearchRow,
};
use crate::excel::exploration::routine::{RoutineDetailRow, RoutineTypeRow};
use crate::excel::exploration::tribal::{
    CityTotalRewardRow, DonationRow, NatlanBountyBundleRow, NatlanBountyMonsterRow,
    NatlanBountyRegionRow, TribeEntranceRow, TribeExploreRow, TribeLevelRow, TribeQuestRow,
    TribeRow,
};
use crate::excel::exploration::{
    BlossomCampRow, BlossomChestRow, BlossomOpenRow, BlossomRefreshRow, BlossomSectionOrderRow,
    CityLevelupRow, DeathRegionLevelRow, DungeonMapAreaRow, ExploreAreaTotalRow,
    ExploreMaterialRow, InvestigationMonsterRow, InvestigationRow, InvestigationTargetRow,
    MichiaeAntiErosionRow, MichiaeErosionAreaRow, MonsterCategory, OfferingLevelRow,
    OfferingOpenStateRow, OfferingPariRow, OfferingVersionRow, ReputationCityRow,
    ReputationEntranceRow, ReputationExploreRow, ReputationLevelRow, ReputationQuestRow,
    ReputationRequestRow, ReviseLevelGrowRow,
};
use crate::excel::gacha::{
    GachaBannerRow, GachaPoolRow, GachaProbRuleRow, GachaRestrictRow, GachaRuleRow,
    GachaTokenDropRow, GachaWishRow,
};
use crate::excel::gadget::fish::{FishBaitRow, FishPoolRow, FishRow, FishStockRow};
use crate::excel::gadget::ice_creature::IceCreatureTables;
use crate::excel::gadget::snezhnaya_train::{SnezhnayaTrainTables, first_paths};
use crate::excel::gadget::{
    DeshretObeliskRow, GadgetChainRow, GadgetCurveInfo, GadgetCurveRow, GadgetInteractRow,
    GadgetPropRow, GadgetRow, GatherBundleRow, GatherRow, TreeDropRow, TrueIceRow, VehicleRow,
};
use crate::excel::item::miracle_ring::{MiracleRingDropRow, MiracleRingRow};
use crate::excel::item::reliquary_dust::ReliquaryDustRules;
use crate::excel::item::reliquary_lock::ReliquaryLockOptionRow;
use crate::excel::item::reliquary_offer::{ReliquaryOfferPurchaseRow, ReliquaryOfferRules};
use crate::excel::item::weapon::{
    SnezhnayaEnhanceRow, TpsAccessoryRow, TpsAmmunitionRow, TpsWeaponRow, WeaponCurveRow,
    WeaponLevelRow, WeaponPromoteRow, WeaponRow,
};
use crate::excel::item::wisp_cage::WispCageRules;
use crate::excel::item::{
    BuffRow, ConstValues, EquipAffixRow, FurnitureRow, MaterialRow, ReliquaryAffixRow,
    ReliquaryLevelRow, ReliquaryMainPropRow, ReliquaryPowerupRow, ReliquaryRow, ReliquarySetRow,
    ShareCdRow,
};
use crate::excel::mail::{BirthdayMailRow, MailRow};
use crate::excel::monster::{
    AnimalDescribeRow, CaptureRow, CaptureTagsRow, EntityMultiPlayerRow, EnvAnimalGatherRow,
    EnvAnimalWeightRow, MonsterAffixRow, MonsterCurveRow, MonsterDescribeRow, MonsterDropTagLimits,
    MonsterPolyDrops, MonsterRelOverloadRow, MonsterRelationshipRow, MonsterRow,
    MonsterSpecialNameRow,
};
use crate::excel::npc::{NpcFirstMetRow, NpcRow, check_first_mets};
use crate::excel::player::{
    AvatarHeroEntityRow, LevelLockRow, OpenStateCondType, OpenStateRow, OverflowTransformRow,
    PlayerLevelRow, ProfilePictureRow,
};
use crate::excel::reward::RewardRow;
use crate::excel::role_combat::{
    RoleCombatAvatarConfigRow, RoleCombatBuildRow, RoleCombatBuildTagRow,
    RoleCombatChanceEffectRow, RoleCombatChanceRow, RoleCombatDifficultyRow,
    RoleCombatExtraLevelTargetRow, RoleCombatFightRuleRow, RoleCombatLevelRow,
    RoleCombatMedalRewardRow, RoleCombatOneOffRewardRow, RoleCombatOneOffTarotRewardRow,
    RoleCombatRewardRow, RoleCombatScheduleRow,
};
use crate::excel::scene::{
    AreaTerrainType, CityRow, HexenzirkelTopicRow, LevelTagGroupsRow, LevelTagRow, MapAreaRow,
    MapLayerFloorRow, MapLayerGroupRow, MapLayerRow, MapTagRow, RefreshCycleRow, RefreshPolicyRow,
    SceneRow, SceneTagRow, TeamResonanceRow, TransPointRewardRow, TriggerRow, WeatherRow,
    WeatherTemplateRow, WorldAreaRow, WorldAreaType, WorldLevelRow, WorldRow,
};
use crate::excel::server_message::{SERVER_MESSAGE_EXCEL, ServerMessageRow, ServerMessages};
use crate::excel::tower::{
    TowerBuffRow, TowerFloorRow, TowerLevelRow, TowerRewardRow, TowerScheduleRow, TowerSkipFloorRow,
};
use crate::excel::watcher::{
    CatalogRow, GlobalWatcherRow, LocalLegendRewardRow, LocalLegendRow, PushTipsRow,
    WorldWatcherRow,
};
use crate::excel::{UnknownField, warn_unknown};
use crate::json::{Presence, read_dir, read_each, read_rows};
use crate::mode::mode_or_closed;
use crate::pack::{Depth, PackDir};
use crate::server::avatar::card_change::AvatarCardChangeRow;
use crate::server::avatar::exclusive_rule::{ExclusiveRuleRow, ExclusiveRuleType};
use crate::server::avatar::recommendation::GameplayRecommendationRow;
use crate::server::challenge::char_master::CharMasterPhaseRow;
use crate::server::challenge::role_combat::{RoleCombatLevelFightRow, RoleCombatRoundRow};
use crate::server::challenge::tower::TowerScheduleOverride;
use crate::server::drop::chest::ChestDrops;
use crate::server::drop::chest_fix::ChestDropFixes;
use crate::server::drop::fish::{FishDropRow, check_fish_drops};
use crate::server::drop::material::mark_auto_enter_bag;
use crate::server::drop::reward_control::RewardControlRow;
use crate::server::drop::subfield::SubfieldDrops;
use crate::server::drop::{DropFileRow, DropRow, drop_table};
use crate::server::dungeon::challenge_count::{ChallengeCountRow, challenge_counts};
use crate::server::dungeon::strengthen::{
    StrengthenBasePointRow, StrengthenPointRow, StrengthenPointType,
};
use crate::server::group_link_default::set_default_activate;
use crate::server::item::limit::{ItemLimits, item_limits};
use crate::server::item::main_prop_guarantee::{MainPropGuaranteeRow, main_prop_guarantees};
use crate::server::item::material_delete::{MaterialDeleteRow, material_deletes};
use crate::server::item::reliquary_weight::{weigh_affixes, weigh_main_props, weigh_powerups};
use crate::server::world::arc_light::ArcLightRow;
use crate::server::world::death_zone::{DeathZoneConfig, check_death_zones};
use crate::server::world::gadget_controller::GadgetControllerRow;
use crate::server::world::gadget_curve::GadgetCurvePathRow;
use crate::server::world::maglev_line::MaglevLineRow;
use crate::server::world::regional_play::{RegionalPlayConfigs, read_regional_plays};
use crate::server::world::scene_ability_group::SceneAbilityGroups;
use crate::server::world::spawn::WorldSpawnRow;
use crate::server::world::team_ability_zone::TeamAbilityZones;
use crate::server::world::viewpoint_oneoff::ViewpointOneoffs;
use crate::server::world::vision::VisionRows;
use crate::table::{MultiTable, Row, Table};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Area {
    Avatar,
    Weapon,
    Item,
    Scene,
    Monster,
    Gadget,
    Npc,
    Ability,
    Drop,
    Quest,
    Dungeon,
    Tower,
    Shop,
    Gacha,
    Achievement,
    Activity,
    Home,
    Gcg,
    Names,
    Craft,
    Watcher,
    Widget,
    Exploration,
    RoleCombat,
    /// Not in `ALL`: the game asks for it only with `[game.world] world_spawns` on.
    WorldSpawns,
}

impl Area {
    pub const ALL: [Self; 24] = [
        Self::Avatar,
        Self::Weapon,
        Self::Item,
        Self::Scene,
        Self::Monster,
        Self::Gadget,
        Self::Npc,
        Self::Ability,
        Self::Drop,
        Self::Quest,
        Self::Dungeon,
        Self::Tower,
        Self::Shop,
        Self::Gacha,
        Self::Achievement,
        Self::Activity,
        Self::Home,
        Self::Gcg,
        Self::Names,
        Self::Craft,
        Self::Watcher,
        Self::Widget,
        Self::Exploration,
        Self::RoleCombat,
    ];

    /// Its excel rows name binout configs by path hash, so its load reads `Index/PathHash.json`.
    pub(crate) const fn reads_path_hashes(self) -> bool {
        matches!(self, Self::Avatar | Self::Monster)
    }
}

const AVATAR_EXCEL: &str = "ExcelBinOutput/AvatarExcelConfigData.json";
const AVATAR_SKILL_DEPOT_EXCEL: &str = "ExcelBinOutput/AvatarSkillDepotExcelConfigData.json";
const AVATAR_SKILL_EXCEL: &str = "ExcelBinOutput/AvatarSkillExcelConfigData.json";
const AVATAR_CURVE_EXCEL: &str = "ExcelBinOutput/AvatarCurveExcelConfigData.json";
const AVATAR_PROMOTE_EXCEL: &str = "ExcelBinOutput/AvatarPromoteExcelConfigData.json";
const AVATAR_LEVEL_EXCEL: &str = "ExcelBinOutput/AvatarLevelExcelConfigData.json";
const PLAYER_LEVEL_EXCEL: &str = "ExcelBinOutput/PlayerLevelExcelConfigData.json";
const OPEN_STATE_EXCEL: &str = "ExcelBinOutput/OpenStateConfigData.json";
const PLAYER_LEVEL_LOCK_EXCEL: &str = "ExcelBinOutput/PlayerLevelLockExcelConfigData.json";
const PROFILE_PICTURE_EXCEL: &str = "ExcelBinOutput/ProfilePictureExcelConfigData.json";
const OVERFLOW_TRANSFORM_EXCEL: &str = "ExcelBinOutput/OverflowTransformExcelConfigData.json";
const AVATAR_HERO_ENTITY_EXCEL: &str = "ExcelBinOutput/AvatarHeroEntityExcelConfigData.json";
const AVATAR_COSTUME_EXCEL: &str = "ExcelBinOutput/AvatarCostumeExcelConfigData.json";
const AVATAR_EXTRA_PROP_EXCEL: &str = "ExcelBinOutput/AvatarExtraPropExcelConfigData.json";
const AVATAR_REPLACE_COSTUME_EXCEL: &str =
    "ExcelBinOutput/AvatarReplaceCostumeExcelConfigData.json";
const AVATAR_FLYCLOAK_EXCEL: &str = "ExcelBinOutput/AvatarFlycloakExcelConfigData.json";
const PROUD_SKILL_EXCEL: &str = "ExcelBinOutput/ProudSkillExcelConfigData.json";
const AVATAR_TRACE_EFFECT_EXCEL: &str = "ExcelBinOutput/AvatarTraceEffectExcelConfigData.json";
const AVATAR_WEAPON_SKIN_EXCEL: &str = "ExcelBinOutput/AvatarWeaponSkinExcelConfigData.json";
const AVATAR_EXTRA_LEVEL_EXCEL: &str = "ExcelBinOutput/AvatarExtraLevelExcelConfigData.json";
const AVATAR_TALENT_EXCEL: &str = "ExcelBinOutput/AvatarTalentExcelConfigData.json";
const TRIAL_AVATAR_EXCEL: &str = "ExcelBinOutput/TrialAvatarExcelConfigData.json";
const TRIAL_AVATAR_TEMPLATE_EXCEL: &str = "ExcelBinOutput/TrialAvatarTemplateExcelConfigData.json";
const TRIAL_RELIQUARY_EXCEL: &str = "ExcelBinOutput/TrialReliquaryExcelConfigData.json";
const FETTER_LEVEL_EXCEL: &str = "ExcelBinOutput/AvatarFettersLevelExcelConfigData.json";
const FETTER_CARD_EXCEL: &str = "ExcelBinOutput/FetterCharacterCardExcelConfigData.json";
const AVATAR_RENAME_EXCEL: &str = "ExcelBinOutput/AvatarRenameExcelConfigData.json";
const AVATAR_CARD_CHANGE_OVERLAY: &str = "Server/AvatarCardChange.json";
const MISC_RENAME_EXCEL: &str = "ExcelBinOutput/MiscRenameExcelConfigData.json";
const EXCLUSIVE_RULE_OVERLAY: &str = "Server/ExclusiveRule.json";
const GAMEPLAY_RECOMMENDATION_OVERLAY: &str = "Server/GameplayRecommendation.json";
const AVATAR_INAPPROPRIATE_NAME_EXCEL: &str =
    "ExcelBinOutput/AvatarInappropriateNameExcelConfigData.json";
const TRAINING_GUIDE_EXCEL: &str = "ExcelBinOutput/TrainingGuideGlobalExcelConfigData.json";
/// Merged into one fetter list.
const FETTER_EXCELS: [&str; 5] = [
    "ExcelBinOutput/FettersExcelConfigData.json",
    "ExcelBinOutput/FetterInfoExcelConfigData.json",
    "ExcelBinOutput/FetterStoryExcelConfigData.json",
    "ExcelBinOutput/PhotographPosenameExcelConfigData.json",
    "ExcelBinOutput/PhotographExpressionExcelConfigData.json",
];
const ARANARA_COLLECTION_EXCEL: &str = "ExcelBinOutput/AranaraCollectionExcelConfigData.json";
const BLOSSOM_CAMP_EXCEL: &str = "ExcelBinOutput/BlossomGroupsExcelConfigData.json";
const BLOSSOM_CHEST_EXCEL: &str = "ExcelBinOutput/BlossomChestExcelConfigData.json";
const BLOSSOM_OPEN_EXCEL: &str = "ExcelBinOutput/BlossomOpenExcelConfigData.json";
const BLOSSOM_REFRESH_EXCEL: &str = "ExcelBinOutput/BlossomRefreshExcelConfigData.json";
const BLOSSOM_SECTION_ORDER_EXCEL: &str = "ExcelBinOutput/BlossomSectionOrderExcelConfigData.json";
const CITY_LEVELUP_EXCEL: &str = "ExcelBinOutput/CityLevelupConfigData.json";
const DUNGEON_MAP_AREA_EXCEL: &str = "ExcelBinOutput/DungeonMapAreaExcelConfigData.json";
const EXPLORE_AREA_TOTAL_EXCEL: &str = "ExcelBinOutput/ExploreAreaTotalExpExcelConfigData.json";
const EXPLORE_MATERIAL_EXCEL: &str = "ExcelBinOutput/ExploreExcelConfigData.json";
const GROUP_LINK_BUNDLE_EXCEL: &str = "ExcelBinOutput/GroupLinksBundleExcelConfigData.json";
const GROUP_LINK_REWARD_EXCEL: &str = "ExcelBinOutput/GroupLinksBundleRewardExcelConfigData.json";
const REGION_SEARCH_EXCEL: &str = "ExcelBinOutput/RegionSearchExcelConfigData.json";
const REGION_SEARCH_COND_EXCEL: &str = "ExcelBinOutput/RegionSearchCondExcelConfigData.json";
const REGION_SEARCH_REGION_EXCEL: &str = "ExcelBinOutput/RegionSearchRegionExcelConfigData.json";
const HUNTING_CLUE_GATHER_EXCEL: &str = "ExcelBinOutput/HuntingClueGatherExcelConfigData.json";
const HUNTING_CLUE_MONSTER_EXCEL: &str = "ExcelBinOutput/HuntingClueMonsterExcelConfigData.json";
const HUNTING_GROUP_EXCEL: &str = "ExcelBinOutput/HuntingGroupInfoExcelConfigData.json";
const HUNTING_MONSTER_EXCEL: &str = "ExcelBinOutput/HuntingMonsterExcelConfigData.json";
const HUNTING_REFRESH_EXCEL: &str = "ExcelBinOutput/HuntingRefreshExcelConfigData.json";
const HUNTING_REGION_EXCEL: &str = "ExcelBinOutput/HuntingRegionExcelConfigData.json";
const MICHIAE_ANTI_EROSION_EXCEL: &str = "ExcelBinOutput/MichiaeAntiErosionExcelConfigData.json";
const MICHIAE_EROSION_AREA_EXCEL: &str = "ExcelBinOutput/MichiaeErosionAreaExcelConfigData.json";
const DEATH_REGION_LEVEL_EXCEL: &str = "ExcelBinOutput/DeathRegionLevelExcelConfigData.json";
const OFFERING_LEVEL_EXCEL: &str = "ExcelBinOutput/OfferingLevelUpExcelConfigData.json";
const OFFERING_OPEN_STATE_EXCEL: &str = "ExcelBinOutput/OfferingOpenStateConfigData.json";
const OFFERING_PARI_EXCEL: &str = "ExcelBinOutput/OfferingPariExcelConfigData.json";
const OFFERING_VERSION_EXCEL: &str = "ExcelBinOutput/OfferingVersionExcelConfigData.json";
const REPUTATION_CITY_EXCEL: &str = "ExcelBinOutput/ReputationCityExcelConfigData.json";
const REPUTATION_LEVEL_EXCEL: &str = "ExcelBinOutput/ReputationLevelExcelConfigData.json";
const REPUTATION_EXPLORE_EXCEL: &str = "ExcelBinOutput/ReputationExploreExcelConfigData.json";
const REPUTATION_REQUEST_EXCEL: &str = "ExcelBinOutput/ReputationRequestExcelConfigData.json";
const REPUTATION_QUEST_EXCEL: &str = "ExcelBinOutput/ReputationQuestExcelConfigData.json";
const REPUTATION_ENTRANCE_EXCEL: &str = "ExcelBinOutput/ReputationEntranceExcelConfigData.json";
const ROUTINE_DETAIL_EXCEL: &str = "ExcelBinOutput/RoutineDetailExcelConfigData.json";
const ROUTINE_TYPE_EXCEL: &str = "ExcelBinOutput/RoutineTypeExcelConfigData.json";
const TRIBE_EXCEL: &str = "ExcelBinOutput/TribalReputationExcelConfigData.json";
const TRIBE_LEVEL_EXCEL: &str = "ExcelBinOutput/TribalReputationLevelExcelConfigData.json";
const TRIBE_EXPLORE_EXCEL: &str = "ExcelBinOutput/TribalReputationExploreExcelConfigData.json";
const TRIBE_QUEST_EXCEL: &str = "ExcelBinOutput/TribalReputationQuestExcelConfigData.json";
const TRIBE_ENTRANCE_EXCEL: &str = "ExcelBinOutput/TribalReputationEntranceExcelConfigData.json";
const NATLAN_BOUNTY_REGION_EXCEL: &str = "ExcelBinOutput/HuntingV2RegionExcelConfigData.json";
const NATLAN_BOUNTY_MONSTER_EXCEL: &str = "ExcelBinOutput/HuntingV2MonsterExcelConfigData.json";
const NATLAN_BOUNTY_BUNDLE_EXCEL: &str =
    "ExcelBinOutput/HuntingV2MonsterBundleExcelConfigData.json";
const DONATION_EXCEL: &str = "ExcelBinOutput/ReputationDonationExcelConfigData.json";
const CITY_TOTAL_REWARD_EXCEL: &str =
    "ExcelBinOutput/ReputationCityTotalRewardExcelConfigData.json";
const NPC_INTELLIGENCE_EXCEL: &str = "ExcelBinOutput/NPCIntelligenceExcelConfigData.json";
const INTELLIGENCE_GOODS_EXCEL: &str = "ExcelBinOutput/IntelligenceShopExcelConfigData.json";
const INTELLIGENCE_CONST_EXCEL: &str = "ExcelBinOutput/IntelligenceConstExcelConfigData.json";
const REVISE_LEVEL_GROW_EXCEL: &str = "ExcelBinOutput/ReviseLevelGrowExcelConfigData.json";
const INVESTIGATION_EXCEL: &str = "ExcelBinOutput/InvestigationConfigData.json";
const INVESTIGATION_TARGET_EXCEL: &str = "ExcelBinOutput/InvestigationTargetConfigData.json";
const INVESTIGATION_MONSTER_EXCEL: &str = "ExcelBinOutput/InvestigationMonsterConfigData.json";
const EXPEDITION_EXCEL: &str = "ExcelBinOutput/ExpeditionDataExcelConfigData.json";
const WEAPON_EXCEL: &str = "ExcelBinOutput/WeaponExcelConfigData.json";
const WEAPON_CURVE_EXCEL: &str = "ExcelBinOutput/WeaponCurveExcelConfigData.json";
const WEAPON_PROMOTE_EXCEL: &str = "ExcelBinOutput/WeaponPromoteExcelConfigData.json";
const WEAPON_LEVEL_EXCEL: &str = "ExcelBinOutput/WeaponLevelExcelConfigData.json";
const TPS_WEAPON_EXCEL: &str = "ExcelBinOutput/TpsWeaponExcelConfigData.json";
const TPS_ACCESSORY_EXCEL: &str = "ExcelBinOutput/TpsWeaponAccessoryExcelConfigData.json";
const TPS_AMMUNITION_EXCEL: &str = "ExcelBinOutput/TpsAmmunitionExcelConfigData.json";
const SNEZHNAYA_ENHANCE_EXCEL: &str =
    "ExcelBinOutput/WeaponQuestSnezhnayaEnhanceExcelConfigData.json";
const GADGET_EXCEL: &str = "ExcelBinOutput/GadgetExcelConfigData.json";
const GATHER_EXCEL: &str = "ExcelBinOutput/GatherExcelConfigData.json";
const GATHER_BUNDLE_EXCEL: &str = "ExcelBinOutput/GatherBundleExcelConfigData.json";
const GADGET_INTERACT_EXCEL: &str = "ExcelBinOutput/GadgetInteractExcelConfigData.json";
const DESHRET_OBELISK_EXCEL: &str = "ExcelBinOutput/DeshretObeliskArgumentExcelConfigData.json";
const TREE_DROP_EXCEL: &str = "ExcelBinOutput/TreeDropExcelConfigData.json";
const TRUE_ICE_EXCEL: &str = "ExcelBinOutput/TrueIceResourceExcelConfigData.json";
const VEHICLE_EXCEL: &str = "ExcelBinOutput/VehicleExcelConfigData.json";
const ICE_CREATURE_EXCEL: &str = "ExcelBinOutput/IceCreatureExcelConfigData.json";
const ICE_CREATURE_GADGET_EXCEL: &str = "ExcelBinOutput/IceCreatureGadgetExcelConfigData.json";
const ICE_CREATURE_AREA_EXCEL: &str = "ExcelBinOutput/IceCreatureAreaExcelConfigData.json";
const ICE_CREATURE_DUNGEON_EXCEL: &str = "ExcelBinOutput/IceCreatureDungeonExcelConfigData.json";
const ICE_CREATURE_MISC_EXCEL: &str = "ExcelBinOutput/IceCreatureMiscExcelConfigData.json";
const ICE_CREATURE_FREE_ENERGY_EXCEL: &str =
    "ExcelBinOutput/IceCreatureOverrideEnergyExcelConfigData.json";
const ICE_CREATURE_UNLOCK_OVERLAY: &str = "Server/IceCreatureUnlock.json";
const ICE_CREATURE_PROTOTYPE_OVERLAY: &str = "Server/IceCreaturePrototype.json";
const TRAIN_OVERALL_EXCEL: &str = "ExcelBinOutput/SnezhnayaTrainOverallExcelConfigData.json";
const TRAIN_TRACK_EXCEL: &str = "ExcelBinOutput/SnezhnayaTrainTrackExcelConfigData.json";
const TRAIN_CURVE_EXCEL: &str = "ExcelBinOutput/SnezhnayaTrackToCurveConfigData.json";
const TRAIN_STATION_EXCEL: &str = "ExcelBinOutput/SnezhnayaTrainStationMapConfigData.json";
const TRAIN_PATH_BINOUT: &str = "BinOutput/LevelDesign/SnezhnayaTrainCurves.json";
const TRAIN_RIDE_OVERLAY: &str = "Server/SnezhnayaTrainRide.json";
const BUFF_EXCEL: &str = "ExcelBinOutput/BuffExcelConfigData.json";
const SHARE_CD_EXCEL: &str = "ExcelBinOutput/ShareCDExcelConfigData.json";
const GADGET_PROP_EXCEL: &str = "ExcelBinOutput/GadgetPropExcelConfigData.json";
const GADGET_CURVE_EXCEL: &str = "ExcelBinOutput/GadgetCurveExcelConfigData.json";
const GADGET_CHAIN_EXCEL: &str = "ExcelBinOutput/GadgetChainExcelConfigData.json";
const FISH_POOL_EXCEL: &str = "ExcelBinOutput/FishPoolExcelConfigData.json";
const FISH_EXCEL: &str = "ExcelBinOutput/FishExcelConfigData.json";
const FISH_STOCK_EXCEL: &str = "ExcelBinOutput/FishStockExcelConfigData.json";
const FISH_BAIT_EXCEL: &str = "ExcelBinOutput/FishBaitExcelConfigData.json";
const CONST_VALUE_EXCEL: &str = "ExcelBinOutput/ConstValueExcelConfigData.json";
const MATERIAL_EXCEL: &str = "ExcelBinOutput/MaterialExcelConfigData.json";
const RELIQUARY_EXCEL: &str = "ExcelBinOutput/ReliquaryExcelConfigData.json";
const FURNITURE_EXCEL: &str = "ExcelBinOutput/HomeWorldFurnitureExcelConfigData.json";
const RELIQUARY_MAIN_PROP_EXCEL: &str = "ExcelBinOutput/ReliquaryMainPropExcelConfigData.json";
const RELIQUARY_AFFIX_EXCEL: &str = "ExcelBinOutput/ReliquaryAffixExcelConfigData.json";
const RELIQUARY_LEVEL_EXCEL: &str = "ExcelBinOutput/ReliquaryLevelExcelConfigData.json";
const RELIQUARY_SET_EXCEL: &str = "ExcelBinOutput/ReliquarySetExcelConfigData.json";
const EQUIP_AFFIX_EXCEL: &str = "ExcelBinOutput/EquipAffixExcelConfigData.json";
const RELIQUARY_POWERUP_EXCEL: &str = "ExcelBinOutput/ReliquaryPowerupExcelConfigData.json";
const SCENE_EXCEL: &str = "ExcelBinOutput/SceneExcelConfigData.json";
const WORLD_AREA_EXCEL: &str = "ExcelBinOutput/WorldAreaConfigData.json";
const WORLD_EXCEL: &str = "ExcelBinOutput/WorldExcelConfigData.json";
const TRANS_POINT_REWARD_EXCEL: &str = "ExcelBinOutput/TransPointRewardConfigData.json";
const SCENE_TAG_EXCEL: &str = "ExcelBinOutput/SceneTagConfigData.json";
const LEVEL_TAG_EXCEL: &str = "ExcelBinOutput/LevelTagExcelConfigData.json";
const LEVEL_TAG_GROUPS_EXCEL: &str = "ExcelBinOutput/LevelTagGroupsExcelConfigData.json";
const WEATHER_EXCEL: &str = "ExcelBinOutput/WeatherExcelConfigData.json";
const WEATHER_TEMPLATE_EXCEL: &str = "ExcelBinOutput/WeatherTemplateExcelConfigData.json";
const MAP_AREA_EXCEL: &str = "ExcelBinOutput/MapAreaConfigData.json";
const MAP_LAYER_EXCEL: &str = "ExcelBinOutput/MapLayerExcelConfigData.json";
const MAP_LAYER_FLOOR_EXCEL: &str = "ExcelBinOutput/MapLayerFloorExcelConfigData.json";
const MAP_LAYER_GROUP_EXCEL: &str = "ExcelBinOutput/MapLayerGroupExcelConfigData.json";
const MAP_TAG_EXCEL: &str = "ExcelBinOutput/MapTagDataConfigData.json";
const CITY_EXCEL: &str = "ExcelBinOutput/CityConfigData.json";
const WORLD_LEVEL_EXCEL: &str = "ExcelBinOutput/WorldLevelExcelConfigData.json";
const TEAM_RESONANCE_EXCEL: &str = "ExcelBinOutput/TeamResonanceExcelConfigData.json";
const HEXENZIRKEL_TOPIC_EXCEL: &str = "ExcelBinOutput/HexenzirkelTopicExcelConfigData.json";
const REFRESH_CYCLE_EXCEL: &str = "ExcelBinOutput/RefreshCycleExcelConfigData.json";
const REFRESH_POLICY_EXCEL: &str = "ExcelBinOutput/RefreshPolicyExcelConfigData.json";
const TRIGGER_EXCEL: &str = "ExcelBinOutput/TriggerExcelConfigData.json";
const MONSTER_EXCEL: &str = "ExcelBinOutput/MonsterExcelConfigData.json";
const MONSTER_CURVE_EXCEL: &str = "ExcelBinOutput/MonsterCurveExcelConfigData.json";
const MONSTER_DESCRIBE_EXCEL: &str = "ExcelBinOutput/MonsterDescribeExcelConfigData.json";
const MONSTER_RELATIONSHIP_EXCEL: &str = "ExcelBinOutput/MonsterRelationshipExcelConfigData.json";
const MONSTER_REL_OVERLOAD_EXCEL: &str = "ExcelBinOutput/MonsterRelOverloadExcelConfigData.json";
const MONSTER_SPECIAL_NAME_EXCEL: &str = "ExcelBinOutput/MonsterSpecialNameExcelConfigData.json";
const ANIMAL_DESCRIBE_EXCEL: &str = "ExcelBinOutput/AnimalDescribeExcelConfigData.json";
const MONSTER_AFFIX_EXCEL: &str = "ExcelBinOutput/MonsterAffixExcelConfigData.json";
const ENTITY_MULTI_PLAYER_EXCEL: &str = "ExcelBinOutput/EntityMultiPlayerExcelConfigData.json";
const ENV_ANIMAL_GATHER_EXCEL: &str = "ExcelBinOutput/EnvAnimalGatherExcelConfigData.json";
const ENV_ANIMAL_WEIGHT_EXCEL: &str = "ExcelBinOutput/EnvAnimalWeightExcelConfigData.json";
const CAPTURE_EXCEL: &str = "ExcelBinOutput/CaptureExcelConfigData.json";
const CAPTURE_TAGS_EXCEL: &str = "ExcelBinOutput/CaptureTagsExcelConfigData.json";
const NPC_EXCEL: &str = "ExcelBinOutput/NpcExcelConfigData.json";
const NPC_FIRST_MET_EXCEL: &str = "ExcelBinOutput/NpcFirstMetExcelConfigData.json";
const DAILY_DUNGEON_EXCEL: &str = "ExcelBinOutput/DailyDungeonConfigData.json";
const DUNGEON_CHALLENGE_EXCEL: &str = "ExcelBinOutput/DungeonChallengeConfigData.json";
const DUNGEON_EXCEL: &str = "ExcelBinOutput/DungeonExcelConfigData.json";
const DUNGEON_ENTRY_EXCEL: &str = "ExcelBinOutput/DungeonEntryExcelConfigData.json";
const DUNGEON_LEVEL_ENTITY_EXCEL: &str = "ExcelBinOutput/DungeonLevelEntityConfigData.json";
const DUNGEON_PASS_EXCEL: &str = "ExcelBinOutput/DungeonPassExcelConfigData.json";
const DUNGEON_SERIAL_EXCEL: &str = "ExcelBinOutput/DungeonSerialConfigData.json";
const DUNGEON_ROSTER_EXCEL: &str = "ExcelBinOutput/DungeonRosterConfigData.json";
const DUNGEON_ELEMENT_CHALLENGE_EXCEL: &str =
    "ExcelBinOutput/DungeonElementChallengeExcelConfigData.json";
const MATCH_EXCEL: &str = "ExcelBinOutput/MatchExcelConfigData.json";
const MP_PLAY_MATCH_EXCEL: &str = "ExcelBinOutput/MpPlayMatchExcelConfigData.json";
const MP_PLAY_GROUP_EXCEL: &str = "ExcelBinOutput/MpPlayGroupExcelConfigData.json";
const MP_PLAY_SCORE_EXCEL: &str = "ExcelBinOutput/MpPlayScoreExcelConfigData.json";
const MP_PLAY_ABILITY_GROUP_EXCEL: &str = "ExcelBinOutput/MpPlayAbilityGroupExcelConfigData.json";
const MP_PLAY_WATCHER_EXCEL: &str = "ExcelBinOutput/MpPlayWatcherConfigData.json";
const MATCH_PUNISH_EXCEL: &str = "ExcelBinOutput/MatchPunishExcelConfigData.json";
const MATCH_NEW_RULE_EXCEL: &str = "ExcelBinOutput/MatchNewRuleExcelConfigData.json";
const DRAFT_EXCEL: &str = "ExcelBinOutput/DraftExcelConfigData.json";
const GALLERY_EXCEL: &str = "ExcelBinOutput/GalleryExcelConfigData.json";
const MULTISTAGE_EXCEL: &str = "ExcelBinOutput/MultistageExcelConfigData.json";
const PINBALL_LEVEL_EXCEL: &str = "ExcelBinOutput/ActivityBirdPinBallLevelExcelConfigData.json";
const COOK_RECIPE_EXCEL: &str = "ExcelBinOutput/CookRecipeExcelConfigData.json";
const COOK_BONUS_EXCEL: &str = "ExcelBinOutput/CookBonusExcelConfigData.json";
const COMPOUND_EXCEL: &str = "ExcelBinOutput/CompoundExcelConfigData.json";
const COMPOUND_BOOST_EXCEL: &str = "ExcelBinOutput/CompoundBoostExcelConfigData.json";
const FORGE_EXCEL: &str = "ExcelBinOutput/ForgeExcelConfigData.json";
const FORGE_UPDATE_EXCEL: &str = "ExcelBinOutput/ForgeUpdateExcelConfigData.json";
const COMBINE_EXCEL: &str = "ExcelBinOutput/CombineExcelConfigData.json";
const RELIQUARY_DECOMPOSE_EXCEL: &str = "ExcelBinOutput/ReliquaryDecomposeExcelConfigData.json";
const GLOBAL_WATCHER_EXCEL: &str = "ExcelBinOutput/GlobalWatcherConfigData.json";
const PUSH_TIPS_EXCEL: &str = "ExcelBinOutput/PushTipsConfigData.json";
const CATALOG_EXCEL: &str = "ExcelBinOutput/CatalogExcelConfigData.json";
const WORLD_WATCHER_EXCEL: &str = "ExcelBinOutput/WorldWatcherConfigData.json";
const LOCAL_LEGEND_EXCEL: &str = "ExcelBinOutput/LocalLegendExcelConfigData.json";
const LOCAL_LEGEND_REWARD_EXCEL: &str = "ExcelBinOutput/LocalLegendGroupRewardExcelConfigData.json";
const ACHIEVEMENT_EXCEL: &str = "ExcelBinOutput/AchievementExcelConfigData.json";
const ACHIEVEMENT_GOAL_EXCEL: &str = "ExcelBinOutput/AchievementGoalExcelConfigData.json";
const ANIMAL_CODEX_EXCEL: &str = "ExcelBinOutput/AnimalCodexExcelConfigData.json";
const WEAPON_CODEX_EXCEL: &str = "ExcelBinOutput/WeaponCodexExcelConfigData.json";
const MATERIAL_CODEX_EXCEL: &str = "ExcelBinOutput/MaterialCodexExcelConfigData.json";
const QUEST_CODEX_EXCEL: &str = "ExcelBinOutput/QuestCodexExcelConfigData.json";
const VIEW_CODEX_EXCEL: &str = "ExcelBinOutput/ViewCodexExcelConfigData.json";
const PUSH_TIPS_CODEX_EXCEL: &str = "ExcelBinOutput/PushTipsCodexExcelConfigData.json";
const BOOKS_CODEX_EXCEL: &str = "ExcelBinOutput/BooksCodexExcelConfigData.json";
const RELIQUARY_CODEX_EXCEL: &str = "ExcelBinOutput/ReliquaryCodexExcelConfigData.json";
const TOWER_SCHEDULE_EXCEL: &str = "ExcelBinOutput/TowerScheduleExcelConfigData.json";
const TOWER_FLOOR_EXCEL: &str = "ExcelBinOutput/TowerFloorExcelConfigData.json";
const TOWER_LEVEL_EXCEL: &str = "ExcelBinOutput/TowerLevelExcelConfigData.json";
const TOWER_REWARD_EXCEL: &str = "ExcelBinOutput/TowerRewardExcelConfigData.json";
const TOWER_BUFF_EXCEL: &str = "ExcelBinOutput/TowerBuffExcelConfigData.json";
const TOWER_SKIP_FLOOR_EXCEL: &str = "ExcelBinOutput/TowerSkipFloorExcelConfigData.json";
const ROLE_COMBAT_SCHEDULE_EXCEL: &str = "ExcelBinOutput/RoleCombatScheduleExcelConfigData.json";
const ROLE_COMBAT_AVATAR_CONFIG_EXCEL: &str =
    "ExcelBinOutput/RoleCombatAvatarConfigExcelConfigData.json";
const ROLE_COMBAT_DIFFICULTY_EXCEL: &str =
    "ExcelBinOutput/RoleCombatDifficultyExcelConfigData.json";
const ROLE_COMBAT_FIGHT_RULE_EXCEL: &str = "ExcelBinOutput/RoleCombatFightRuleExcelConfigData.json";
const ROLE_COMBAT_REWARD_EXCEL: &str = "ExcelBinOutput/RoleCombatRewardExcelConfigData.json";
const ROLE_COMBAT_MEDAL_REWARD_EXCEL: &str =
    "ExcelBinOutput/RoleCombatMedalRewardExcelConfigData.json";
const ROLE_COMBAT_ONE_OFF_REWARD_EXCEL: &str =
    "ExcelBinOutput/RoleCombatOneoffRewardExcelConfigData.json";
const ROLE_COMBAT_ONE_OFF_TAROT_REWARD_EXCEL: &str =
    "ExcelBinOutput/RoleCombatOneoffTarotLevelRewardExcelConfigData.json";
const ROLE_COMBAT_BUILD_EXCEL: &str = "ExcelBinOutput/RoleCombatBuildExcelConfigData.json";
const ROLE_COMBAT_BUILD_TAG_EXCEL: &str = "ExcelBinOutput/RoleCombatBuildTagExcelConfigData.json";
const ROLE_COMBAT_CHANCE_EXCEL: &str = "ExcelBinOutput/RoleCombatChanceExcelConfigData.json";
const ROLE_COMBAT_CHANCE_EFFECT_EXCEL: &str =
    "ExcelBinOutput/RoleCombatChanceEffectExcelConfigData.json";
const ROLE_COMBAT_LEVEL_EXCEL: &str = "ExcelBinOutput/RoleCombatLevelExcelConfigData.json";
const ROLE_COMBAT_TARGET_EXCEL: &str =
    "ExcelBinOutput/RoleCombatExtraLevelTargetExcelConfigData.json";
const CHAR_MASTER_LEVEL_EXCEL: &str = "ExcelBinOutput/CharMasterLevelExcelConfigData.json";
const CHAR_MASTER_KEY_EXCEL: &str = "ExcelBinOutput/CharMasterKeyExcelConfigData.json";
const CHAR_MASTER_OVERALL_EXCEL: &str = "ExcelBinOutput/CharMasterOverallExcelConfigData.json";
const SCENE_POINT_DIR: &str = "BinOutput/Scene/Point";
const SCENE_POINT_SUFFIX: &str = "_point.json";
const WORLD_AREA_DIR: &str = "BinOutput/Scene/WorldArea";
const LEVEL_LAYOUT_DIR: &str = "BinOutput/Scene/LevelLayout";
const LEVEL_LAYOUT_SUFFIX: &str = "_levelLayout.json";
pub(crate) const WORLD_AREA_SUFFIX: &str = "_worldArea.json";
const NPC_BORN_DIR: &str = "BinOutput/Scene/SceneNpcBorn";
const NPC_BORN_SUFFIX: &str = "_npcborn.json";
const POINT_ARRAY_DIR: &str = "BinOutput/Scene/PointArray";
const POINT_ARRAY_SUFFIX: &str = "_point_array.json";
const ROUTE_DIR: &str = "BinOutput/LevelDesign/Routes";
const SCENE_SCRIPTS_DIR: &str = "Scripts/Scene";
const WEATHER_AREA_SUFFIX: &str = "_weather_areas.json";
const CLIMATE_AREA_SUFFIX: &str = "_climate_areas.json";
const COMMON_POLYGON_SUFFIX: &str = "_common_polygons.json";
const OPEN_AREA_SUFFIX: &str = "_open_area.json";
const ENVIRONMENT_SUFFIX: &str = "_environment.json";
pub const VISION_OVERLAY: &str = "Server/VisionLevel.json";
const VIEWPOINT_ONEOFF_OVERLAY: &str = "Server/ViewpointOneoff.json";
const SCENE_ABILITY_GROUP_OVERLAY: &str = "Server/SceneAbilityGroup.json";
const TEAM_ABILITY_ZONE_OVERLAY: &str = "Server/TeamAbilityZone.json";
const GADGET_CURVE_OVERLAY: &str = "Server/GadgetCurves.json";
const MAGLEV_LINE_OVERLAY: &str = "Server/MaglevLine.json";
const ARC_LIGHT_OVERLAY: &str = "Server/ArcLight.json";
const DROP_OVERLAY: &str = "Server/DropTable.json";
const REWARD_EXCEL: &str = "ExcelBinOutput/RewardExcelConfigData.json";
const REWARD_CONTROL_OVERLAY: &str = "Server/RewardOutputControl.json";
const MAIL_EXCEL: &str = "ExcelBinOutput/MailExcelConfigData.json";
const BIRTHDAY_MAIL_EXCEL: &str = "ExcelBinOutput/BirthdayMailExcelConfigData.json";
const DROP_SUB_OVERLAY: &str = "Server/DropSubTable.json";
const CHEST_DROP_OVERLAY: &str = "Server/ChestDrop.json";
const CHEST_DROP_FIX_OVERLAY: &str = "Server/ChestDropFix.json";
const MONSTER_DROP_TAG_OVERLAY: &str = "Server/MonsterDropTag.json";
const DROP_SUBFIELD_OVERLAY: &str = "Server/DropSubfield.json";
const ENTITY_SUBFIELD_OVERLAY: &str = "Server/EntityDropSubfield.json";
const DROP_MATERIAL_OVERLAY: &str = "Server/DropMaterial.json";
const GADGET_CONTROLLER_OVERLAY: &str = "Server/GadgetController.json";
pub(crate) const FISH_DROP_OVERLAY: &str = "Server/FishDrop.json";
const MAIN_STAT_WEIGHT_OVERLAY: &str = "Server/ReliquaryMainStatWeight.json";
const SUB_STAT_WEIGHT_OVERLAY: &str = "Server/ReliquarySubStatWeight.json";
const POWERUP_WEIGHT_OVERLAY: &str = "Server/ReliquaryPowerupWeight.json";
const MAIN_PROP_GUARANTEE_OVERLAY: &str = "Server/ReliquaryMainPropGuarantee.json";
const ROLE_COMBAT_LEVEL_FIGHT_OVERLAY: &str = "Server/RoleCombatLevelFight.json";
const ROLE_COMBAT_ROUND_OVERLAY: &str = "Server/RoleCombatRound.json";
const CHAR_MASTER_PHASE_OVERLAY: &str = "Server/CharMasterPhase.json";
const STRENGTHEN_BASE_POINT_OVERLAY: &str = "Server/StrengthenBasePoint.json";
const STRENGTHEN_POINT_OVERLAY: &str = "Server/StrengthenPoint.json";
const CHALLENGE_COUNT_OVERLAY: &str = "Server/ChallengeCount.json";
const MATERIAL_DELETE_OVERLAY: &str = "Server/MaterialDelete.json";
const RELIQUARY_LOCK_OPTION_EXCEL: &str =
    "ExcelBinOutput/ReliquaryLockGeneralOptionExcelConfigData.json";
const RELIQUARY_OFFER_EXCEL: &str = "ExcelBinOutput/ReliquaryOfferPurchaseExcelConfigData.json";
const MIRACLE_RING_EXCEL: &str = "ExcelBinOutput/MiracleRingExcelConfigData.json";
const WISP_CAGE_EXCEL: &str = "ExcelBinOutput/WispCageExcelConfigData.json";
const WISP_CAGE_DROP_EXCEL: &str = "ExcelBinOutput/WispCageDropExcelConfigData.json";
const REWARD_PREVIEW_EXCEL: &str = "ExcelBinOutput/RewardPreviewExcelConfigData.json";
const MIRACLE_RING_DROP_EXCEL: &str = "ExcelBinOutput/MiracleRingDropExcelConfigData.json";
const ITEM_LIMIT_OVERLAY: &str = "Server/ItemLimit.json";
const OUTPUT_CONTROL_LIMIT_OVERLAY: &str = "Server/OutputControlLimit.json";
const TOWER_SCHEDULE_OVERLAY: &str = "Server/TowerScheduleOverride.json";
const WORLD_SPAWNS_OVERLAY: &str = "Server/WorldSpawns.json";
const GACHA_BANNER_OVERLAY: &str = "Server/GachaScheduleConfig.json";
const GACHA_POOL_OVERLAY: &str = "Server/GachaPool.json";
const GACHA_PROB_RULE_OVERLAY: &str = "Server/GachaProbRuleConfig.json";
const GACHA_RULE_OVERLAY: &str = "Server/GachaRuleConfig.json";
const GACHA_WISH_OVERLAY: &str = "Server/GachaWishConfig.json";
const GACHA_RESTRICT_EXCEL: &str = "ExcelBinOutput/GachaRestrictConfigData.json";
const GACHA_TOKEN_DROP_OVERLAY: &str = "Server/GachaTokenDrop.json";
const GROUP_LINK_DEFAULT_OVERLAY: &str = "Server/GroupLinksBundleDefault.json";
const DEATH_ZONE_OVERLAY: &str = "Server/ConfigDeathZone.json";

#[derive(Debug, Default)]
pub struct AvatarTables {
    pub avatars: Table<AvatarRow>,
    pub skill_depots: Table<AvatarSkillDepotRow>,
    pub skills: Table<AvatarSkillRow>,
    /// Keyed by level.
    pub curves: Table<AvatarCurveRow>,
    /// Keyed by avatar promote id, one row per promote level.
    pub promotes: MultiTable<AvatarPromoteRow>,
    pub player_levels: Table<PlayerLevelRow>,
    pub open_states: Table<OpenStateRow>,
    pub costumes: Table<AvatarCostumeRow>,
    /// Optional: without it a trial with no costume of its own wears the default outfit.
    pub replace_costumes: Table<AvatarReplaceCostumeRow>,
    /// Optional: without it an extra prop item adds nothing.
    pub extra_props: Table<AvatarExtraPropRow>,
    pub flycloaks: Table<AvatarFlycloakRow>,
    /// Keyed by world level, 0 included.
    pub level_locks: Table<LevelLockRow>,
    pub profile_pictures: Table<ProfilePictureRow>,
    /// Keyed by the item whose overflow it converts.
    pub overflow_transforms: Table<OverflowTransformRow>,
    /// The two main character avatars a new player picks between.
    pub hero_entities: Table<AvatarHeroEntityRow>,
    pub proud_skills: Table<ProudSkillRow>,
    pub talents: Table<AvatarTalentRow>,
    /// Keyed by level.
    pub levels: Table<AvatarLevelRow>,
    pub open_configs: OpenConfigTable,
    pub trace_effects: Table<AvatarTraceEffectRow>,
    pub weapon_skins: Table<AvatarWeaponSkinRow>,
    /// Keyed by the level each step starts from.
    pub extra_levels: Table<AvatarExtraLevelRow>,
    pub ability_groups: AbilityGroupTable,
    pub trials: Table<TrialAvatarRow>,
    /// Keyed by level. `trial_template` picks one.
    pub trial_templates: Table<TrialAvatarTemplateRow>,
    pub trial_reliquaries: Table<TrialReliquaryRow>,
    /// Keyed by level.
    pub fetter_levels: Table<FetterLevelRow>,
    /// Keyed by avatar, one row per rewarded level.
    pub fetter_cards: MultiTable<FetterCardRow>,
    /// Keyed by avatar: its profile entries, voice lines, stories, poses and expressions.
    pub fetters: MultiTable<FetterRow>,
    pub expeditions: Table<ExpeditionRow>,
    /// Both read optionally: a pack without them renames nobody.
    pub renames: Table<AvatarRenameRow>,
    /// Optional: the quest renames of things that are not avatars, in the same columns.
    pub misc_renames: Table<AvatarRenameRow>,
    pub inappropriate_names: Table<AvatarInappropriateNameRow>,
    /// Optional, server-only: without it every object is usable on every platform.
    pub exclusive_rules: Table<ExclusiveRuleRow>,
    /// Optional, server-only: without it every recommendation is refused.
    pub recommendations: Table<GameplayRecommendationRow>,
    /// Optional, server-only: without it a duplicate falls back to 7.2's rule.
    pub card_changes: Table<AvatarCardChangeRow>,
    /// Optional: without it a level-up plan has the client's own default room.
    pub training_guide: Table<TrainingGuideGlobalRow>,
}

#[derive(Debug, Default)]
pub struct WeaponTables {
    pub weapons: Table<WeaponRow>,
    /// Keyed by level.
    pub curves: Table<WeaponCurveRow>,
    /// Keyed by weapon promote id, one row per promote level.
    pub promotes: MultiTable<WeaponPromoteRow>,
    /// Keyed by level.
    pub levels: Table<WeaponLevelRow>,
    /// Read optionally, as the two below: a pack without them has no shooter.
    pub tps_weapons: Table<TpsWeaponRow>,
    pub tps_accessories: Table<TpsAccessoryRow>,
    pub tps_ammunition: Table<TpsAmmunitionRow>,
    /// Keyed by count, and read optionally: a pack without it refuses every enhancement.
    pub snezhnaya_enhances: Table<SnezhnayaEnhanceRow>,
}

#[derive(Debug, Default)]
pub struct ItemTables {
    pub const_values: ConstValues,
    pub materials: Table<MaterialRow>,
    pub reliquaries: Table<ReliquaryRow>,
    pub furniture: Table<FurnitureRow>,
    pub reliquary_main_props: Table<ReliquaryMainPropRow>,
    pub reliquary_affixes: Table<ReliquaryAffixRow>,
    /// Keyed by rank and level.
    pub reliquary_levels: Table<ReliquaryLevelRow>,
    pub reliquary_sets: Table<ReliquarySetRow>,
    /// Optional, server-only: without it no artifact main stat is guaranteed.
    pub main_prop_guarantees: Table<MainPropGuaranteeRow>,
    /// Weapon refinements and artifact set bonuses.
    pub equip_affixes: Table<EquipAffixRow>,
    /// In excel order, which the weighted pick walks.
    pub reliquary_powerups: Vec<ReliquaryPowerupRow>,
    pub buffs: Table<BuffRow>,
    pub share_cds: Table<ShareCdRow>,
    /// Expiring materials, from the optional server overlay.
    ///
    /// A material without a row never expires.
    pub material_deletes: Table<MaterialDeleteRow>,
    /// Item output caps, from the optional server overlays. Empty caps nothing.
    pub item_limits: ItemLimits,
    /// What each item delivered to the miracle ring is worth. Absent loads empty.
    pub miracle_rings: Table<MiracleRingRow>,
    pub miracle_ring_drops: Table<MiracleRingDropRow>,
    /// The sets the Artifact Transmuter defines. A pack older than it has none.
    pub reliquary_offers: Table<ReliquaryOfferPurchaseRow>,
    pub reliquary_lock_options: Table<ReliquaryLockOptionRow>,
    pub reliquary_offer_rules: Option<ReliquaryOfferRules>,
    /// `None` on a pack older than Dust of Enlightenment.
    pub reliquary_dust_rules: Option<ReliquaryDustRules>,
    /// `None` on a pack without the Crystalfly Trap.
    pub wisp_cage_rules: Option<WispCageRules>,
}

#[derive(Debug, Default)]
pub struct DropTables {
    /// Both drop overlays in one id space. Empty when the pack has neither.
    pub drops: Table<DropRow>,
    pub rewards: Table<RewardRow>,
    /// Reward limit types and counts. A reward without a row passes uncounted.
    pub reward_controls: Table<RewardControlRow>,
    pub mails: Table<MailRow>,
    /// Optional: without it no birthday mail is sent.
    pub birthday_mails: Table<BirthdayMailRow>,
    /// Chest drop tags. Empty when the pack has none.
    pub chest_drops: ChestDrops,
    /// Community drops for chests their script left without one. Empty when the pack has none.
    pub chest_drop_fixes: ChestDropFixes,
    /// Monster drop tags. Empty when the pack has none.
    pub monster_drop_tags: ChestDrops,
    pub subfields: SubfieldDrops,
}

#[derive(Debug, Default)]
pub struct GadgetTables {
    pub gadgets: Table<GadgetRow>,
    pub gathers: Table<GatherRow>,
    /// Optional: home plant trees read it.
    pub gather_bundles: Table<GatherBundleRow>,
    pub interacts: Table<GadgetInteractRow>,
    pub props: Table<GadgetPropRow>,
    /// Keyed by level.
    pub curves: Table<GadgetCurveRow>,
    /// Empty when the pack has no `BinOutput/Gadget`.
    pub configs: GadgetConfigs,
    /// The optional `Server/GadgetController.json`, absent in 7.2.
    pub controllers: Table<GadgetControllerRow>,
    pub chains: Table<GadgetChainRow>,
    /// The fishing tables are optional: a pack without them has no fish pools.
    pub fish_pools: Table<FishPoolRow>,
    pub fish: Table<FishRow>,
    /// The optional `Server/FishDrop.json`, by fish id: the drops a fish row has no column for.
    pub fish_drops: Table<FishDropRow>,
    pub fish_stocks: Table<FishStockRow>,
    pub fish_baits: Table<FishBaitRow>,
    /// Optional: without it no hit tree drops wood.
    pub tree_drops: Table<TreeDropRow>,
    pub true_ice: Table<TrueIceRow>,
    pub ice_creatures: IceCreatureTables,
    /// Optional: the feature tag vehicle contents read it.
    pub vehicles: Table<VehicleRow>,
    pub snezhnaya_trains: SnezhnayaTrainTables,
    /// Empty when the pack has no `Server/GadgetCurves.json`.
    pub curve_paths: Table<GadgetCurvePathRow>,
    /// Optional: without it no Deshret obelisk marks a chest.
    pub deshret_obelisks: Table<DeshretObeliskRow>,
}

#[derive(Debug, Default)]
pub struct MonsterTables {
    pub monsters: Table<MonsterRow>,
    /// Keyed by level.
    pub curves: Table<MonsterCurveRow>,
    /// Keyed by `MonsterRow::describe_id`.
    pub describes: Table<MonsterDescribeRow>,
    /// Keyed by `MonsterDescribeRow::special_name_lab_id`.
    pub special_names: MultiTable<MonsterSpecialNameRow>,
    pub animal_describes: Table<AnimalDescribeRow>,
    pub affixes: Table<MonsterAffixRow>,
    pub multi_players: Table<EntityMultiPlayerRow>,
    pub env_animal_gathers: Table<EnvAnimalGatherRow>,
    /// File order. The first row of an `envType` wins.
    pub env_animal_weights: Vec<EnvAnimalWeightRow>,
    pub captures: Table<CaptureRow>,
    /// Keyed by capture type, `CaptureTag::capture_type`.
    pub capture_tag_configs: Table<CaptureTagsRow>,
    pub drop_tag_limits: MonsterDropTagLimits,
    pub poly_drops: MonsterPolyDrops,
}

#[derive(Debug, Default)]
pub struct NpcTables {
    pub npcs: Table<NpcRow>,
}

#[derive(Debug, Default)]
pub struct DungeonTables {
    pub challenges: Table<DungeonChallengeRow>,
    /// The optional `Server/ChallengeCount.json`: what raises a count no group trigger feeds.
    pub challenge_counts: Table<ChallengeCountRow>,
    pub dailies: Table<DailyDungeonRow>,
    pub dungeons: Table<DungeonRow>,
    pub entries: Table<DungeonEntryRow>,
    /// Each level config id's configs in file order.
    pub level_entities: MultiTable<DungeonLevelEntityRow>,
    pub passes: Table<DungeonPassRow>,
    pub serials: Table<DungeonSerialRow>,
    pub rosters: Table<DungeonRosterRow>,
    /// Optional: a pack without it lists no element trial on the map.
    pub element_trials: Table<DungeonElementChallengeRow>,
    /// General match teams. With the mp plays, beside the dungeons multi's pools size from.
    pub matches: Table<MatchRow>,
    pub mp_play_matches: Table<MpPlayMatchRow>,
    /// Scene play entries, keyed by entry id. Optional, a pack without them opens no scene play.
    pub mp_play_groups: Table<MpPlayGroupRow>,
    /// Keyed by play type code. Optional, as the entries. An unknown type's row is skipped.
    pub mp_play_scores: Table<MpPlayScoreRow>,
    /// Keyed by index. Optional, as the entries.
    pub mp_play_ability_groups: Table<MpPlayAbilityGroupRow>,
    /// Keyed by watcher id. Optional, as the entries.
    pub mp_play_watchers: Table<MpPlayWatcherRow>,
    /// Keyed by refusal count.
    pub match_punishes: Table<MatchPunishRow>,
    /// One per dungeon sub type. `MatchNewRuleSpecifiedExcelConfigData` is empty in 7.2.
    pub match_new_rules: Vec<MatchNewRuleRow>,
    pub drafts: Table<DraftRow>,
    /// Scene minigames. Galleries run in dungeons and the big world alike.
    pub galleries: Table<GalleryRow>,
    /// One per listed play type. Optional, a type it lacks keeps its control group loaded.
    pub multistages: Vec<MultistageRow>,
    /// Optional: a pack without it opens no pinball page.
    pub pinball_levels: Table<PinballLevelRow>,
    /// The optional `Server/StrengthenBasePoint.json`. 3.4 data only, no newer dungeon.
    pub strengthen_bases: Table<StrengthenBasePointRow>,
    /// The optional `Server/StrengthenPoint.json`.
    pub strengthen_points: Table<StrengthenPointRow>,
}

#[derive(Debug, Default)]
pub struct CraftTables {
    pub recipes: Table<CookRecipeRow>,
    pub bonuses: Table<CookBonusRow>,
    pub compounds: Table<CompoundRow>,
    /// Keyed by the item a boost consumes.
    pub compound_boosts: Table<CompoundBoostRow>,
    pub forges: Table<ForgeRow>,
    /// Keyed by player level.
    pub forge_updates: Table<ForgeUpdateRow>,
    pub combines: Table<CombineRow>,
    /// The artifact strongbox recipes.
    pub reliquary_decomposes: Table<ReliquaryDecomposeRow>,
}

/// Overlay of the groups a pack's block scripts lack, keyed by scene and group.
#[derive(Debug, Default)]
pub struct WorldSpawnTables {
    pub spawns: Table<WorldSpawnRow>,
}

#[derive(Debug, Default)]
pub struct WatcherTables {
    pub globals: Table<GlobalWatcherRow>,
    pub push_tips: Table<PushTipsRow>,
    pub catalogs: Table<CatalogRow>,
    pub worlds: Table<WorldWatcherRow>,
    pub local_legends: Table<LocalLegendRow>,
    pub local_legend_rewards: Table<LocalLegendRewardRow>,
}

/// Achievements, their goals and the codex tables the Archive unlocks from.
#[derive(Debug, Default)]
pub struct AchievementTables {
    pub achievements: Table<AchievementRow>,
    pub goals: Table<AchievementGoalRow>,
    pub animal_codex: Table<AnimalCodexRow>,
    pub weapon_codex: Table<WeaponCodexRow>,
    pub material_codex: Table<MaterialCodexRow>,
    pub quest_codex: Table<QuestCodexRow>,
    pub view_codex: Table<ViewCodexRow>,
    pub push_tips_codex: Table<PushTipsCodexRow>,
    pub books_codex: Table<BooksCodexRow>,
    pub reliquary_codex: Table<ReliquaryCodexRow>,
}

/// The gacha overlays, all optional: a pack without them opens no banner.
#[derive(Debug, Default)]
pub struct GachaTables {
    pub banners: Table<GachaBannerRow>,
    /// Keyed by pool id, rows in file order.
    pub pools: MultiTable<GachaPoolRow>,
    pub prob_rules: Table<GachaProbRuleRow>,
    pub rules: Table<GachaRuleRow>,
    /// Keyed by gacha type code.
    pub wishes: Table<GachaWishRow>,
    pub token_drops: Table<GachaTokenDropRow>,
    /// The excel's general limits by gacha type, read only with the restriction switch on.
    pub restricts: Table<GachaRestrictRow>,
}

#[derive(Debug, Default)]
pub struct TowerTables {
    pub schedules: Table<TowerScheduleRow>,
    pub floors: Table<TowerFloorRow>,
    pub levels: Table<TowerLevelRow>,
    /// Keyed by reward group and floor index.
    pub rewards: Table<TowerRewardRow>,
    pub buffs: Table<TowerBuffRow>,
    /// Keyed by last period's best floor index. A repeated one fails the load.
    pub skip_floors: Table<TowerSkipFloorRow>,
    /// The optional `Server/TowerScheduleOverride.json`. Empty when the pack has none.
    pub overrides: Table<TowerScheduleOverride>,
}

/// The Imaginarium Theater's seasons, cast configs and acts.
#[derive(Debug, Default)]
pub struct RoleCombatTables {
    pub schedules: Table<RoleCombatScheduleRow>,
    pub avatar_configs: Table<RoleCombatAvatarConfigRow>,
    pub difficulties: Table<RoleCombatDifficultyRow>,
    pub fight_rules: Table<RoleCombatFightRuleRow>,
    pub levels: Table<RoleCombatLevelRow>,
    pub targets: Table<RoleCombatExtraLevelTargetRow>,
    pub rewards: Table<RoleCombatRewardRow>,
    pub medal_rewards: Table<RoleCombatMedalRewardRow>,
    pub one_off_rewards: Table<RoleCombatOneOffRewardRow>,
    pub one_off_tarot_rewards: Table<RoleCombatOneOffTarotRewardRow>,
    pub chances: Table<RoleCombatChanceRow>,
    pub chance_effects: Table<RoleCombatChanceEffectRow>,
    pub build_tags: Table<RoleCombatBuildTagRow>,
    pub builds: Table<RoleCombatBuildRow>,
    /// The optional `Server/RoleCombatLevelFight.json`, keyed by preview and level type.
    pub fights: Table<RoleCombatLevelFightRow>,
    /// The optional `Server/RoleCombatRound.json`, keyed by difficulty, round and arcana index.
    pub rounds: Table<RoleCombatRoundRow>,
    /// Envisaged Echoes, entered from the Theater's lounge. Each table is optional.
    pub echoes: CharMasterTables,
}

/// The Envisaged Echoes stages, the keys that unlock them and the rules both share.
#[derive(Debug, Default)]
pub struct CharMasterTables {
    pub levels: Table<CharMasterLevelRow>,
    pub keys: Table<CharMasterKeyRow>,
    pub overall: Table<CharMasterOverallRow>,
    /// The optional `Server/CharMasterPhase.json`, keyed by stage and phase.
    pub phases: Table<CharMasterPhaseRow>,
}

impl CharMasterTables {
    /// The pack holds one row, so its id is never looked up.
    pub fn rules(&self) -> Option<&CharMasterOverallRow> {
        self.overall.iter().next()
    }
}

/// Statues, offerings, explore points, city reputation and the handbook.
#[derive(Debug, Default)]
pub struct ExplorationTables {
    pub aranara_collections: Table<AranaraCollectionRow>,
    pub blossom_camps: Table<BlossomCampRow>,
    pub blossom_chests: Table<BlossomChestRow>,
    /// Keyed by city id.
    pub blossom_opens: Table<BlossomOpenRow>,
    pub blossom_refreshes: Table<BlossomRefreshRow>,
    pub blossom_section_orders: Table<BlossomSectionOrderRow>,
    pub revise_level_grows: Table<ReviseLevelGrowRow>,
    /// Keyed by city and level.
    pub city_levelups: Table<CityLevelupRow>,
    /// The optional `Server/ConfigDeathZone.json`. Empty when the pack has none.
    pub death_zones: Table<DeathZoneConfig>,
    /// The optional `Server/ConfigRegionalPlay.json`. Empty when the pack has none.
    pub regional_plays: RegionalPlayConfigs,
    pub dungeon_map_areas: Table<DungeonMapAreaRow>,
    pub explore_materials: Table<ExploreMaterialRow>,
    pub explore_totals: Table<ExploreAreaTotalRow>,
    pub group_link_bundles: Table<GroupLinksBundleRow>,
    /// Keyed by the bundle row's `reward_id`.
    pub group_link_rewards: Table<GroupLinksBundleRewardRow>,
    pub hunting_clue_gathers: Table<HuntingClueGatherRow>,
    pub hunting_clue_monsters: Table<HuntingClueMonsterRow>,
    pub hunting_groups: Table<HuntingGroupRow>,
    pub hunting_monsters: Table<HuntingMonsterRow>,
    pub hunting_refreshes: Table<HuntingRefreshRow>,
    pub hunting_regions: Table<HuntingRegionRow>,
    pub reputation_cities: Table<ReputationCityRow>,
    /// Keyed by city and level.
    pub reputation_levels: Table<ReputationLevelRow>,
    pub reputation_explores: Table<ReputationExploreRow>,
    pub reputation_quests: Table<ReputationQuestRow>,
    pub reputation_requests: Table<ReputationRequestRow>,
    /// Keyed by city and entrance.
    pub reputation_entrances: Table<ReputationEntranceRow>,
    /// Optional, as no other table needs it.
    pub region_searches: Table<RegionSearchRow>,
    pub region_search_conds: Table<RegionSearchCondRow>,
    pub region_search_regions: Table<RegionSearchRegionRow>,
    pub routine_details: Table<RoutineDetailRow>,
    pub routine_types: Table<RoutineTypeRow>,
    pub investigations: Table<InvestigationRow>,
    pub investigation_targets: Table<InvestigationTargetRow>,
    pub investigation_monsters: Table<InvestigationMonsterRow>,
    /// Optional, as no other table needs it.
    pub michiae_anti_erosions: Table<MichiaeAntiErosionRow>,
    /// Optional, as no other table needs it.
    pub michiae_erosion_areas: Table<MichiaeErosionAreaRow>,
    /// Keyed by death zone level, level 0 a row. Optional, as no other table needs it.
    pub death_region_levels: Table<DeathRegionLevelRow>,
    /// Keyed by offering and level.
    pub offering_levels: Table<OfferingLevelRow>,
    pub offering_open_states: Table<OfferingOpenStateRow>,
    /// Optional, as no other table needs it.
    pub offering_paris: Table<OfferingPariRow>,
    pub offering_versions: Table<OfferingVersionRow>,
    pub tribes: Table<TribeRow>,
    /// Keyed by tribe and level.
    pub tribe_levels: Table<TribeLevelRow>,
    pub tribe_explores: Table<TribeExploreRow>,
    pub tribe_quests: Table<TribeQuestRow>,
    /// Keyed by tribe and entrance. Optional, as no other table needs it.
    pub tribe_entrances: Table<TribeEntranceRow>,
    /// Optional, as no other table needs it.
    pub natlan_bounty_regions: Table<NatlanBountyRegionRow>,
    /// Optional, as no other table needs it.
    pub natlan_bounty_monsters: Table<NatlanBountyMonsterRow>,
    /// Optional, as no other table needs it.
    pub natlan_bounty_bundles: Table<NatlanBountyBundleRow>,
    /// Optional, as no other table needs it.
    pub donations: Table<DonationRow>,
    /// Optional, as no other table needs it.
    pub city_total_rewards: Table<CityTotalRewardRow>,
    /// Optional, as no other table needs it.
    pub npc_intelligence: Table<NpcIntelligenceRow>,
    /// Optional, as no other table needs it.
    pub intelligence_goods: Table<IntelligenceGoodsRow>,
    /// Allows no scan without its rows.
    pub intelligence_rules: IntelligenceRules,
}

#[derive(Debug, Default)]
pub struct SceneTables {
    pub scenes: Table<SceneRow>,
    pub points: HashMap<SceneId, ScenePoints>,
    /// `dungeon_entrances` of `points`.
    pub dungeon_entrances: BTreeMap<DungeonId, PointId>,
    /// Fishpond local entities, by scene and local entity id.
    pub fishpond_points: HashMap<(SceneId, u32), FishpondPoint>,
    pub world_areas: Table<WorldAreaRow>,
    /// Optional: without it the player world's main scene falls back to scene 3.
    pub worlds: Table<WorldRow>,
    /// Optional, as no other table needs it.
    pub trans_point_rewards: Table<TransPointRewardRow>,
    pub scene_tags: Table<SceneTagRow>,
    pub level_tags: Table<LevelTagRow>,
    /// Keyed by series id.
    pub level_tag_groups: Table<LevelTagGroupsRow>,
    pub map_areas: Table<MapAreaRow>,
    /// The three map layer tables are optional: packs before 7.2 lack them.
    pub map_layers: Table<MapLayerRow>,
    pub map_layer_floors: Table<MapLayerFloorRow>,
    pub map_layer_groups: Table<MapLayerGroupRow>,
    pub map_tags: Table<MapTagRow>,
    /// Keyed by city id.
    pub cities: Table<CityRow>,
    pub triggers: Table<TriggerRow>,
    /// Keyed by `area_id`. One `weather_area_id` can name several rows.
    pub weathers: Table<WeatherRow>,
    /// Several rows per template, one per climate rolled from.
    pub weather_templates: Vec<WeatherTemplateRow>,
    pub vision: VisionRows,
    /// Keyed by world level.
    pub world_levels: Table<WorldLevelRow>,
    /// Empty when the pack has no `BinOutput/Scene/WorldArea`.
    pub world_area_shapes: HashMap<SceneId, WorldAreaShapes>,
    /// Empty when the pack has no `BinOutput/Scene/LevelLayout`.
    pub level_layouts: HashMap<SceneId, LevelLayout>,
    /// The 7.1-era set. Empty when the pack has no `BinOutput/Scene/PointArray`.
    pub point_arrays: ScenePointArrays,
    /// Empty when the pack has no `BinOutput/Scene/SceneNpcBorn`.
    pub npc_born: HashMap<SceneId, NpcBornGroups>,
    /// Empty when the pack has no `BinOutput/LevelDesign/Routes`.
    pub routes: SceneRoutes,
    /// Empty when the pack has no `Scripts/Scene`.
    pub weather_areas: HashMap<SceneId, WeatherAreaShapes>,
    /// Empty when the pack has no `Scripts/Scene`.
    pub environment_zones: HashMap<SceneId, EnvironmentZones>,
    /// Empty when the pack has no `Scripts/Scene`.
    pub climate_areas: HashMap<SceneId, ClimateAreaTypes>,
    /// Empty when the pack has no `Server/ConfigClimate.json`.
    pub climate: ClimateConfig,
    /// Empty when the pack has no `Scripts/Scene`.
    pub common_polygons: HashMap<SceneId, CommonPolygons>,
    /// Only scenes with a `scene<N>_open_area.json`. The 7.2 pack's scene 3 one predates its map.
    pub open_areas: HashMap<SceneId, SceneOpenArea>,
    pub team_resonances: Table<TeamResonanceRow>,
    /// Keyed by the member's avatar id.
    pub hexenzirkel_topics: Table<HexenzirkelTopicRow>,
    /// Keyed by a block entry's `refresh_id`.
    pub refresh_policies: Table<RefreshPolicyRow>,
    /// Optional: 3.4 has no such animals.
    pub refresh_cycles: Table<RefreshCycleRow>,
    /// Viewpoints one-off against their script. Empty when the pack has none.
    pub viewpoint_oneoffs: ViewpointOneoffs,
    /// Empty when the pack has no `Server/SceneAbilityGroup.json`.
    pub scene_ability_groups: SceneAbilityGroups,
    /// Empty when the pack has no `Server/TeamAbilityZone.json`.
    pub team_ability_zones: TeamAbilityZones,
    /// Empty when the pack has no `Server/MaglevLine.json`.
    pub maglev_lines: Table<MaglevLineRow>,
    /// Empty when the pack has no `Server/ArcLight.json`.
    pub arc_lights: Table<ArcLightRow>,
    /// Empty when the pack has no `ServerMessageExcelConfigData`.
    pub server_messages: ServerMessages,
}

/// Collects every error of one area so a single start lists them all.
struct AreaLoad<'a> {
    pack: &'a PackDir,
    errors: Vec<PackError>,
}

impl<'a> AreaLoad<'a> {
    fn new(pack: &'a PackDir) -> Self {
        Self { pack, errors: Vec::new() }
    }

    fn rows<R: DeserializeOwned>(&mut self, path: &str) -> Vec<R> {
        read_rows(self.pack, path, Presence::Required).unwrap_or_else(|error| {
            self.errors.push(error);
            Vec::new()
        })
    }

    fn optional_rows<R: DeserializeOwned>(&mut self, path: &str) -> Vec<R> {
        read_rows(self.pack, path, Presence::Optional).unwrap_or_else(|error| {
            self.errors.push(error);
            Vec::new()
        })
    }

    fn table<R: Row>(&mut self, path: &str, rows: Vec<R>) -> Table<R> {
        Table::from_rows(path, rows).unwrap_or_else(|error| {
            self.errors.push(error);
            Table::default()
        })
    }

    fn read_table<R: Row + DeserializeOwned>(&mut self, path: &str) -> Table<R> {
        let rows = self.rows(path);
        self.table(path, rows)
    }

    fn optional_table<R: Row + DeserializeOwned>(&mut self, path: &str) -> Table<R> {
        let rows = self.optional_rows(path);
        self.table(path, rows)
    }

    /// Reads an optional mode's tables, any error of theirs closing the mode alone.
    fn mode<T: Default>(&self, mode: &str, read: impl FnOnce(&mut AreaLoad) -> T) -> T {
        let mut load = AreaLoad::new(self.pack);
        let tables = read(&mut load);

        mode_or_closed(self.pack, mode, tables, &load.errors)
    }

    fn finish<T>(self, tables: T) -> Result<T, Vec<PackError>> {
        if self.errors.is_empty() {
            Ok(tables)
        } else {
            Err(self.errors)
        }
    }
}

fn unknown_add_props(props: &[AddProp]) -> usize {
    props
        .iter()
        .filter(|prop| prop.prop_type == FightProp::Unknown)
        .count()
}

const AVATAR_UNKNOWN: &[UnknownField<AvatarRow>] = &[
    ("qualityType", |row| {
        usize::from(row.quality_type == QualityType::Unknown)
    }),
    ("weaponType", |row| {
        usize::from(row.weapon_type == WeaponType::Unknown)
    }),
    ("propGrowCurves.type", |row| {
        row.prop_grow_curves
            .iter()
            .filter(|curve| curve.prop_type == FightProp::Unknown)
            .count()
    }),
];

const AVATAR_PROMOTE_UNKNOWN: &[UnknownField<AvatarPromoteRow>] =
    &[("addProps.propType", |row| unknown_add_props(&row.add_props))];

const AVATAR_SKILL_UNKNOWN: &[UnknownField<AvatarSkillRow>] = &[("costElemType", |row| {
    usize::from(row.cost_elem_type == ElementType::Unknown)
})];

const PROUD_SKILL_UNKNOWN: &[UnknownField<ProudSkillRow>] =
    &[("addProps.propType", |row| unknown_add_props(&row.add_props))];

const OPEN_STATE_UNKNOWN: &[UnknownField<OpenStateRow>] = &[("cond.condType", |row| {
    row.cond
        .iter()
        .filter(|cond| cond.cond_type == OpenStateCondType::Unknown)
        .count()
})];

const MONSTER_UNKNOWN: &[UnknownField<MonsterRow>] = &[("propGrowCurves.type", |row| {
    row.prop_grow_curves
        .iter()
        .filter(|curve| curve.prop_type == FightProp::Unknown)
        .count()
})];

const SCENE_UNKNOWN: &[UnknownField<SceneRow>] = &[("type", |row| {
    usize::from(row.scene_type == SceneType::Unknown)
})];

const WORLD_AREA_UNKNOWN: &[UnknownField<WorldAreaRow>] = &[("areaType", |row| {
    usize::from(row.area_type == WorldAreaType::Unknown)
})];

const MATERIAL_UNKNOWN: &[UnknownField<MaterialRow>] = &[("itemType", |row| {
    usize::from(row.item_type == ItemType::Unknown)
})];

const MAIN_PROP_UNKNOWN: &[UnknownField<ReliquaryMainPropRow>] = &[("propType", |row| {
    usize::from(row.prop_type == FightProp::Unknown)
})];

const AFFIX_UNKNOWN: &[UnknownField<ReliquaryAffixRow>] = &[("propType", |row| {
    usize::from(row.prop_type == FightProp::Unknown)
})];

const WEAPON_UNKNOWN: &[UnknownField<WeaponRow>] = &[
    ("weaponProp.propType", |row| {
        row.weapon_prop
            .iter()
            .filter(|prop| prop.prop_type == FightProp::Unknown)
            .count()
    }),
    ("weaponType", |row| {
        usize::from(row.weapon_type == WeaponType::Unknown)
    }),
];

const RELIQUARY_UNKNOWN: &[UnknownField<ReliquaryRow>] = &[("equipType", |row| {
    usize::from(row.equip_type == EquipType::Unknown)
})];

const RELIQUARY_LEVEL_UNKNOWN: &[UnknownField<ReliquaryLevelRow>] =
    &[("addProps.propType", |row| unknown_add_props(&row.add_props))];

const EQUIP_AFFIX_UNKNOWN: &[UnknownField<EquipAffixRow>] =
    &[("addProps.propType", |row| unknown_add_props(&row.add_props))];

const WEAPON_PROMOTE_UNKNOWN: &[UnknownField<WeaponPromoteRow>] =
    &[("addProps.propType", |row| unknown_add_props(&row.add_props))];

impl AvatarTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let avatars: Vec<AvatarRow> = load.rows(AVATAR_EXCEL);
        warn_unknown(AVATAR_EXCEL, &avatars, AVATAR_UNKNOWN);

        let promotes: Vec<AvatarPromoteRow> = load.rows(AVATAR_PROMOTE_EXCEL);
        warn_unknown(AVATAR_PROMOTE_EXCEL, &promotes, AVATAR_PROMOTE_UNKNOWN);

        let open_states: Vec<OpenStateRow> = load.rows(OPEN_STATE_EXCEL);
        warn_unknown(OPEN_STATE_EXCEL, &open_states, OPEN_STATE_UNKNOWN);

        let skills: Vec<AvatarSkillRow> = load.rows(AVATAR_SKILL_EXCEL);
        warn_unknown(AVATAR_SKILL_EXCEL, &skills, AVATAR_SKILL_UNKNOWN);

        let proud_skills: Vec<ProudSkillRow> = load.rows(PROUD_SKILL_EXCEL);
        warn_unknown(PROUD_SKILL_EXCEL, &proud_skills, PROUD_SKILL_UNKNOWN);

        let fetters: Vec<FetterRow> = FETTER_EXCELS
            .iter()
            .flat_map(|path| load.rows::<FetterRow>(path))
            .collect();
        let tables = Self {
            avatars: load.table(AVATAR_EXCEL, avatars),
            skill_depots: load.read_table(AVATAR_SKILL_DEPOT_EXCEL),
            skills: load.table(AVATAR_SKILL_EXCEL, skills),
            curves: load.read_table(AVATAR_CURVE_EXCEL),
            promotes: MultiTable::from_rows(AVATAR_PROMOTE_EXCEL, promotes),
            player_levels: load.read_table(PLAYER_LEVEL_EXCEL),
            open_states: load.table(OPEN_STATE_EXCEL, open_states),
            costumes: load.read_table(AVATAR_COSTUME_EXCEL),
            replace_costumes: load.optional_table(AVATAR_REPLACE_COSTUME_EXCEL),
            extra_props: load.optional_table(AVATAR_EXTRA_PROP_EXCEL),
            flycloaks: load.read_table(AVATAR_FLYCLOAK_EXCEL),
            level_locks: load.read_table(PLAYER_LEVEL_LOCK_EXCEL),
            profile_pictures: load.read_table(PROFILE_PICTURE_EXCEL),
            overflow_transforms: load.read_table(OVERFLOW_TRANSFORM_EXCEL),
            hero_entities: load.read_table(AVATAR_HERO_ENTITY_EXCEL),
            proud_skills: load.table(PROUD_SKILL_EXCEL, proud_skills),
            talents: load.read_table(AVATAR_TALENT_EXCEL),
            levels: load.read_table(AVATAR_LEVEL_EXCEL),
            open_configs: OpenConfigTable::load(pack).unwrap_or_else(|mut errors| {
                load.errors.append(&mut errors);
                OpenConfigTable::default()
            }),
            trace_effects: load.read_table(AVATAR_TRACE_EFFECT_EXCEL),
            weapon_skins: load.read_table(AVATAR_WEAPON_SKIN_EXCEL),
            extra_levels: load.read_table(AVATAR_EXTRA_LEVEL_EXCEL),
            ability_groups: AbilityGroupTable::load(pack).unwrap_or_else(|mut errors| {
                load.errors.append(&mut errors);
                AbilityGroupTable::default()
            }),
            trials: load.read_table(TRIAL_AVATAR_EXCEL),
            trial_templates: load.read_table(TRIAL_AVATAR_TEMPLATE_EXCEL),
            trial_reliquaries: load.read_table(TRIAL_RELIQUARY_EXCEL),
            fetter_levels: load.read_table(FETTER_LEVEL_EXCEL),
            fetter_cards: MultiTable::from_rows(FETTER_CARD_EXCEL, load.rows(FETTER_CARD_EXCEL)),
            fetters: MultiTable::from_rows(FETTER_EXCELS[0], fetters),
            expeditions: load.read_table(EXPEDITION_EXCEL),
            renames: load.optional_table(AVATAR_RENAME_EXCEL),
            misc_renames: load.optional_table(MISC_RENAME_EXCEL),
            training_guide: load.optional_table(TRAINING_GUIDE_EXCEL),
            inappropriate_names: load.optional_table(AVATAR_INAPPROPRIATE_NAME_EXCEL),
            exclusive_rules: load.optional_table(EXCLUSIVE_RULE_OVERLAY),
            recommendations: load.optional_table(GAMEPLAY_RECOMMENDATION_OVERLAY),
            card_changes: load.optional_table(AVATAR_CARD_CHANGE_OVERLAY),
        };

        load.finish(tables)
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.avatars.len(),
            self.skill_depots.len(),
            self.skills.len(),
            self.curves.len(),
            self.promotes.len(),
            self.player_levels.len(),
            self.open_states.len(),
            self.costumes.len(),
            self.flycloaks.len(),
            self.level_locks.len(),
            self.profile_pictures.len(),
            self.overflow_transforms.len(),
            self.hero_entities.len(),
            self.proud_skills.len(),
            self.talents.len(),
            self.levels.len(),
            self.open_configs.len(),
            self.trace_effects.len(),
            self.weapon_skins.len(),
            self.extra_levels.len(),
            self.ability_groups.len(),
            self.trials.len(),
            self.trial_templates.len(),
            self.trial_reliquaries.len(),
            self.fetter_levels.len(),
            self.fetter_cards.len(),
            self.fetters.len(),
            self.expeditions.len(),
            self.renames.len(),
            self.misc_renames.len(),
            self.training_guide.len(),
            self.inappropriate_names.len(),
            self.exclusive_rules.len(),
            self.recommendations.len(),
            self.card_changes.len(),
        ]
    }

    /// The rename's inappropriate-name list: `name` is refused for that rename.
    pub fn is_inappropriate_name(&self, rename_id: u32, name: &str) -> bool {
        self.inappropriate_names.iter().any(|row| {
            row.rename_ids.contains(&rename_id) && row.names.iter().any(|listed| listed == name)
        })
    }

    /// An object no rule names is usable everywhere.
    pub fn exclusive_object_can_use(
        &self,
        rule_type: ExclusiveRuleType,
        object_id: u32,
        platform_type: u32,
    ) -> bool {
        let rule = self
            .exclusive_rules
            .iter()
            .find(|row| row.rule_type == rule_type && row.object_id == object_id);
        rule.is_none_or(|rule| rule.exclusive_platform.admits(platform_type))
    }

    /// The highest template level at or below `level`.
    pub fn trial_template(&self, level: u32) -> Option<&TrialAvatarTemplateRow> {
        self.trial_templates
            .iter()
            .take_while(|row| row.trial_avatar_level <= level)
            .last()
    }
}

impl WeaponTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let weapons: Vec<WeaponRow> = load.rows(WEAPON_EXCEL);
        warn_unknown(WEAPON_EXCEL, &weapons, WEAPON_UNKNOWN);

        let promotes: Vec<WeaponPromoteRow> = load.rows(WEAPON_PROMOTE_EXCEL);
        warn_unknown(WEAPON_PROMOTE_EXCEL, &promotes, WEAPON_PROMOTE_UNKNOWN);

        let tables = Self {
            weapons: load.table(WEAPON_EXCEL, weapons),
            curves: load.read_table(WEAPON_CURVE_EXCEL),
            promotes: MultiTable::from_rows(WEAPON_PROMOTE_EXCEL, promotes),
            levels: load.read_table(WEAPON_LEVEL_EXCEL),
            tps_weapons: load.optional_table(TPS_WEAPON_EXCEL),
            tps_accessories: load.optional_table(TPS_ACCESSORY_EXCEL),
            tps_ammunition: load.optional_table(TPS_AMMUNITION_EXCEL),
            snezhnaya_enhances: load.optional_table(SNEZHNAYA_ENHANCE_EXCEL),
        };

        load.finish(tables)
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.weapons.len(),
            self.curves.len(),
            self.promotes.len(),
            self.levels.len(),
            self.tps_weapons.len(),
            self.tps_accessories.len(),
            self.tps_ammunition.len(),
            self.snezhnaya_enhances.len(),
        ]
    }
}

impl ItemTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let rows = load.rows(CONST_VALUE_EXCEL);
        let const_values =
            ConstValues::from_rows(CONST_VALUE_EXCEL, rows).unwrap_or_else(|error| {
                load.errors.push(error);
                ConstValues::default()
            });

        let mut materials: Vec<MaterialRow> = load.rows(MATERIAL_EXCEL);
        warn_unknown(MATERIAL_EXCEL, &materials, MATERIAL_UNKNOWN);

        let marked = read_rows(pack, DROP_MATERIAL_OVERLAY, Presence::Optional)
            .and_then(|rows| mark_auto_enter_bag(DROP_MATERIAL_OVERLAY, &mut materials, rows));
        load.errors.extend(marked.err());

        let mut main_props: Vec<ReliquaryMainPropRow> = load.rows(RELIQUARY_MAIN_PROP_EXCEL);
        warn_unknown(RELIQUARY_MAIN_PROP_EXCEL, &main_props, MAIN_PROP_UNKNOWN);

        let weighed =
            read_rows(pack, MAIN_STAT_WEIGHT_OVERLAY, Presence::Optional).and_then(|weights| {
                weigh_main_props(MAIN_STAT_WEIGHT_OVERLAY, &mut main_props, weights)
            });

        load.errors.extend(weighed.err());

        let main_prop_guarantees = read_rows(pack, MAIN_PROP_GUARANTEE_OVERLAY, Presence::Optional)
            .and_then(|rows| main_prop_guarantees(MAIN_PROP_GUARANTEE_OVERLAY, &main_props, rows))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                Table::default()
            });

        let mut affixes: Vec<ReliquaryAffixRow> = load.rows(RELIQUARY_AFFIX_EXCEL);
        warn_unknown(RELIQUARY_AFFIX_EXCEL, &affixes, AFFIX_UNKNOWN);

        let weighed = read_rows(pack, SUB_STAT_WEIGHT_OVERLAY, Presence::Optional)
            .and_then(|weights| weigh_affixes(SUB_STAT_WEIGHT_OVERLAY, &mut affixes, weights));
        load.errors.extend(weighed.err());

        let reliquaries: Vec<ReliquaryRow> = load.rows(RELIQUARY_EXCEL);
        warn_unknown(RELIQUARY_EXCEL, &reliquaries, RELIQUARY_UNKNOWN);

        let levels: Vec<ReliquaryLevelRow> = load.rows(RELIQUARY_LEVEL_EXCEL);
        warn_unknown(RELIQUARY_LEVEL_EXCEL, &levels, RELIQUARY_LEVEL_UNKNOWN);

        let equip_affixes: Vec<EquipAffixRow> = load.rows(EQUIP_AFFIX_EXCEL);
        warn_unknown(EQUIP_AFFIX_EXCEL, &equip_affixes, EQUIP_AFFIX_UNKNOWN);

        let mut reliquary_powerups: Vec<ReliquaryPowerupRow> = load.rows(RELIQUARY_POWERUP_EXCEL);
        let weighed =
            read_rows(pack, POWERUP_WEIGHT_OVERLAY, Presence::Optional).and_then(|weights| {
                weigh_powerups(POWERUP_WEIGHT_OVERLAY, &mut reliquary_powerups, weights)
            });

        load.errors.extend(weighed.err());

        let material_deletes = read_rows(pack, MATERIAL_DELETE_OVERLAY, Presence::Optional)
            .and_then(|rows| material_deletes(MATERIAL_DELETE_OVERLAY, &materials, rows))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                Table::default()
            });

        let item_limits = load_item_limits(pack).unwrap_or_else(|error| {
            load.errors.push(error);
            ItemLimits::default()
        });

        let wisp_cage_rules = WispCageRules::from_rows(
            &const_values,
            load.optional_rows(WISP_CAGE_EXCEL),
            &load.optional_rows(WISP_CAGE_DROP_EXCEL),
            &load.optional_rows(REWARD_PREVIEW_EXCEL),
        );

        let tables = Self {
            reliquary_offers: load.mode("the Artifact Transmuter", |load| {
                load.optional_table(RELIQUARY_OFFER_EXCEL)
            }),
            reliquary_lock_options: load.mode("the lock assistance's options", |load| {
                load.optional_table(RELIQUARY_LOCK_OPTION_EXCEL)
            }),
            reliquary_offer_rules: ReliquaryOfferRules::from_const_values(&const_values),
            reliquary_dust_rules: ReliquaryDustRules::from_const_values(&const_values),
            wisp_cage_rules,
            const_values,
            materials: load.table(MATERIAL_EXCEL, materials),
            reliquaries: load.table(RELIQUARY_EXCEL, reliquaries),
            furniture: load.read_table(FURNITURE_EXCEL),
            reliquary_main_props: load.table(RELIQUARY_MAIN_PROP_EXCEL, main_props),
            reliquary_affixes: load.table(RELIQUARY_AFFIX_EXCEL, affixes),
            reliquary_levels: load.table(RELIQUARY_LEVEL_EXCEL, levels),
            reliquary_sets: load.read_table(RELIQUARY_SET_EXCEL),
            main_prop_guarantees,
            equip_affixes: load.table(EQUIP_AFFIX_EXCEL, equip_affixes),
            reliquary_powerups,
            buffs: load.read_table(BUFF_EXCEL),
            share_cds: load.read_table(SHARE_CD_EXCEL),
            material_deletes,
            item_limits,
            miracle_rings: load.optional_table(MIRACLE_RING_EXCEL),
            miracle_ring_drops: load.optional_table(MIRACLE_RING_DROP_EXCEL),
        };

        load.finish(tables)
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.const_values.len(),
            self.materials.len(),
            self.reliquaries.len(),
            self.furniture.len(),
            self.reliquary_main_props.len(),
            self.reliquary_affixes.len(),
            self.reliquary_levels.len(),
            self.reliquary_sets.len(),
            self.equip_affixes.len(),
            self.reliquary_powerups.len(),
            self.buffs.len(),
            self.share_cds.len(),
        ]
    }
}

fn load_item_limits(pack: &PackDir) -> Result<ItemLimits, PackError> {
    let caps = read_rows(pack, ITEM_LIMIT_OVERLAY, Presence::Optional)?;
    let controls = read_rows(pack, OUTPUT_CONTROL_LIMIT_OVERLAY, Presence::Optional)?;

    item_limits(
        ITEM_LIMIT_OVERLAY,
        caps,
        OUTPUT_CONTROL_LIMIT_OVERLAY,
        controls,
    )
}

impl DropTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let mut files = Vec::new();
        for path in [DROP_OVERLAY, DROP_SUB_OVERLAY] {
            match read_rows::<DropFileRow>(pack, path, Presence::Optional) {
                Ok(rows) => files.push((path, rows)),
                Err(error) => load.errors.push(error),
            }
        }

        let drops = drop_table(files).unwrap_or_else(|error| {
            load.errors.push(error);
            Table::default()
        });

        let chest_drops = read_rows(pack, CHEST_DROP_OVERLAY, Presence::Optional)
            .and_then(|rows| ChestDrops::from_rows(CHEST_DROP_OVERLAY, rows))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                ChestDrops::default()
            });

        let chest_drop_fixes = read_rows(pack, CHEST_DROP_FIX_OVERLAY, Presence::Optional)
            .and_then(|rows| ChestDropFixes::from_rows(CHEST_DROP_FIX_OVERLAY, rows))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                ChestDropFixes::default()
            });

        let monster_drop_tags = read_rows(pack, MONSTER_DROP_TAG_OVERLAY, Presence::Optional)
            .and_then(|rows| ChestDrops::from_rows(MONSTER_DROP_TAG_OVERLAY, rows))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                ChestDrops::default()
            });

        let subfields = read_rows(pack, DROP_SUBFIELD_OVERLAY, Presence::Optional)
            .and_then(|drops| {
                let entities = read_rows(pack, ENTITY_SUBFIELD_OVERLAY, Presence::Optional)?;
                SubfieldDrops::from_rows(ENTITY_SUBFIELD_OVERLAY, drops, entities)
            })
            .unwrap_or_else(|error| {
                load.errors.push(error);
                SubfieldDrops::default()
            });

        let rewards = load.read_table(REWARD_EXCEL);
        let reward_controls = load.optional_table(REWARD_CONTROL_OVERLAY);
        let mails = load.read_table(MAIL_EXCEL);
        let birthday_mails = load.optional_table(BIRTHDAY_MAIL_EXCEL);

        load.finish(Self {
            drops,
            rewards,
            reward_controls,
            mails,
            birthday_mails,
            chest_drops,
            chest_drop_fixes,
            monster_drop_tags,
            subfields,
        })
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.drops.len(),
            self.rewards.len(),
            self.reward_controls.len(),
            self.mails.len(),
            self.birthday_mails.len(),
            self.chest_drops.len(),
            self.chest_drop_fixes.len(),
            self.monster_drop_tags.len(),
            self.subfields.len(),
        ]
    }
}

impl GadgetTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let configs = GadgetConfigs::load(pack).unwrap_or_else(|mut errors| {
            load.errors.append(&mut errors);
            GadgetConfigs::default()
        });

        let fish = load.optional_table(FISH_EXCEL);
        let fish_drops = read_rows(pack, FISH_DROP_OVERLAY, Presence::Optional)
            .and_then(|rows| check_fish_drops(FISH_DROP_OVERLAY, rows, &fish))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                Table::default()
            });

        let tables = Self {
            gadgets: load.read_table(GADGET_EXCEL),
            gathers: load.read_table(GATHER_EXCEL),
            gather_bundles: load.optional_table(GATHER_BUNDLE_EXCEL),
            interacts: load.read_table(GADGET_INTERACT_EXCEL),
            props: load.read_table(GADGET_PROP_EXCEL),
            curves: load.read_table(GADGET_CURVE_EXCEL),
            configs,
            controllers: read_rows(pack, GADGET_CONTROLLER_OVERLAY, Presence::Optional)
                .and_then(|rows| Table::from_rows(GADGET_CONTROLLER_OVERLAY, rows))
                .unwrap_or_else(|error| {
                    load.errors.push(error);
                    Table::default()
                }),
            chains: load.read_table(GADGET_CHAIN_EXCEL),
            fish_pools: load.optional_table(FISH_POOL_EXCEL),
            fish,
            fish_drops,
            fish_stocks: load.optional_table(FISH_STOCK_EXCEL),
            fish_baits: load.optional_table(FISH_BAIT_EXCEL),
            tree_drops: load.optional_table(TREE_DROP_EXCEL),
            true_ice: load.mode("True Ice", |load| load.optional_table(TRUE_ICE_EXCEL)),
            ice_creatures: load.mode("the ice creatures", read_ice_creatures),
            vehicles: load.optional_table(VEHICLE_EXCEL),
            snezhnaya_trains: load.mode("the Snezhnaya train", read_trains),
            curve_paths: load.mode("the gadget curves", |load| {
                load.optional_table(GADGET_CURVE_OVERLAY)
            }),
            deshret_obelisks: load.mode("the Deshret obelisks' chests", |load| {
                load.optional_table(DESHRET_OBELISK_EXCEL)
            }),
        };

        load.finish(tables)
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.gadgets.len(),
            self.gathers.len(),
            self.gather_bundles.len(),
            self.interacts.len(),
            self.props.len(),
            self.curves.len(),
            self.configs.len(),
            self.controllers.len(),
            self.chains.len(),
            self.fish_pools.len(),
            self.fish.len(),
            self.fish_drops.len(),
            self.fish_stocks.len(),
            self.fish_baits.len(),
            self.tree_drops.len(),
            self.true_ice.len(),
            self.ice_creatures.creatures.len(),
            self.ice_creatures.gadgets.len(),
            self.ice_creatures.areas.len(),
            self.ice_creatures.dungeons.len(),
            self.ice_creatures.misc.len(),
            self.ice_creatures.free_energy.len(),
            self.ice_creatures.unlocks.len(),
            self.ice_creatures.prototypes.len(),
            self.vehicles.len(),
            self.snezhnaya_trains.overall.len(),
            self.snezhnaya_trains.tracks.len(),
            self.snezhnaya_trains.curves.len(),
            self.snezhnaya_trains.paths.len(),
            self.snezhnaya_trains.rides.len(),
            self.snezhnaya_trains.stations.len(),
            self.curve_paths.len(),
            self.deshret_obelisks.len(),
        ]
    }
}

fn read_ice_creatures(load: &mut AreaLoad) -> IceCreatureTables {
    IceCreatureTables {
        creatures: load.optional_table(ICE_CREATURE_EXCEL),
        gadgets: load.optional_table(ICE_CREATURE_GADGET_EXCEL),
        areas: load.optional_rows(ICE_CREATURE_AREA_EXCEL),
        dungeons: load.optional_rows(ICE_CREATURE_DUNGEON_EXCEL),
        misc: load.optional_rows(ICE_CREATURE_MISC_EXCEL),
        free_energy: load.optional_rows(ICE_CREATURE_FREE_ENERGY_EXCEL),
        unlocks: load.optional_table(ICE_CREATURE_UNLOCK_OVERLAY),
        prototypes: load.optional_table(ICE_CREATURE_PROTOTYPE_OVERLAY),
    }
}

fn read_trains(load: &mut AreaLoad) -> SnezhnayaTrainTables {
    let paths = load.optional_rows(TRAIN_PATH_BINOUT);
    let paths = load.table(TRAIN_PATH_BINOUT, first_paths(TRAIN_PATH_BINOUT, paths));

    SnezhnayaTrainTables {
        overall: load.optional_table(TRAIN_OVERALL_EXCEL),
        tracks: load.optional_table(TRAIN_TRACK_EXCEL),
        curves: load.optional_table(TRAIN_CURVE_EXCEL),
        paths,
        rides: load.optional_table(TRAIN_RIDE_OVERLAY),
        stations: load.optional_table(TRAIN_STATION_EXCEL),
    }
}

/// Allies grow on `GROW_CURVE_DEFENDING`, which only the gadgets' table has.
fn add_gadget_curves(curves: &mut [MonsterCurveRow], gadgets: Vec<GadgetCurveRow>) {
    let mut by_level: HashMap<u32, Vec<GadgetCurveInfo>> = gadgets
        .into_iter()
        .map(|row| (row.level, row.curve_infos))
        .collect();

    for row in curves {
        for info in by_level.remove(&row.level).unwrap_or_default() {
            if row.value(&info.grow_curve).is_none() {
                row.curve_infos
                    .push(CurveInfo { grow_curve: info.grow_curve, value: info.value });
            }
        }
    }
}

impl MonsterTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let monsters: Vec<MonsterRow> = load.rows(MONSTER_EXCEL);
        warn_unknown(MONSTER_EXCEL, &monsters, MONSTER_UNKNOWN);

        let relationships: Vec<MonsterRelationshipRow> = load.rows(MONSTER_RELATIONSHIP_EXCEL);
        let overloads: Vec<MonsterRelOverloadRow> = load.optional_rows(MONSTER_REL_OVERLOAD_EXCEL);
        let checked = MonsterPolyDrops::check_overloads(
            MONSTER_REL_OVERLOAD_EXCEL,
            &relationships,
            &overloads,
        );
        if let Err(error) = checked {
            load.errors.push(error);
        }

        let poly_drops =
            MonsterPolyDrops::from_rows(MONSTER_RELATIONSHIP_EXCEL, &relationships, &overloads)
                .unwrap_or_else(|error| {
                    load.errors.push(error);
                    MonsterPolyDrops::default()
                });

        let mut drop_tag_limits =
            MonsterDropTagLimits::from_rows(MONSTER_RELATIONSHIP_EXCEL, relationships)
                .unwrap_or_else(|error| {
                    load.errors.push(error);
                    MonsterDropTagLimits::default()
                });

        if let Err(error) = drop_tag_limits.add_overloads(MONSTER_REL_OVERLOAD_EXCEL, &overloads) {
            load.errors.push(error);
        }

        let mut curves: Vec<MonsterCurveRow> = load.rows(MONSTER_CURVE_EXCEL);
        add_gadget_curves(&mut curves, load.optional_rows(GADGET_CURVE_EXCEL));

        let tables = Self {
            monsters: load.table(MONSTER_EXCEL, monsters),
            curves: load.table(MONSTER_CURVE_EXCEL, curves),
            describes: load.read_table(MONSTER_DESCRIBE_EXCEL),
            special_names: MultiTable::from_rows(
                MONSTER_SPECIAL_NAME_EXCEL,
                load.rows(MONSTER_SPECIAL_NAME_EXCEL),
            ),
            animal_describes: load.read_table(ANIMAL_DESCRIBE_EXCEL),
            affixes: load.read_table(MONSTER_AFFIX_EXCEL),
            multi_players: load.read_table(ENTITY_MULTI_PLAYER_EXCEL),
            env_animal_gathers: load.read_table(ENV_ANIMAL_GATHER_EXCEL),
            env_animal_weights: load.rows(ENV_ANIMAL_WEIGHT_EXCEL),
            captures: load.read_table(CAPTURE_EXCEL),
            capture_tag_configs: load.read_table(CAPTURE_TAGS_EXCEL),
            drop_tag_limits,
            poly_drops,
        };

        load.finish(tables)
    }

    /// An animal's own id, else digits 2 to 6 of the id.
    pub fn creature_describe_id(&self, monster_id: MonsterId) -> Option<u32> {
        if self.animal_describes.contains(monster_id.0) {
            return Some(monster_id.0);
        }
        self.type_describe(monster_id).map(|row| row.id)
    }

    /// The monster's type describe row. Never an animal's.
    pub fn type_describe(&self, monster_id: MonsterId) -> Option<&MonsterDescribeRow> {
        self.describes.get(monster_type_id(monster_id)?)
    }

    /// The drop tag of a poly drop type.
    ///
    /// `None` for any other monster.
    pub fn poly_drop_tag(
        &self,
        monster_id: MonsterId,
        value: impl FnOnce(&str) -> Option<f32>,
    ) -> Option<&str> {
        self.poly_drops
            .drop_tag(monster_type_id(monster_id)?, value)
    }

    /// The monster's non-zero capture types.
    pub fn capture_tags(&self, monster: MonsterId) -> BTreeSet<u32> {
        let Some(row) = self.captures.get(monster) else {
            return BTreeSet::new();
        };
        let types = row.tags.iter().map(|tag| tag.capture_type);

        types.filter(|&capture_type| capture_type != 0).collect()
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.monsters.len(),
            self.curves.len(),
            self.describes.len(),
            self.special_names.len(),
            self.animal_describes.len(),
            self.affixes.len(),
            self.multi_players.len(),
            self.env_animal_gathers.len(),
            self.env_animal_weights.len(),
            self.captures.len(),
            self.capture_tag_configs.len(),
        ]
    }
}

/// Digits 2 to 6 of the id.
fn monster_type_id(monster_id: MonsterId) -> Option<u32> {
    monster_id.0.to_string().get(1..6)?.parse().ok()
}

impl NpcTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let npcs: Vec<NpcRow> = load.rows(NPC_EXCEL);
        let first_mets: Table<NpcFirstMetRow> = load.optional_table(NPC_FIRST_MET_EXCEL);
        if let Err(error) = check_first_mets(NPC_EXCEL, &npcs, &first_mets) {
            load.errors.push(error);
        }

        let tables = Self { npcs: load.table(NPC_EXCEL, npcs) };

        load.finish(tables)
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![self.npcs.len()]
    }
}

impl CraftTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let tables = Self {
            recipes: load.read_table(COOK_RECIPE_EXCEL),
            bonuses: load.read_table(COOK_BONUS_EXCEL),
            compounds: load.read_table(COMPOUND_EXCEL),
            compound_boosts: load.read_table(COMPOUND_BOOST_EXCEL),
            forges: load.read_table(FORGE_EXCEL),
            forge_updates: load.read_table(FORGE_UPDATE_EXCEL),
            combines: load.read_table(COMBINE_EXCEL),
            reliquary_decomposes: load.read_table(RELIQUARY_DECOMPOSE_EXCEL),
        };

        load.finish(tables)
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.recipes.len(),
            self.bonuses.len(),
            self.compounds.len(),
            self.compound_boosts.len(),
            self.forges.len(),
            self.forge_updates.len(),
            self.combines.len(),
            self.reliquary_decomposes.len(),
        ]
    }
}

impl WorldSpawnTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let tables = Self { spawns: load.read_table(WORLD_SPAWNS_OVERLAY) };

        load.finish(tables)
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![self.spawns.len()]
    }
}

impl WatcherTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let (local_legends, local_legend_rewards) = load.mode("the Local Legends", |load| {
            (
                load.optional_table(LOCAL_LEGEND_EXCEL),
                load.optional_table(LOCAL_LEGEND_REWARD_EXCEL),
            )
        });
        let tables = Self {
            globals: load.read_table(GLOBAL_WATCHER_EXCEL),
            push_tips: load.read_table(PUSH_TIPS_EXCEL),
            catalogs: load.read_table(CATALOG_EXCEL),
            worlds: load.read_table(WORLD_WATCHER_EXCEL),
            local_legends,
            local_legend_rewards,
        };

        load.finish(tables)
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.globals.len(),
            self.push_tips.len(),
            self.catalogs.len(),
            self.worlds.len(),
        ]
    }
}

impl AchievementTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let tables = Self {
            achievements: load.read_table(ACHIEVEMENT_EXCEL),
            goals: load.read_table(ACHIEVEMENT_GOAL_EXCEL),
            animal_codex: load.read_table(ANIMAL_CODEX_EXCEL),
            weapon_codex: load.read_table(WEAPON_CODEX_EXCEL),
            material_codex: load.read_table(MATERIAL_CODEX_EXCEL),
            quest_codex: load.read_table(QUEST_CODEX_EXCEL),
            view_codex: load.read_table(VIEW_CODEX_EXCEL),
            push_tips_codex: load.read_table(PUSH_TIPS_CODEX_EXCEL),
            books_codex: load.read_table(BOOKS_CODEX_EXCEL),
            reliquary_codex: load.read_table(RELIQUARY_CODEX_EXCEL),
        };

        load.finish(tables)
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.achievements.len(),
            self.goals.len(),
            self.animal_codex.len(),
            self.weapon_codex.len(),
            self.material_codex.len(),
            self.quest_codex.len(),
            self.view_codex.len(),
            self.push_tips_codex.len(),
            self.books_codex.len(),
            self.reliquary_codex.len(),
        ]
    }
}

impl GachaTables {
    /// The gacha area alone, so a running game can read it again (`gacha reload`).
    pub fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let banners = load.optional_rows(GACHA_BANNER_OVERLAY);
        let prob_rules = load.optional_rows(GACHA_PROB_RULE_OVERLAY);
        let rules = load.optional_rows(GACHA_RULE_OVERLAY);
        let wishes = load.optional_rows(GACHA_WISH_OVERLAY);
        let token_drops = load.optional_rows(GACHA_TOKEN_DROP_OVERLAY);
        let pool_rows = load.optional_rows(GACHA_POOL_OVERLAY);

        let tables = Self {
            banners: load.table(GACHA_BANNER_OVERLAY, banners),
            pools: MultiTable::from_rows(GACHA_POOL_OVERLAY, pool_rows),
            prob_rules: load.table(GACHA_PROB_RULE_OVERLAY, prob_rules),
            rules: load.table(GACHA_RULE_OVERLAY, rules),
            wishes: load.table(GACHA_WISH_OVERLAY, wishes),
            token_drops: load.table(GACHA_TOKEN_DROP_OVERLAY, token_drops),
            restricts: load.optional_table(GACHA_RESTRICT_EXCEL),
        };

        load.finish(tables)
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.banners.len(),
            self.pools.len(),
            self.prob_rules.len(),
            self.rules.len(),
            self.wishes.len(),
            self.token_drops.len(),
            self.restricts.len(),
        ]
    }
}

impl TowerTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let schedules = load.read_table(TOWER_SCHEDULE_EXCEL);
        let overrides = read_rows(pack, TOWER_SCHEDULE_OVERLAY, Presence::Optional)
            .and_then(|rows| check_overrides(&schedules, rows))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                Table::default()
            });

        let tables = Self {
            schedules,
            floors: load.read_table(TOWER_FLOOR_EXCEL),
            levels: load.read_table(TOWER_LEVEL_EXCEL),
            rewards: load.read_table(TOWER_REWARD_EXCEL),
            buffs: load.read_table(TOWER_BUFF_EXCEL),
            skip_floors: load.read_table(TOWER_SKIP_FLOOR_EXCEL),
            overrides,
        };

        load.finish(tables)
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.schedules.len(),
            self.floors.len(),
            self.levels.len(),
            self.rewards.len(),
            self.buffs.len(),
            self.skip_floors.len(),
            self.overrides.len(),
        ]
    }
}

impl RoleCombatTables {
    /// Never fails: a pack from before the acts were rolled leaves the mode closed.
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let load = AreaLoad::new(pack);
        let echoes = load.mode("Envisaged Echoes", |load| CharMasterTables {
            levels: load.optional_table(CHAR_MASTER_LEVEL_EXCEL),
            keys: load.optional_table(CHAR_MASTER_KEY_EXCEL),
            overall: load.optional_table(CHAR_MASTER_OVERALL_EXCEL),
            phases: load.optional_table(CHAR_MASTER_PHASE_OVERLAY),
        });
        let theater = load.mode("the Imaginarium Theater", Self::read_theater);

        load.finish(Self { echoes, ..theater })
    }

    fn read_theater(load: &mut AreaLoad) -> Self {
        let rounds = load.read_table(ROLE_COMBAT_ROUND_OVERLAY);
        let fights = load.read_table(ROLE_COMBAT_LEVEL_FIGHT_OVERLAY);
        // An older pack names the client tables' columns otherwise, so we don't even read them.
        if !load.errors.is_empty() {
            return Self::default();
        }

        Self {
            schedules: load.read_table(ROLE_COMBAT_SCHEDULE_EXCEL),
            avatar_configs: load.read_table(ROLE_COMBAT_AVATAR_CONFIG_EXCEL),
            difficulties: load.read_table(ROLE_COMBAT_DIFFICULTY_EXCEL),
            fight_rules: load.read_table(ROLE_COMBAT_FIGHT_RULE_EXCEL),
            levels: load.read_table(ROLE_COMBAT_LEVEL_EXCEL),
            targets: load.read_table(ROLE_COMBAT_TARGET_EXCEL),
            rewards: load.read_table(ROLE_COMBAT_REWARD_EXCEL),
            medal_rewards: load.read_table(ROLE_COMBAT_MEDAL_REWARD_EXCEL),
            one_off_rewards: load.read_table(ROLE_COMBAT_ONE_OFF_REWARD_EXCEL),
            one_off_tarot_rewards: load.read_table(ROLE_COMBAT_ONE_OFF_TAROT_REWARD_EXCEL),
            chances: load.read_table(ROLE_COMBAT_CHANCE_EXCEL),
            chance_effects: load.read_table(ROLE_COMBAT_CHANCE_EFFECT_EXCEL),
            build_tags: load.read_table(ROLE_COMBAT_BUILD_TAG_EXCEL),
            builds: load.read_table(ROLE_COMBAT_BUILD_EXCEL),
            fights,
            rounds,
            echoes: CharMasterTables::default(),
        }
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.schedules.len(),
            self.avatar_configs.len(),
            self.difficulties.len(),
            self.fight_rules.len(),
            self.levels.len(),
            self.targets.len(),
            self.rewards.len(),
            self.medal_rewards.len(),
            self.one_off_rewards.len(),
            self.one_off_tarot_rewards.len(),
            self.chances.len(),
            self.chance_effects.len(),
            self.build_tags.len(),
            self.builds.len(),
            self.fights.len(),
            self.rounds.len(),
            self.echoes.levels.len(),
            self.echoes.keys.len(),
            self.echoes.overall.len(),
            self.echoes.phases.len(),
        ]
    }
}

impl ExplorationTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let mut bundles: Vec<GroupLinksBundleRow> = load.rows(GROUP_LINK_BUNDLE_EXCEL);
        let defaulted = read_rows(pack, GROUP_LINK_DEFAULT_OVERLAY, Presence::Optional)
            .and_then(|rows| set_default_activate(GROUP_LINK_DEFAULT_OVERLAY, &mut bundles, rows));
        load.errors.extend(defaulted.err());

        let death_zones = read_rows(pack, DEATH_ZONE_OVERLAY, Presence::Optional)
            .and_then(|rows| check_death_zones(DEATH_ZONE_OVERLAY, rows))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                Table::default()
            });

        let regional_plays = read_regional_plays(pack).unwrap_or_else(|error| {
            load.errors.push(error);
            RegionalPlayConfigs::default()
        });

        let tables = Self {
            aranara_collections: load.read_table(ARANARA_COLLECTION_EXCEL),
            blossom_camps: load.read_table(BLOSSOM_CAMP_EXCEL),
            blossom_chests: load.read_table(BLOSSOM_CHEST_EXCEL),
            blossom_opens: load.read_table(BLOSSOM_OPEN_EXCEL),
            blossom_refreshes: load.read_table(BLOSSOM_REFRESH_EXCEL),
            blossom_section_orders: load.read_table(BLOSSOM_SECTION_ORDER_EXCEL),
            revise_level_grows: load.read_table(REVISE_LEVEL_GROW_EXCEL),
            city_levelups: load.read_table(CITY_LEVELUP_EXCEL),
            death_zones,
            regional_plays,
            dungeon_map_areas: load.read_table(DUNGEON_MAP_AREA_EXCEL),
            explore_materials: load.read_table(EXPLORE_MATERIAL_EXCEL),
            explore_totals: load.read_table(EXPLORE_AREA_TOTAL_EXCEL),
            group_link_bundles: load.table(GROUP_LINK_BUNDLE_EXCEL, bundles),
            group_link_rewards: load.read_table(GROUP_LINK_REWARD_EXCEL),
            hunting_clue_gathers: load.read_table(HUNTING_CLUE_GATHER_EXCEL),
            hunting_clue_monsters: load.read_table(HUNTING_CLUE_MONSTER_EXCEL),
            hunting_groups: load.read_table(HUNTING_GROUP_EXCEL),
            hunting_monsters: load.read_table(HUNTING_MONSTER_EXCEL),
            hunting_refreshes: load.read_table(HUNTING_REFRESH_EXCEL),
            hunting_regions: load.read_table(HUNTING_REGION_EXCEL),
            reputation_cities: load.read_table(REPUTATION_CITY_EXCEL),
            reputation_levels: load.read_table(REPUTATION_LEVEL_EXCEL),
            reputation_explores: load.read_table(REPUTATION_EXPLORE_EXCEL),
            reputation_quests: load.read_table(REPUTATION_QUEST_EXCEL),
            reputation_requests: load.read_table(REPUTATION_REQUEST_EXCEL),
            reputation_entrances: load.read_table(REPUTATION_ENTRANCE_EXCEL),
            region_searches: load.optional_table(REGION_SEARCH_EXCEL),
            region_search_conds: load.optional_table(REGION_SEARCH_COND_EXCEL),
            region_search_regions: load.optional_table(REGION_SEARCH_REGION_EXCEL),
            routine_details: load.read_table(ROUTINE_DETAIL_EXCEL),
            routine_types: load.read_table(ROUTINE_TYPE_EXCEL),
            investigations: load.read_table(INVESTIGATION_EXCEL),
            investigation_targets: load.read_table(INVESTIGATION_TARGET_EXCEL),
            investigation_monsters: load.read_table(INVESTIGATION_MONSTER_EXCEL),
            michiae_anti_erosions: load.optional_table(MICHIAE_ANTI_EROSION_EXCEL),
            michiae_erosion_areas: load.optional_table(MICHIAE_EROSION_AREA_EXCEL),
            death_region_levels: load.optional_table(DEATH_REGION_LEVEL_EXCEL),
            offering_levels: load.read_table(OFFERING_LEVEL_EXCEL),
            offering_open_states: load.read_table(OFFERING_OPEN_STATE_EXCEL),
            offering_paris: load.optional_table(OFFERING_PARI_EXCEL),
            offering_versions: load.read_table(OFFERING_VERSION_EXCEL),
            tribes: load.read_table(TRIBE_EXCEL),
            tribe_levels: load.read_table(TRIBE_LEVEL_EXCEL),
            tribe_explores: load.read_table(TRIBE_EXPLORE_EXCEL),
            tribe_quests: load.read_table(TRIBE_QUEST_EXCEL),
            tribe_entrances: load.optional_table(TRIBE_ENTRANCE_EXCEL),
            natlan_bounty_regions: load.optional_table(NATLAN_BOUNTY_REGION_EXCEL),
            natlan_bounty_monsters: load.optional_table(NATLAN_BOUNTY_MONSTER_EXCEL),
            natlan_bounty_bundles: load.optional_table(NATLAN_BOUNTY_BUNDLE_EXCEL),
            donations: load.optional_table(DONATION_EXCEL),
            city_total_rewards: load.optional_table(CITY_TOTAL_REWARD_EXCEL),
            npc_intelligence: load.optional_table(NPC_INTELLIGENCE_EXCEL),
            intelligence_goods: load.optional_table(INTELLIGENCE_GOODS_EXCEL),
            intelligence_rules: IntelligenceRules::of(
                &load.optional_rows::<IntelligenceConstRow>(INTELLIGENCE_CONST_EXCEL),
            ),
        };

        load.finish(tables)
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.aranara_collections.len(),
            self.blossom_camps.len(),
            self.blossom_chests.len(),
            self.blossom_opens.len(),
            self.blossom_refreshes.len(),
            self.blossom_section_orders.len(),
            self.revise_level_grows.len(),
            self.city_levelups.len(),
            self.death_zones.len(),
            self.regional_plays.len(),
            self.dungeon_map_areas.len(),
            self.explore_materials.len(),
            self.explore_totals.len(),
            self.group_link_bundles.len(),
            self.group_link_rewards.len(),
            self.hunting_clue_gathers.len(),
            self.hunting_clue_monsters.len(),
            self.hunting_groups.len(),
            self.hunting_monsters.len(),
            self.hunting_refreshes.len(),
            self.hunting_regions.len(),
            self.reputation_cities.len(),
            self.reputation_levels.len(),
            self.reputation_explores.len(),
            self.reputation_quests.len(),
            self.reputation_requests.len(),
            self.reputation_entrances.len(),
            self.region_searches.len(),
            self.region_search_conds.len(),
            self.region_search_regions.len(),
            self.routine_details.len(),
            self.routine_types.len(),
            self.investigations.len(),
            self.investigation_targets.len(),
            self.investigation_monsters.len(),
            self.michiae_anti_erosions.len(),
            self.michiae_erosion_areas.len(),
            self.death_region_levels.len(),
            self.offering_levels.len(),
            self.offering_open_states.len(),
            self.offering_paris.len(),
            self.offering_versions.len(),
            self.tribes.len(),
            self.tribe_levels.len(),
            self.tribe_explores.len(),
            self.tribe_quests.len(),
            self.tribe_entrances.len(),
            self.natlan_bounty_regions.len(),
            self.natlan_bounty_monsters.len(),
            self.natlan_bounty_bundles.len(),
            self.donations.len(),
            self.city_total_rewards.len(),
            self.npc_intelligence.len(),
            self.intelligence_goods.len(),
        ]
    }

    /// The first handbook enemy row listing it.
    pub fn monster_category(&self, monster_id: MonsterId) -> Option<MonsterCategory> {
        let mut enemies = self.investigation_monsters.iter();
        let enemy = enemies.find(|enemy| enemy.monster_id_list.contains(&monster_id))?;

        Some(enemy.monster_category)
    }
}

/// An override must name a schedule the excel has and end after it starts.
fn check_overrides(
    schedules: &Table<TowerScheduleRow>,
    rows: Vec<TowerScheduleOverride>,
) -> Result<Table<TowerScheduleOverride>, PackError> {
    for (row, entry) in rows.iter().enumerate() {
        let message = if !schedules.contains(entry.schedule_id) {
            format!("schedule {} has no excel row", entry.schedule_id)
        } else if entry.end <= entry.start {
            "end is not after start".to_owned()
        } else {
            continue;
        };

        let path = TOWER_SCHEDULE_OVERLAY.to_owned();

        return Err(PackError::Invalid { path, row, message });
    }

    Table::from_rows(TOWER_SCHEDULE_OVERLAY, rows)
}

impl DungeonTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let dungeon_rows = load.rows(DUNGEON_EXCEL);
        let dungeons = check_prev_dungeons(DUNGEON_EXCEL, dungeon_rows).unwrap_or_else(|error| {
            load.errors.push(error);
            Table::default()
        });

        let mut scores: Vec<MpPlayScoreRow> = load.optional_rows(MP_PLAY_SCORE_EXCEL);
        scores.retain(MpPlayScoreRow::has_known_type);

        let count_rows = load.optional_rows(CHALLENGE_COUNT_OVERLAY);
        let challenge_counts = challenge_counts(CHALLENGE_COUNT_OVERLAY, count_rows)
            .unwrap_or_else(|error| {
                load.errors.push(error);
                Table::default()
            });

        let tables = Self {
            challenges: load.read_table(DUNGEON_CHALLENGE_EXCEL),
            challenge_counts,
            dailies: load.read_table(DAILY_DUNGEON_EXCEL),
            dungeons,
            entries: load.read_table(DUNGEON_ENTRY_EXCEL),
            level_entities: MultiTable::from_rows(
                DUNGEON_LEVEL_ENTITY_EXCEL,
                load.optional_rows(DUNGEON_LEVEL_ENTITY_EXCEL),
            ),
            passes: load.read_table(DUNGEON_PASS_EXCEL),
            serials: load.read_table(DUNGEON_SERIAL_EXCEL),
            rosters: load.read_table(DUNGEON_ROSTER_EXCEL),
            element_trials: load.optional_table(DUNGEON_ELEMENT_CHALLENGE_EXCEL),
            matches: load.read_table(MATCH_EXCEL),
            mp_play_matches: load.read_table(MP_PLAY_MATCH_EXCEL),
            mp_play_groups: load.optional_table(MP_PLAY_GROUP_EXCEL),
            mp_play_scores: load.table(MP_PLAY_SCORE_EXCEL, scores),
            mp_play_ability_groups: load.optional_table(MP_PLAY_ABILITY_GROUP_EXCEL),
            mp_play_watchers: load.optional_table(MP_PLAY_WATCHER_EXCEL),
            match_punishes: load.read_table(MATCH_PUNISH_EXCEL),
            match_new_rules: load.rows(MATCH_NEW_RULE_EXCEL),
            drafts: load.read_table(DRAFT_EXCEL),
            galleries: load.read_table(GALLERY_EXCEL),
            multistages: load.optional_rows(MULTISTAGE_EXCEL),
            pinball_levels: load.optional_table(PINBALL_LEVEL_EXCEL),
            strengthen_bases: load.optional_table(STRENGTHEN_BASE_POINT_OVERLAY),
            strengthen_points: load.optional_table(STRENGTHEN_POINT_OVERLAY),
        };

        load.finish(tables)
    }

    /// 0 for a type, rank or level without a row.
    pub fn strengthen_point(&self, point_type: StrengthenPointType, rank: u32, level: u32) -> u32 {
        let row = self.strengthen_points.get((point_type, rank, level));
        row.map_or(0, |row| row.point)
    }

    /// The play entry whose activate or open groups hold `group`.
    pub fn mp_play_entry_of_group(&self, group: GroupId) -> Option<&MpPlayGroupRow> {
        self.mp_play_groups
            .iter()
            .find(|row| row.holds_group(group))
    }

    /// Always the play's first entry.
    ///
    /// No play in the 7.2 data has a second to pick from.
    pub fn mp_play_entry(&self, play_id: u32) -> Option<&MpPlayGroupRow> {
        self.mp_play_groups
            .iter()
            .find(|row| row.play_id == play_id)
    }

    /// Every entry of the play lists its own indices.
    pub fn mp_play_ability_groups_of(&self, play_id: u32) -> Vec<&MpPlayAbilityGroupRow> {
        let entries = self
            .mp_play_groups
            .iter()
            .filter(|row| row.play_id == play_id);
        let indices = entries.flat_map(|row| &row.ability_group_list);

        indices
            .filter_map(|&index| self.mp_play_ability_groups.get(index))
            .collect()
    }

    /// The play's watchers that are not disused, by priority.
    pub fn mp_play_watchers_of(&self, play_id: u32) -> Vec<&MpPlayWatcherRow> {
        let mut rows: Vec<&MpPlayWatcherRow> = self
            .mp_play_watchers
            .iter()
            .filter(|row| row.mp_play_id == play_id && !row.is_disuse)
            .collect();
        rows.sort_by_key(|row| (Reverse(row.priority), row.id));

        rows
    }

    /// The bird pinball level a dungeon plays by itself.
    ///
    /// None for the activity's dungeon, where the player picks one of many.
    pub fn only_pinball_level(&self, dungeon_id: DungeonId) -> Option<u32> {
        let mut levels = self
            .pinball_levels
            .iter()
            .filter(|row| row.dungeon_id == dungeon_id);
        let only = levels.next()?;

        levels.next().is_none().then_some(only.level_id)
    }

    /// The entry row standing on the scene's point.
    pub fn entry_at(&self, scene_id: SceneId, point_id: PointId) -> Option<&DungeonEntryRow> {
        self.entries
            .iter()
            .find(|row| row.scene_id == scene_id && row.dungeon_entry_id == point_id)
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.challenges.len(),
            self.dailies.len(),
            self.dungeons.len(),
            self.entries.len(),
            self.passes.len(),
            self.serials.len(),
            self.rosters.len(),
            self.element_trials.len(),
            self.matches.len(),
            self.mp_play_matches.len(),
            self.mp_play_groups.len(),
            self.mp_play_scores.len(),
            self.mp_play_ability_groups.len(),
            self.mp_play_watchers.len(),
            self.match_punishes.len(),
            self.match_new_rules.len(),
            self.drafts.len(),
            self.galleries.len(),
            self.multistages.len(),
            self.pinball_levels.len(),
            self.strengthen_bases.len(),
            self.strengthen_points.len(),
            self.challenge_counts.len(),
        ]
    }
}

impl SceneTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = AreaLoad::new(pack);
        let scene_rows: Vec<SceneRow> = load.rows(SCENE_EXCEL);
        warn_unknown(SCENE_EXCEL, &scene_rows, SCENE_UNKNOWN);

        let scenes = load.table(SCENE_EXCEL, scene_rows);
        let world_area_rows: Vec<WorldAreaRow> = load.rows(WORLD_AREA_EXCEL);
        warn_unknown(WORLD_AREA_EXCEL, &world_area_rows, WORLD_AREA_UNKNOWN);

        let world_areas = load.table(WORLD_AREA_EXCEL, world_area_rows);
        let worlds = load.optional_table(WORLD_EXCEL);
        let trans_point_rewards = load.optional_table(TRANS_POINT_REWARD_EXCEL);
        let scene_tags = load.read_table(SCENE_TAG_EXCEL);
        let level_tags = load.read_table(LEVEL_TAG_EXCEL);
        let level_tag_groups = load.read_table(LEVEL_TAG_GROUPS_EXCEL);
        let map_areas = load.read_table(MAP_AREA_EXCEL);
        let map_layers = load.optional_table(MAP_LAYER_EXCEL);
        let map_layer_floors = load.optional_table(MAP_LAYER_FLOOR_EXCEL);
        let map_layer_groups = load.optional_table(MAP_LAYER_GROUP_EXCEL);
        let map_tags = load.optional_table(MAP_TAG_EXCEL);
        let cities = load.read_table(CITY_EXCEL);
        let triggers = load.read_table(TRIGGER_EXCEL);
        let weathers = load.read_table(WEATHER_EXCEL);
        let weather_templates = load.rows(WEATHER_TEMPLATE_EXCEL);
        let world_levels = load.read_table(WORLD_LEVEL_EXCEL);
        let team_resonances = load.read_table(TEAM_RESONANCE_EXCEL);
        let hexenzirkel_topics = load.read_table(HEXENZIRKEL_TOPIC_EXCEL);
        let refresh_policies = load.read_table(REFRESH_POLICY_EXCEL);
        let refresh_cycles = load.optional_table(REFRESH_CYCLE_EXCEL);
        let vision_rows = read_rows(pack, VISION_OVERLAY, Presence::Optional)
            .and_then(|rows| VisionRows::from_rows(VISION_OVERLAY, rows))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                VisionRows::default()
            });

        let viewpoint_oneoffs = read_rows(pack, VIEWPOINT_ONEOFF_OVERLAY, Presence::Optional)
            .and_then(|rows| ViewpointOneoffs::from_rows(VIEWPOINT_ONEOFF_OVERLAY, rows))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                ViewpointOneoffs::default()
            });

        let scene_ability_groups = read_rows(pack, SCENE_ABILITY_GROUP_OVERLAY, Presence::Optional)
            .and_then(|rows| SceneAbilityGroups::from_rows(SCENE_ABILITY_GROUP_OVERLAY, rows))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                SceneAbilityGroups::default()
            });

        let team_ability_zones = read_rows(pack, TEAM_ABILITY_ZONE_OVERLAY, Presence::Optional)
            .and_then(|rows| TeamAbilityZones::from_rows(TEAM_ABILITY_ZONE_OVERLAY, rows))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                TeamAbilityZones::default()
            });
        let maglev_lines = read_rows(pack, MAGLEV_LINE_OVERLAY, Presence::Optional)
            .and_then(|rows| Table::from_rows(MAGLEV_LINE_OVERLAY, rows))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                Table::default()
            });
        let arc_lights = read_rows(pack, ARC_LIGHT_OVERLAY, Presence::Optional)
            .and_then(|rows| Table::from_rows(ARC_LIGHT_OVERLAY, rows))
            .unwrap_or_else(|error| {
                load.errors.push(error);
                Table::default()
            });

        let (points, fishpond_points) = scene_points(&mut load);

        let world_area_shapes = world_area_shapes(&mut load);
        let level_layouts = level_layouts(&mut load);
        let point_arrays = point_arrays(&mut load);
        let npc_born = npc_born(&mut load);
        let routes = routes(&mut load);
        let weather_areas = scene_files(&mut load, WEATHER_AREA_SUFFIX);
        let mut environment_zones: HashMap<SceneId, EnvironmentZones> =
            scene_files(&mut load, ENVIRONMENT_SUFFIX);
        for (scene, zones) in &mut environment_zones {
            if let Some(shapes) = world_area_shapes.get(scene) {
                zones.retag_animal_areas(shapes);
            }
        }

        let climate_areas = scene_files(&mut load, CLIMATE_AREA_SUFFIX);
        let common_polygons = scene_files(&mut load, COMMON_POLYGON_SUFFIX);
        let open_areas = scene_files(&mut load, OPEN_AREA_SUFFIX);
        let climate = read_climate(pack).unwrap_or_else(|error| {
            load.errors.push(error);
            ClimateConfig::default()
        });

        let server_message_rows: Vec<ServerMessageRow> = load.optional_rows(SERVER_MESSAGE_EXCEL);
        let server_messages = ServerMessages::from_rows(SERVER_MESSAGE_EXCEL, &server_message_rows)
            .unwrap_or_else(|error| {
                load.errors.push(error);
                ServerMessages::default()
            });

        load.finish(Self {
            scenes,
            dungeon_entrances: dungeon_entrances(&points),
            points,
            fishpond_points,
            world_areas,
            worlds,
            trans_point_rewards,
            scene_tags,
            level_tags,
            level_tag_groups,
            map_areas,
            map_layers,
            map_layer_floors,
            map_layer_groups,
            map_tags,
            cities,
            triggers,
            weathers,
            weather_templates,
            vision: vision_rows,
            world_levels,
            world_area_shapes,
            level_layouts,
            point_arrays,
            npc_born,
            routes,
            weather_areas,
            environment_zones,
            climate_areas,
            climate,
            common_polygons,
            open_areas,
            team_resonances,
            hexenzirkel_topics,
            refresh_policies,
            refresh_cycles,
            viewpoint_oneoffs,
            scene_ability_groups,
            team_ability_zones,
            maglev_lines,
            arc_lights,
            server_messages,
        })
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        let points = self.points.values().map(|file| file.points.len()).sum();
        let shapes = self
            .world_area_shapes
            .values()
            .map(|file| file.level1.len())
            .sum();
        let weather_areas = self
            .weather_areas
            .values()
            .map(|file| file.areas.len())
            .sum();
        let zones = self
            .environment_zones
            .values()
            .map(|file| file.zones.len())
            .sum();
        let climate_areas = self
            .climate_areas
            .values()
            .map(|file| file.areas.len())
            .sum();
        let common_polygons = self
            .common_polygons
            .values()
            .map(|file| file.polygons.len())
            .sum();

        vec![
            self.scenes.len(),
            points,
            self.world_areas.len(),
            self.worlds.len(),
            self.trans_point_rewards.len(),
            self.scene_tags.len(),
            self.level_tags.len(),
            self.level_tag_groups.len(),
            self.map_areas.len(),
            self.cities.len(),
            self.triggers.len(),
            self.weathers.len(),
            self.weather_templates.len(),
            self.vision.len(),
            self.world_levels.len(),
            shapes,
            self.level_layouts.len(),
            self.point_arrays.len(),
            self.routes.len(),
            weather_areas,
            zones,
            climate_areas,
            common_polygons,
            self.open_areas.len(),
            self.team_resonances.len(),
            self.hexenzirkel_topics.len(),
            self.refresh_policies.len(),
            self.refresh_cycles.len(),
            self.viewpoint_oneoffs.len(),
            self.scene_ability_groups.len(),
            self.team_ability_zones.len(),
            self.maglev_lines.len(),
            self.arc_lights.len(),
            self.server_messages.len(),
        ]
    }
}

impl SceneTables {
    /// The weather template and its climate probability entry for `weather_type`.
    pub fn weather_template(&self, name: &str, weather_type: &str) -> Option<&WeatherTemplateRow> {
        self.weather_templates
            .iter()
            .find(|row| row.template_name == name && row.weather_type == weather_type)
    }

    /// The series whose subgroups list `tag`.
    pub fn level_tag_series(&self, tag: u32) -> Option<&LevelTagGroupsRow> {
        self.level_tag_groups.iter().find(|row| {
            row.level_tag_group_list
                .iter()
                .any(|group| group.level_tag_id_list.contains(&tag))
        })
    }

    /// The series id and the index of `tag`'s subgroup.
    pub fn level_tag_subgroup(&self, tag: u32) -> Option<(u32, usize)> {
        let row = self.level_tag_series(tag)?;
        let index = row
            .level_tag_group_list
            .iter()
            .position(|group| group.level_tag_id_list.contains(&tag))?;

        Some((row.id, index))
    }

    /// The 7.2 client's map layer manager: the layer's floor, then its group's scene.
    pub fn map_layer_scene(&self, layer: u32) -> Option<SceneId> {
        self.map_layer_group_scene(self.map_layer_group(layer)?)
    }

    pub fn map_layer_group(&self, layer: u32) -> Option<u32> {
        let floor = self.map_layers.get(layer)?.floor_id;
        Some(self.map_layer_floors.get(floor)?.group_id)
    }

    /// The scene of the group's first area, read by the 7.2 client as a level 1 `areaID1`.
    pub fn map_layer_group_scene(&self, group: u32) -> Option<SceneId> {
        let area = *self.map_layer_groups.get(group)?.area_id_list.first()?;
        let row = self
            .world_areas
            .iter()
            .find(|row| row.area_type == WorldAreaType::Level1 && row.area_id1 == area)?;

        Some(row.scene_id)
    }

    /// Keyed by `areaID1` alone.
    pub fn first_level_area(&self, area_id: u32) -> Option<&WorldAreaRow> {
        self.world_areas
            .iter()
            .find(|row| row.area_type == WorldAreaType::Level1 && row.area_id1 == area_id)
    }

    /// The terrain type of a level 2 area.
    ///
    /// `None` without its row.
    pub fn terrain_type(&self, level2_area_id: u32) -> AreaTerrainType {
        self.world_areas
            .iter()
            .find(|row| row.area_type == WorldAreaType::Level2 && row.area_id2 == level2_area_id)
            .map_or(AreaTerrainType::None, |row| row.terrain_type)
    }

    /// The `main_scene_id` of the world's row.
    pub fn main_scene_of(&self, world_id: u32) -> Option<SceneId> {
        self.worlds.get(world_id).map(|row| row.main_scene_id)
    }

    /// A scan: the table is small.
    pub fn trigger_id(&self, scene_id: SceneId, group_id: GroupId, name: &str) -> Option<u32> {
        self.triggers
            .iter()
            .find(|row| {
                row.scene_id == scene_id && row.group_id == group_id && row.trigger_name == name
            })
            .map(|row| row.id)
    }
}

fn world_area_shapes(load: &mut AreaLoad) -> HashMap<SceneId, WorldAreaShapes> {
    if !load.pack.exists(WORLD_AREA_DIR) {
        debug!("{WORLD_AREA_DIR}: not in the pack, no area polygons");
        return HashMap::new();
    }

    let files = read_dir::<WorldAreaShapes>(load.pack, WORLD_AREA_DIR).unwrap_or_else(|errors| {
        load.errors.extend(errors);
        Vec::new()
    });

    let mut shapes = HashMap::with_capacity(files.len());
    for (name, file) in files {
        match scene_of_file(&name, WORLD_AREA_SUFFIX) {
            Some(scene) => {
                shapes.insert(scene, file);
            }
            None => warn!("{WORLD_AREA_DIR}/{name}: not scene<N>_worldArea.json, skipped"),
        }
    }

    shapes
}

fn level_layouts(load: &mut AreaLoad) -> HashMap<SceneId, LevelLayout> {
    if !load.pack.exists(LEVEL_LAYOUT_DIR) {
        debug!("{LEVEL_LAYOUT_DIR}: not in the pack, no area levels");
        return HashMap::new();
    }

    let files = read_dir::<LevelLayout>(load.pack, LEVEL_LAYOUT_DIR).unwrap_or_else(|errors| {
        load.errors.extend(errors);
        Vec::new()
    });

    let mut layouts = HashMap::with_capacity(files.len());
    for (name, file) in files {
        match scene_of_file(&name, LEVEL_LAYOUT_SUFFIX) {
            Some(scene) => {
                layouts.insert(scene, file);
            }
            None => warn!("{LEVEL_LAYOUT_DIR}/{name}: not scene<N>_levelLayout.json, skipped"),
        }
    }

    layouts
}

/// Scene points by scene, and the fishpond points split off them.
type ScenePointFiles = (
    HashMap<SceneId, ScenePoints>,
    HashMap<(SceneId, u32), FishpondPoint>,
);

/// Every scene point file by scene, and the fishpond local entities split off them.
fn scene_points(load: &mut AreaLoad) -> ScenePointFiles {
    let files = read_dir::<ScenePointFile>(load.pack, SCENE_POINT_DIR).unwrap_or_else(|errors| {
        load.errors.extend(errors);
        Vec::new()
    });

    let mut points = HashMap::with_capacity(files.len());
    let mut fishpond_points = HashMap::new();
    let mut other = 0;
    let mut skipped = 0;
    for (name, file) in files {
        let Some(scene) = scene_of_file(&name, SCENE_POINT_SUFFIX) else {
            debug!("{SCENE_POINT_DIR}/{name}: not scene<N>_point.json, skipped");
            skipped += 1;
            continue;
        };

        let (file, ponds) = file.split();
        for (local_id, pond) in ponds {
            fishpond_points.insert((scene, local_id), pond);
        }

        other += file
            .points
            .values()
            .filter(|point| point.kind == ScenePointKind::Other)
            .count();
        points.insert(scene, file);
    }

    if skipped > 0 {
        warn!("{SCENE_POINT_DIR}: {skipped} files not named scene<N>_point.json, skipped");
    }

    debug!("{SCENE_POINT_DIR}: {other} points of a type the server does not implement");

    (points, fishpond_points)
}

/// Every `Scripts/Scene/**/scene<N><suffix>` file by scene. None without `Scripts/Scene`.
fn scene_files<T: DeserializeOwned + Send>(
    load: &mut AreaLoad,
    suffix: &str,
) -> HashMap<SceneId, T> {
    let mut files = HashMap::new();
    if !load.pack.exists(SCENE_SCRIPTS_DIR) {
        debug!("{SCENE_SCRIPTS_DIR}: not in the pack, no scene<N>{suffix} files");
        return files;
    }

    let names = load
        .pack
        .list(SCENE_SCRIPTS_DIR, suffix, Depth::All)
        .unwrap_or_else(|error| {
            load.errors.push(error);
            Vec::new()
        });

    let (scenes, paths): (Vec<SceneId>, Vec<String>) = names
        .iter()
        .filter_map(|name| {
            let file = name.rsplit('/').next().unwrap_or(name);
            let scene = scene_of_file(file, suffix);
            if scene.is_none() {
                warn!("{SCENE_SCRIPTS_DIR}/{name}: not scene<N>{suffix}, skipped");
            }

            Some((scene?, format!("{SCENE_SCRIPTS_DIR}/{name}")))
        })
        .unzip();
    for (scene, read) in scenes.into_iter().zip(read_each(load.pack, &paths)) {
        match read {
            Ok(parsed) => {
                files.insert(scene, parsed);
            }
            Err(error) => load.errors.push(error),
        }
    }

    files
}

fn npc_born(load: &mut AreaLoad) -> HashMap<SceneId, NpcBornGroups> {
    if !load.pack.exists(NPC_BORN_DIR) {
        debug!("{NPC_BORN_DIR}: not in the pack, no NPCs of script-less groups");
        return HashMap::new();
    }

    let files = read_dir::<NpcBornGroups>(load.pack, NPC_BORN_DIR).unwrap_or_else(|errors| {
        load.errors.extend(errors);
        Vec::new()
    });

    let mut born = HashMap::with_capacity(files.len());
    for (name, file) in files {
        match scene_of_file(&name, NPC_BORN_SUFFIX) {
            Some(scene) => {
                born.insert(scene, file);
            }
            None => warn!("{NPC_BORN_DIR}/{name}: not scene<N>_npcborn.json, skipped"),
        }
    }

    born
}

fn point_arrays(load: &mut AreaLoad) -> ScenePointArrays {
    let mut arrays = ScenePointArrays::default();
    if !load.pack.exists(POINT_ARRAY_DIR) {
        debug!("{POINT_ARRAY_DIR}: not in the pack, no point array routes");
        return arrays;
    }

    let files = read_dir::<Vec<PointArray>>(load.pack, POINT_ARRAY_DIR).unwrap_or_else(|errors| {
        load.errors.extend(errors);
        Vec::new()
    });

    for (name, file) in files {
        let Some(scene) = scene_of_file(&name, POINT_ARRAY_SUFFIX) else {
            warn!("{POINT_ARRAY_DIR}/{name}: not scene<N>_point_array.json, skipped");
            continue;
        };

        let path = format!("{POINT_ARRAY_DIR}/{name}");
        if let Err(error) = arrays.insert(&path, scene, file) {
            load.errors.push(error);
        }
    }

    arrays
}

fn routes(load: &mut AreaLoad) -> SceneRoutes {
    if !load.pack.exists(ROUTE_DIR) {
        warn!("{ROUTE_DIR}: not in the pack (format 2.1 adds it), platforms on routes won't move");
        return SceneRoutes::default();
    }

    let files = read_dir::<RouteFile>(load.pack, ROUTE_DIR).unwrap_or_else(|errors| {
        load.errors.extend(errors);
        Vec::new()
    });

    SceneRoutes::from_files(ROUTE_DIR, files).unwrap_or_else(|error| {
        load.errors.push(error);
        SceneRoutes::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse<R: DeserializeOwned>(json: &str) -> Vec<R> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn an_mp_play_takes_the_ability_groups_every_entry_of_it_lists() {
        let tables = DungeonTables {
            mp_play_groups: Table::from_rows(
                "groups",
                parse(
                    r#"[{"abilityGroupList": [1, 2], "entryId": 4, "playId": 4},
                        {"abilityGroupList": [3, 9], "entryId": 6, "playId": 4},
                        {"abilityGroupList": [2], "entryId": 5, "playId": 5}]"#,
                ),
            )
            .unwrap(),
            mp_play_ability_groups: Table::from_rows(
                "abilities",
                parse(r#"[{"index": 1}, {"index": 2}, {"index": 3}]"#),
            )
            .unwrap(),
            ..DungeonTables::default()
        };

        let indices = |play_id| {
            let rows = tables.mp_play_ability_groups_of(play_id);
            rows.iter().map(|row| row.index).collect::<Vec<_>>()
        };

        assert_eq!(indices(4), [1, 2, 3]);
        assert_eq!(indices(5), [2]);
        assert!(indices(7).is_empty());
    }

    #[test]
    fn an_mp_play_s_watchers_skip_disused_rows_and_run_highest_priority_first() {
        let tables = DungeonTables {
            mp_play_watchers: Table::from_rows(
                "watchers",
                parse(
                    r#"[{"id": 2010101, "isDisuse": true, "mpPlayId": 1, "priority": 99},
                        {"id": 2010102, "mpPlayId": 1, "priority": 9},
                        {"id": 2010103, "mpPlayId": 1, "priority": 99},
                        {"id": 2010104, "mpPlayId": 1, "priority": 9},
                        {"id": 3010101, "mpPlayId": 3, "priority": 80}]"#,
                ),
            )
            .unwrap(),
            ..DungeonTables::default()
        };

        let ids = |play_id| {
            let rows = tables.mp_play_watchers_of(play_id);
            rows.iter().map(|row| row.id).collect::<Vec<_>>()
        };

        assert_eq!(ids(1), [2_010_103, 2_010_102, 2_010_104]);
        assert_eq!(ids(3), [3_010_101]);
        assert!(ids(2).is_empty());
    }

    #[test]
    fn a_monster_category_is_the_first_handbook_row_listing_the_monster() {
        let tables = ExplorationTables {
            investigation_monsters: Table::from_rows(
                "monsters",
                parse(
                    r#"[{"id": 1, "monsterCategory": "Elite", "monsterIdList": [23030101, 23040101]},
                        {"id": 6, "monsterCategory": "Boss", "monsterIdList": [23040101]},
                        {"id": 9, "monsterCategory": "Common", "monsterIdList": [21010101]}]"#,
                ),
            )
            .unwrap(),
            ..ExplorationTables::default()
        };

        let category = |id| tables.monster_category(MonsterId(id));

        assert_eq!(category(23040101), Some(MonsterCategory::Elite));
        assert_eq!(category(21010101), Some(MonsterCategory::Common));
        assert_eq!(category(20010101), None);

        let codes = [
            MonsterCategory::Common,
            MonsterCategory::Elite,
            MonsterCategory::Boss,
        ];
        assert_eq!(codes.map(MonsterCategory::code), [1, 2, 3]);
        assert_eq!(MonsterCategory::Unknown.code(), 0);
    }

    #[test]
    fn area_rows_are_found_by_level_and_worlds_by_id() {
        let tables = SceneTables {
            world_areas: Table::from_rows(
                "areas",
                parse(
                    r#"[{"id": 1100, "sceneID": 3, "areaType": "LEVEL_1", "areaID1": 1,
                         "towerPointId": 7},
                        {"id": 1101, "sceneID": 3, "areaType": "LEVEL_2", "areaID1": 1,
                         "areaID2": 1, "terrainType": "AREA_TERRAIN_CITY"},
                        {"id": 1102, "sceneID": 3, "areaType": "LEVEL_2", "areaID1": 1,
                         "areaID2": 2, "terrainType": "AREA_TERRAIN_OUTDOOR"}]"#,
                ),
            )
            .unwrap(),
            worlds: Table::from_rows(
                "worlds",
                parse(r#"[{"id": 1, "mainSceneId": 3}, {"id": 2, "mainSceneId": 2001}]"#),
            )
            .unwrap(),
            ..SceneTables::default()
        };

        assert_eq!(tables.first_level_area(1).map(|row| row.id), Some(1100));
        assert!(tables.first_level_area(2).is_none());
        assert_eq!(tables.terrain_type(1), AreaTerrainType::City);
        assert_eq!(tables.terrain_type(2), AreaTerrainType::Outdoor);
        assert_eq!(tables.terrain_type(3), AreaTerrainType::None);
        assert_eq!(tables.main_scene_of(2), Some(SceneId(2001)));
        assert_eq!(tables.main_scene_of(9), None);
    }

    #[test]
    fn a_map_layer_lies_in_the_scene_of_its_group_s_first_level_one_area() {
        let tables = SceneTables {
            world_areas: Table::from_rows(
                "areas",
                parse(
                    r#"[{"id": 1100, "sceneID": 3, "areaType": "LEVEL_1", "areaID1": 60},
                        {"id": 1101, "sceneID": 3, "areaType": "LEVEL_2", "areaID1": 600},
                        {"id": 2000, "sceneID": 11, "areaType": "LEVEL_1", "areaID1": 600}]"#,
                ),
            )
            .unwrap(),
            map_layers: Table::from_rows(
                "layers",
                parse(
                    r#"[{"id": 3701, "FIKANFFDGGJ": 3701}, {"id": 3702, "FIKANFFDGGJ": 3701},
                        {"id": 606, "FIKANFFDGGJ": 602}, {"id": 900, "FIKANFFDGGJ": 999}]"#,
                ),
            )
            .unwrap(),
            map_layer_floors: Table::from_rows(
                "floors",
                parse(r#"[{"id": 3701, "KDDJALFKDCH": 37}, {"id": 602, "KDDJALFKDCH": 6}]"#),
            )
            .unwrap(),
            map_layer_groups: Table::from_rows(
                "groups",
                parse(r#"[{"id": 37, "FGPPGFADOCH": [60, 600]}, {"id": 6, "FGPPGFADOCH": [600]}]"#),
            )
            .unwrap(),
            ..SceneTables::default()
        };

        let scene = |layer| tables.map_layer_scene(layer);

        assert_eq!(scene(3701), Some(SceneId(3)));
        assert_eq!(scene(3702), Some(SceneId(3)));
        assert_eq!(scene(606), Some(SceneId(11)));
        assert_eq!(scene(900), None);
        assert_eq!(scene(1), None);
        assert_eq!(tables.map_layer_group(606), Some(6));
        assert_eq!(tables.map_layer_group_scene(37), Some(SceneId(3)));
        assert_eq!(tables.map_layer_group_scene(999), None);
    }

    #[test]
    fn a_trial_template_is_the_highest_level_at_or_below_the_trial_level() {
        let tables = AvatarTables {
            trial_templates: Table::from_rows(
                "templates",
                parse(
                    r#"[{"TrialAvatarLevel": 10}, {"TrialAvatarLevel": 1},
                          {"TrialAvatarLevel": 20}]"#,
                ),
            )
            .unwrap(),
            ..AvatarTables::default()
        };

        let level = |trial| {
            tables
                .trial_template(trial)
                .map(|row| row.trial_avatar_level)
        };

        assert_eq!(level(0), None);
        assert_eq!(level(1), Some(1));
        assert_eq!(level(5), Some(1));
        assert_eq!(level(10), Some(10));
        assert_eq!(level(26), Some(20));
    }

    #[test]
    fn a_ps_exclusive_glider_is_usable_only_on_a_ps_login_and_an_unruled_one_everywhere() {
        let tables = AvatarTables {
            exclusive_rules: Table::from_rows(
                "rules",
                parse(
                    r#"[{"id": 2001, "exclusivePlatform": "EXCLUSIVE_PSN",
                         "ruleType": "EXCLUSIVE_RULE_FLYCLOAK", "objectId": 140003},
                        {"id": 1001, "exclusivePlatform": "EXCLUSIVE_PSN",
                         "ruleType": "EXCLUSIVE_RULE_WEAPON_AFFIX", "objectId": 140002}]"#,
                ),
            )
            .unwrap(),
            ..AvatarTables::default()
        };

        let glider = |id, platform| {
            tables.exclusive_object_can_use(ExclusiveRuleType::Flycloak, id, platform)
        };

        assert!(glider(140003, 4));
        assert!(glider(140003, 8));
        assert!(!glider(140003, 3));
        assert!(!glider(140003, 1));
        assert!(glider(140002, 3));
        assert!(glider(140001, 3));
    }

    #[test]
    fn an_inappropriate_name_is_refused_only_for_the_renames_it_lists() {
        let tables = AvatarTables {
            inappropriate_names: Table::from_rows(
                "names",
                parse(
                    r#"[{"id": 1, "KELOEBMDMIL": [1, 3], "JLDGDNFODEF": ["Jester", "丑角"]},
                        {"id": 2, "KELOEBMDMIL": [4], "JLDGDNFODEF": ["Doctor"]}]"#,
                ),
            )
            .unwrap(),
            ..AvatarTables::default()
        };

        assert!(tables.is_inappropriate_name(1, "Jester"));
        assert!(tables.is_inappropriate_name(3, "丑角"));
        assert!(tables.is_inappropriate_name(4, "Doctor"));
        assert!(!tables.is_inappropriate_name(4, "Jester"));
        assert!(!tables.is_inappropriate_name(1, "jester"));
        assert!(!tables.is_inappropriate_name(2, "Jester"));
        assert!(!tables.is_inappropriate_name(1, "Scaramouche"));
    }

    #[test]
    fn a_creature_describe_id_is_the_animal_id_or_the_monster_type_id() {
        let tables = MonsterTables {
            describes: Table::from_rows("describes", parse(r#"[{"id": 10101}]"#)).unwrap(),
            animal_describes: Table::from_rows("animals", parse(r#"[{"id": 28020307}]"#)).unwrap(),
            ..MonsterTables::default()
        };

        let describe = |id| tables.creature_describe_id(MonsterId(id));

        assert_eq!(describe(28020307), Some(28020307));
        assert_eq!(describe(21010101), Some(10101));
        assert_eq!(describe(21010201), None);
        assert_eq!(describe(10101), None);
    }

    #[test]
    fn a_type_describe_is_the_row_of_digits_two_to_six_of_the_monster_id() {
        let tables = MonsterTables {
            describes: Table::from_rows("describes", parse(r#"[{"id": 201, "titleID": 1201}]"#))
                .unwrap(),
            animal_describes: Table::from_rows("animals", parse(r#"[{"id": 28020307}]"#)).unwrap(),
            ..MonsterTables::default()
        };

        let title = |id| tables.type_describe(MonsterId(id)).map(|row| row.title_id);

        assert_eq!(title(20020101), Some(1201));
        assert_eq!(title(20020102), Some(1201));
        assert_eq!(title(21010101), None);
        assert_eq!(title(28020307), None);
        assert_eq!(title(201), None);
    }

    #[test]
    fn a_poly_drop_tag_is_read_by_digits_two_to_six_of_the_monster_id() {
        let relationships = parse(
            r#"[{"LOLEANKNHEC": true, "id": 60901, "monsterRarity": "MONSTER_RARITY_SMALL_MONSTER",
                 "tagStr": "蕈兽"}]"#,
        );
        let overloads = parse(
            r#"[{"FMFBICLMFGM": "MONSTER_POLY_DROP_GV", "PMBGKPBBFKO": "_MONSTER_FUNGUSSTATE_",
                 "id": 60901, "LHLKAEFEFNK": [{"OIMJONFKJDG": "异化蕈兽", "paramList": [1]}]}]"#,
        );
        let tables = MonsterTables {
            poly_drops: MonsterPolyDrops::from_rows("rel", &relationships, &overloads).unwrap(),
            ..MonsterTables::default()
        };

        let tag = |id| tables.poly_drop_tag(MonsterId(id), |_| Some(1.0));

        assert_eq!(tag(26090101), Some("异化蕈兽"));
        assert_eq!(tag(26090102), Some("异化蕈兽"));
        assert_eq!(tag(21010101), None);
        assert_eq!(tag(60901), None);
    }

    #[test]
    fn special_names_group_by_their_lab() {
        let rows = parse(
            r#"[{"specialNameID": 2120101, "specialNameLabID": 1201},
                {"specialNameID": 10002, "specialNameLabID": 10001},
                {"specialNameID": 10001, "specialNameLabID": 10001}]"#,
        );
        let names: MultiTable<MonsterSpecialNameRow> = MultiTable::from_rows("names", rows);
        let lab = |id| -> Vec<u32> {
            names
                .get(id)
                .iter()
                .map(|row| row.special_name_id)
                .collect()
        };

        assert_eq!(lab(1201), [2120101]);
        assert_eq!(lab(10001), [10002, 10001]);
        assert!(lab(3001).is_empty());
    }

    #[test]
    fn an_unknown_enum_string_is_counted_and_warned_once_per_field() {
        let avatars: Vec<AvatarRow> = parse(
            r#"[
                {"id": 1, "weaponType": "WEAPON_FROM_A_LATER_CLIENT",
                 "propGrowCurves": [{"type": "FIGHT_PROP_NEW", "growCurve": "GROW_CURVE_HP_S5"}]},
                {"id": 2, "weaponType": "WEAPON_BOW", "qualityType": "QUALITY_PURPLE"},
                {"id": 4, "qualityType": "QUALITY_RAINBOW", "weaponType": "WEAPON_BOW"},
                {"id": 3, "weaponType": "WEAPON_ALSO_NEW"}
            ]"#,
        );
        let promote = r#"[{"addProps": [{"propType": "FIGHT_PROP_NEW"}, {"propType": "X"}]},
                          {"addProps": [{"propType": "FIGHT_PROP_BASE_HP"}]}]"#;
        let weapons: Vec<WeaponRow> = parse(
            r#"[{"id": 11101, "weaponProp": [{"propType": "FIGHT_PROP_NEW"},
                                             {"propType": "FIGHT_PROP_BASE_ATTACK"}]}]"#,
        );

        assert_eq!(
            warn_unknown(AVATAR_EXCEL, &avatars, AVATAR_UNKNOWN),
            [
                ("qualityType", 1),
                ("weaponType", 2),
                ("propGrowCurves.type", 1)
            ]
        );

        let skills: Vec<AvatarSkillRow> = parse(
            r#"[{"id": 1, "costElemType": "Ice"}, {"id": 2}, {"id": 3, "costElemType": "Plasma"}]"#,
        );
        assert_eq!(
            warn_unknown(AVATAR_SKILL_EXCEL, &skills, AVATAR_SKILL_UNKNOWN),
            [("costElemType", 1)]
        );

        let proud_skills: Vec<ProudSkillRow> = parse(
            r#"[{"proudSkillId": 1, "addProps": [{"propType": "FIGHT_PROP_NEW"}, {}]},
                {"proudSkillId": 2, "addProps": [{"propType": "FIGHT_PROP_HP"}, {}]}]"#,
        );
        assert_eq!(
            warn_unknown(PROUD_SKILL_EXCEL, &proud_skills, PROUD_SKILL_UNKNOWN),
            [("addProps.propType", 1)]
        );
        assert!(warn_unknown(AVATAR_EXCEL, &avatars[1..2], AVATAR_UNKNOWN).is_empty());
        assert_eq!(
            warn_unknown(
                AVATAR_PROMOTE_EXCEL,
                &parse(promote),
                AVATAR_PROMOTE_UNKNOWN
            ),
            [("addProps.propType", 2)]
        );

        let open_states: Vec<OpenStateRow> = parse(
            r#"[{"id": 1, "cond": [{"condType": "OPEN_STATE_COND_NEW"}, {},
                                   {"condType": "OPEN_STATE_COND_QUEST"}]},
                {"id": 2, "cond": [{"condType": "OPEN_STATE_COND_ALSO_NEW"}]}]"#,
        );
        assert_eq!(
            warn_unknown(OPEN_STATE_EXCEL, &open_states, OPEN_STATE_UNKNOWN),
            [("cond.condType", 2)]
        );

        let scenes: Vec<SceneRow> =
            parse(r#"[{"id": 3, "type": "SCENE_WORLD"}, {"id": 7, "type": "SCENE_HALL_WORLD"}]"#);
        assert_eq!(
            warn_unknown(SCENE_EXCEL, &scenes, SCENE_UNKNOWN),
            [("type", 1)]
        );

        let world_areas: Vec<WorldAreaRow> = parse(
            r#"[{"id": 1, "areaType": "LEVEL_3"}, {"id": 2, "areaType": "LEVEL_1"}, {"id": 3}]"#,
        );
        assert_eq!(
            warn_unknown(WORLD_AREA_EXCEL, &world_areas, WORLD_AREA_UNKNOWN),
            [("areaType", 1)]
        );
        assert_eq!(
            warn_unknown(WEAPON_EXCEL, &weapons, WEAPON_UNKNOWN),
            [("weaponProp.propType", 1)]
        );
        assert_eq!(
            warn_unknown(
                WEAPON_PROMOTE_EXCEL,
                &parse(promote),
                WEAPON_PROMOTE_UNKNOWN
            ),
            [("addProps.propType", 2)]
        );
    }
}
