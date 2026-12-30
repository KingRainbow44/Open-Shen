use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_proto::Packet;
use open_shen_resources::{
    AbilityGroup, AbilityGroupTable, AddProp, AvatarCostumeRow, AvatarCurveRow,
    AvatarExtraLevelRow, AvatarExtraPropRow, AvatarFlycloakRow, AvatarHeroEntityRow,
    AvatarIdentityType, AvatarInappropriateNameRow, AvatarLevelRow, AvatarPromoteRow,
    AvatarRenameRow, AvatarReplaceCostumeRow, AvatarRow, AvatarSkillDepotRow, AvatarSkillRow,
    AvatarTables, AvatarTalentRow, AvatarTraceEffectRow, AvatarWeaponSkinRow, BirthdayMailRow,
    ConstValueRow, ConstValues, CountRange, CraftTables, CurveInfo, DestroyRule, DropCountLimits,
    DropEntry, DropRow, DropTables, DustThreshold, EntityAbility, EquipAffixRow, ExclusivePlatform,
    ExclusiveRuleRow, ExclusiveRuleType, ExpeditionOpenCond, ExpeditionOpenCondType, ExpeditionRow,
    ExpeditionTimeReward, ExpireRule, ExtraProp, FetterCardRow, FetterCond, FetterCondType,
    FetterLevelRow, FetterRow, ForgeRow, FurnitureRow, FurnitureSuiteRow,
    GameplayRecommendationRow, HomeTables, InherentProudSkillOpen, ItemLimitKey, ItemLimitRefresh,
    ItemLimits, ItemTables, ItemUse, ItemUseOp, ItemUseTarget, LevelLockRow, LocalTime, MailRow,
    MainPropShare, MaterialDeleteRow, MaterialRow, MaterialType, MultiTable, OpenConfigTable,
    OpenStateCond, OpenStateCondType, OpenStateRow, OutputLimit, OverflowTransformRow,
    PlayerLevelRow, ProfilePictureRow, ProfilePictureUnlockType, PropGrowCurve, ProudSkillRow,
    QualityType, QuestTables, RecommendedMainProps, RecommendedSkills, RecommendedWeapon,
    ReliquaryAffixRow, ReliquaryDecomposeRow, ReliquaryDustRules, ReliquaryLevelRow,
    ReliquaryMainPropRow, ReliquaryOfferPurchaseRow, ReliquaryOfferRules, ReliquaryRow,
    ReliquarySetRow, ResourcePack, RewardControlRow, RewardRow, RoundType, SpecialFurnitureType,
    SpecialProudSkillOpen, Table, TalentMixin, TalentType, TpsAccessoryRow, TpsAmmunitionRow,
    TpsWeaponRow, TrialAvatarRow, TrialAvatarTemplateRow, TrialReliquaryRow, WeaponLevelRow,
    WeaponPromoteRow, WeaponProp, WeaponRow, WeaponTables,
};
use open_shen_types::{
    AvatarId, ClientSeq, DropId, ElementType, EquipType, FightProp, GadgetId, ItemCount, ItemId,
    ItemLimitType, ItemType, MainQuestId, QuestId, RewardId, SkillDepotId, SkillId, Uid,
    UnixMillis, WeaponType,
};

use super::cond::{self, CondKind};
use super::profile::{DefaultNameCard, NameLimits, ProfilePictureId};
use super::props::StaminaRules;
use super::resin::ResinRules;
use crate::avatar::{CostumeId, FlycloakId, TraceEffectId, TrialId, WeaponSkinId};
use crate::event::{PlayerEvent, PlayerEventKind};
use crate::intent::{
    SendKeyedMail, SendMail, SendOverflowMail, SubmitAudit, SubmitRenameAudit, UseGainedItem,
};
use crate::item::Currency;

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
pub(crate) const AETHER: AvatarId = AvatarId(10_000_005);
pub(crate) const LUMINE: AvatarId = AvatarId(10_000_007);
/// Aether's second depot, made up like 7.2's 504, with a depot group of its own.
pub(crate) const AETHER_WIND_DEPOT: SkillDepotId = SkillDepotId(9004);
/// The targets of Aether's depot groups, made up like 7.2's 501 and 504 groups.
pub(crate) const AETHER_DEPOT_ABILITY: &str = "Test_PlayerBoy_ExtraAttack_Common";
pub(crate) const AETHER_WIND_ABILITIES: [&str; 2] =
    ["Test_PlayerBoy_ExtraAttack_Wind", "Test_Player_UziExplode"];
/// Made up, as are the depot ids below.
pub(crate) const OTHER_AVATAR: AvatarId = AvatarId(10_000_901);
/// `OTHER_AVATAR`'s depot and the wind depot open the special proud skill 903501 with it.
pub(crate) const SPECIAL_PROUD_QUEST: QuestId = QuestId(90351);
/// Made up, with an `initialWeapon` no weapon row has.
pub(crate) const UNARMED_AVATAR: AvatarId = AvatarId(10_000_902);
/// A normal avatar with the traveler's candidate depots, as 7.2's 10000117.
pub(crate) const CAND_DEPOT_AVATAR: AvatarId = AvatarId(10_000_903);
/// The 7.2 traveler's `hpBase`, which every test avatar shares.
pub(crate) const TRAVELER_HP: f32 = 911.791;
/// The shooter of a player born as Aether, and of one born as Lumine.
pub(crate) const SHOOTER: AvatarId = AvatarId(10_000_134);
pub(crate) const SHOOTER_TWIN: AvatarId = AvatarId(10_000_135);
/// What the shooter holds as an avatar's weapon, which the bag shows as any other.
pub(crate) const CROSSBOW: ItemId = ItemId(10012);
pub(crate) const ICE_GUN: ItemId = ItemId(224_001);
pub(crate) const ICE_GUN_ABILITY: &str = "Test_TPS_IceGun_PressShoot";
pub(crate) const ELECTRIC_GUN: ItemId = ItemId(224_002);
pub(crate) const LAUNCHER: ItemId = ItemId(224_003);
pub(crate) const FIRE_GRENADE: ItemId = ItemId(224_004);
/// The ice gun's magazine, whose affix row is 2240121 at level 0 as in 7.3.
pub(crate) const ICE_MAGAZINE: u32 = 224_506;
pub(crate) const ICE_MAGAZINE_ITEM: ItemId = ItemId(223_112);
pub(crate) const ICE_MAGAZINE_ABILITY: &str = "Test_TPS_IceGun_Magazine";
/// The 7.2 Dull Blade, every test avatar's `initialWeapon`.
pub(crate) const DULL_BLADE: ItemId = ItemId(11101);
/// The 7.2 Aquila Favonia: one skill affix, starts locked.
pub(crate) const AQUILA_FAVONIA: ItemId = ItemId(11501);
/// The 7.2 Favonius Sword: `initialLockState` 2.
pub(crate) const FAVONIUS_SWORD: ItemId = ItemId(11401);
/// The 7.2 sword whose passive is kept to PlayStation logins, Aquila's affix.
pub(crate) const PSN_SWORD: ItemId = ItemId(11412);
/// The 7.2 Hunter's Bow, which no test avatar can hold.
pub(crate) const HUNTERS_BOW: ItemId = ItemId(15101);
/// A 7.2 four-star sword with `enhanceRule` 1, which can't be fed to another weapon.
pub(crate) const UNFEEDABLE_SWORD: ItemId = ItemId(11413);
/// `UNFEEDABLE_SWORD`'s 7.2 `awakenMaterial`, `stackLimit` 9999.
pub(crate) const AWAKEN_MATERIAL: ItemId = ItemId(200_103);
/// The 7.2 Enhancement Ore, `stackLimit` 99999, `ITEM_USE_ADD_WEAPON_EXP` 400.
pub(crate) const ORE: ItemId = ItemId(104_011);
/// The 7.2 Fine and Mystic Enhancement Ores: `ITEM_USE_ADD_WEAPON_EXP` 2000 and 10000.
pub(crate) const FINE_ORE: ItemId = ItemId(104_012);
pub(crate) const MYSTIC_ORE: ItemId = ItemId(104_013);
/// The 7.2 quest item 101501: `stackLimit` 100, `globalItemLimit` 10.
pub(crate) const KEEPSAKE: ItemId = ItemId(101_501);
/// Made-up caps kept for all time: ore 100 and Dull Blade's rank 1 forbid, fine ore 1 doesn't.
pub(crate) const PERSISTENT_LIMIT: ItemLimitType = ItemLimitType(7);
/// Made-up output caps, kept for the day: ore 10, forbidding.
pub(crate) const DAILY_LIMIT: ItemLimitType = ItemLimitType(22);
/// Refreshed daily and capping nothing, as gathering's 3.4 type.
pub(crate) const UNCAPPED_LIMIT: ItemLimitType = ItemLimitType(40);
/// Made up: capping no item, but handing out once a day (twice before it refuses), 3 in all.
pub(crate) const OUTPUT_COUNTED_LIMIT: ItemLimitType = ItemLimitType(28);
/// The 7.2 Sanctifying Unction: `ITEM_USE_ADD_RELIQUARY_EXP` 2500.
pub(crate) const UNCTION: ItemId = ItemId(105_003);
/// Made-up promote materials of the Aquila Favonia's first ascension.
pub(crate) const PROMOTE_ORE: ItemId = ItemId(114_001);
/// 7.2 Raiden passive: swords and polearms ascend for half the Mora. No depot opens it.
pub(crate) const HALF_PROMOTE_MORA: u32 = 522_501;
/// `requiredExps` of five star weapons, levels 1 to 40, in the 7.2 `WeaponLevelExcelConfigData`.
pub(crate) const WEAPON_EXP_5_STAR_7_2: [u32; 40] = [
    600, 950, 1350, 1800, 2325, 2925, 3525, 4200, 4950, 5700, 6525, 7400, 8300, 9225, 10200, 11250,
    12300, 13425, 14600, 15750, 17850, 19175, 20550, 21975, 23450, 24950, 26475, 28050, 29675,
    31350, 33050, 34800, 36575, 38400, 40250, 42150, 44100, 46100, 48125, 50150,
];
/// `exp` of rank 5 artifacts, levels 1 to 20, in the 7.2 `ReliquaryLevelExcelConfigData`.
pub(crate) const RELIC_EXP_5_STAR_7_2: [u32; 20] = [
    3000, 3725, 4425, 5150, 5900, 6675, 7500, 8350, 9225, 10125, 11050, 12025, 13025, 15150, 17600,
    20375, 23500, 27050, 31050, 35575,
];
/// The 7.2 stamina dish: `ITEM_USE_ADD_CUR_STAMINA` 40, one at a time, 300 s in group 98.
pub(crate) const STAMINA_DISH: ItemId = ItemId(108_034);
/// The 7.2 Pyro energy dish: `ITEM_USE_ADD_ELEM_ENERGY` 1, 50, with 5 s in group 1.
pub(crate) const ENERGY_DISH: ItemId = ItemId(102_001);
/// The 7.2 first team dish: team buff 120201 for 300 s.
pub(crate) const BUFF_DISH: ItemId = ItemId(108_001);
/// The 7.2 first revive dish: relive, then avatar buff 200102 for its row's time, 120 s in 99.
pub(crate) const REVIVE_DISH: ItemId = ItemId(108_005);
/// A 7.2 healing dish: avatar buff 100102 for 31 s on a living avatar, satiation 14 and 69000.
pub(crate) const HEAL_DISH: ItemId = ItemId(108_020);
/// The 7.2 Fragile Resin: `ITEM_USE_ADD_ITEM` 60 resin, up to 20 at once.
pub(crate) const FRAGILE_RESIN: ItemId = ItemId(107_009);
/// The 7.2 consumable 100225: `ITEM_USE_MAKE_GADGET` 70300080, one at a time.
pub(crate) const GADGET_ITEM: ItemId = ItemId(100_225);
/// A 7.2 chest material: `ITEM_USE_OPEN_RANDOM_CHEST` on drop 7000600, here two ores.
pub(crate) const LOOT_CHEST: ItemId = ItemId(115_001);
pub(crate) const LOOT_CHEST_DROP: DropId = DropId(7_000_600);
/// Made-up rows rolling one `ORE`: daily cap 1, history cap 2 and activity cap 1.
pub(crate) const EVERYDAY_DROP: DropId = DropId(9_100_001);
pub(crate) const HISTORY_DROP: DropId = DropId(9_100_002);
pub(crate) const ACTIVITY_DROP: DropId = DropId(9_100_003);
/// Made up: rolls one `ORE` under no count cap, only for `SOURCED_DROP_LIMIT` rolls.
pub(crate) const SOURCED_DROP: DropId = DropId(9_100_004);
pub(crate) const SOURCED_DROP_LIMIT: ItemLimitType = ItemLimitType::RANDOM_CHEST;
/// Made-up rewards of one `ORE`: granted once ever, and only under `SOURCED_DROP_LIMIT`.
pub(crate) const ONCE_REWARD: RewardId = RewardId(9_200_001);
pub(crate) const SOURCED_REWARD: RewardId = RewardId(9_200_002);
/// Made-up mail templates carrying `ONCE_REWARD` and `MISSING_REWARD`.
pub(crate) const ONCE_REWARD_MAIL: u32 = 9_300_001;
pub(crate) const MISSING_REWARD_MAIL: u32 = 9_300_002;
/// Strongbox recipe 1, three rank 5 artifacts for one of `STRONGBOX_DROP`.
pub(crate) const STRONGBOX_RECIPE: u32 = 1;
/// The 3.4 drop of recipe 1, here always one `RELIC_NECKLACE`.
pub(crate) const STRONGBOX_DROP: DropId = DropId(23_100_000);
/// Recipe 1 without its drop, as the 7.2-only recipes 15 to 40 read.
pub(crate) const DROPLESS_RECIPE: u32 = 15;
/// A made-up recipe 1 that needs rank 6 artifacts.
pub(crate) const RANK_SIX_RECIPE: u32 = 9001;
/// A made-up recipe 1 on `LOOT_CHEST_DROP`, so its roll is two ores.
pub(crate) const ORE_RECIPE: u32 = 9002;
/// A made-up recipe 1 that takes one artifact, as many as its drop makes.
pub(crate) const ONE_PIECE_RECIPE: u32 = 9003;
/// A made-up book whose `ITEM_USE_ADD_EXP` only a claim lets the bag use.
pub(crate) const CLAIMABLE: ItemId = ItemId(900_003);
/// A made-up quest item: `ITEM_USE_ADD_CUR_HP` 300 on the current team, as 7.2's 100145 with 0.
pub(crate) const HP_ITEM: ItemId = ItemId(900_004);
/// A made-up chain item: `ITEM_USE_ADD_GADGET_CHAIN_LEVEL` 2 on `ITEM_CHAIN`, as 7.2's 121615.
pub(crate) const CHAIN_ITEM: ItemId = ItemId(900_005);
pub(crate) const ITEM_CHAIN: u32 = 100_010;
/// Made-up unlock items: the first names `KNOWN_FORGE`, the rest no row or no id at all.
pub(crate) const FORGE_FORMULA: ItemId = ItemId(900_006);
pub(crate) const STRAY_RECIPE: ItemId = ItemId(900_007);
pub(crate) const STRAY_FORGE: ItemId = ItemId(900_008);
pub(crate) const STRAY_COMBINE: ItemId = ItemId(900_009);
pub(crate) const BLANK_FORMULA: ItemId = ItemId(900_010);
pub(crate) const KNOWN_FORGE: u32 = 901;
/// Unlock furniture suite 31, a row of the home tables, and suite 4242, which is not.
pub(crate) const SUITE_SCROLL: ItemId = ItemId(900_013);
pub(crate) const STRAY_SUITE_SCROLL: ItemId = ItemId(900_014);
pub(crate) const KNOWN_SUITE: u32 = 31;
/// Made-up selector chests: 2 `ORE`, 1 `FINE_ORE` or item 999999, which no table has.
pub(crate) const ORE_SELECTOR: ItemId = ItemId(900_015);
/// Made up: one `ORE` or `FINE_ORE`, as 7.2's 116002 picks one weapon.
pub(crate) const ITEM_SELECTOR: ItemId = ItemId(900_016);
/// Made up: picks `PROMOTE_REWARD`, `ONCE_REWARD` or `MISSING_REWARD`, as 7.2's 116004 does.
pub(crate) const REWARD_SELECTOR: ItemId = ItemId(900_017);
/// Made up: three at once make one `FINE_ORE`, as 7.2's 101501 makes 101507 from ten.
pub(crate) const ORE_PIECE: ItemId = ItemId(900_018);
/// Made up: three at once make one `SINGLE`, which the bag holds only one of.
pub(crate) const SINGLE_PIECE: ItemId = ItemId(900_019);
/// The 7.2 106000: `ITEM_USE_ADD_PERSIST_STAMINA` 20 on the current team, here up to 5 at once.
pub(crate) const STAMINA_LIMIT_ITEM: ItemId = ItemId(106_000);
/// A made-up material with `stackLimit` 1.
pub(crate) const SINGLE: ItemId = ItemId(900_001);

/// Goes 60 s after it is obtained and returns 1.5 Mora and 0.1 ore a unit, rounded down.
pub(crate) const EXPIRING: ItemId = ItemId(900_401);

/// Goes an hour into the week after the one it was obtained in.
pub(crate) const WEEKLY: ItemId = ItemId(900_402);

/// Goes all at once at `DATED_AT`, server local time.
pub(crate) const DATED: ItemId = ItemId(900_403);

pub(crate) const DATED_AT: LocalTime = LocalTime(1_795_147_200_000);

/// A seed that goes 60 s after it is obtained, with no returns.
pub(crate) const EXPIRING_SEED: ItemId = ItemId(900_404);
/// A made-up material with `useOnGain` and no use op, so nothing applies it.
pub(crate) const ON_GAIN: ItemId = ItemId(900_002);
/// The 7.2 light stone energy: `ITEM_USE_ADD_REGIONAL_PLAY_VAR` `LightStoneEnergy` 1, on gain.
pub(crate) const LIGHT_STONE_ENERGY: ItemId = ItemId(101_713);
/// 7.2's on-gain Michiae chest: crystal var 50, then drop 212000002, here `SOURCED_DROP`.
pub(crate) const GAIN_CHEST: ItemId = ItemId(101_689);
/// The Scarlet Quartz: buff 500101 for 25 s on the team, on gain.
pub(crate) const SCARLET_QUARTZ: ItemId = ItemId(101_005);
/// A made-up on-gain pouch of three `ORE`.
pub(crate) const ORE_POUCH: ItemId = ItemId(900_020);
/// The 7.2 phlogiston gather extra: `ITEM_USE_ADD_PHLOGISTON` 20, on gain.
pub(crate) const PHLOGISTON: ItemId = ItemId(120_961);
/// 7.2's first music game book theme, sold by shop 2200 and used on gain.
pub(crate) const BOOK_THEME: ItemId = ItemId(319_001);
/// The 7.2 item of profile frame 100011, used on gain.
pub(crate) const FRAME_ITEM: ItemId = ItemId(216_001);
/// A made-up on-gain chest whose drop rolls one `ORE` and the chest itself, a pack drop cycle.
pub(crate) const CYCLE_CHEST: ItemId = ItemId(900_011);
pub(crate) const CYCLE_DROP: DropId = DropId(9_100_005);
/// A made-up on-gain chest naming a drop no table has, as 7.2's 121427.
pub(crate) const DROPLESS_CHEST: ItemId = ItemId(900_012);
/// A made-up artifact: two weighted main props, three sub stats, two of them to start with.
pub(crate) const RELIC: ItemId = ItemId(900_101);
/// A made-up necklace of `RELIC`'s set, rank 5 like it.
pub(crate) const RELIC_NECKLACE: ItemId = ItemId(900_103);
/// The made-up set of `RELIC` and `RELIC_NECKLACE`: bonuses at 2 and 4 pieces.
pub(crate) const RELIC_SET: u32 = 9001;
/// The 7.2 open config of Aquila Favonia's affix, and the ability it adds.
pub(crate) const AQUILA_AFFIX: &str = "Weapon_Sword_Legend_Falcon";
/// Made-up open configs of `RELIC_SET`'s bonuses, each adding the ability of its name.
pub(crate) const SET_BONUS_2: &str = "Relic_Test_Set_2";
pub(crate) const SET_BONUS_4: &str = "Relic_Test_Set_4";
/// A made-up artifact whose main props have no weight, so it cannot be rolled.
pub(crate) const UNWEIGHTED_RELIC: ItemId = ItemId(900_102);
/// A made-up flower the transmuter defines, starting with three sub stats, then with four.
pub(crate) const DEFINED_THREE: ItemId = ItemId(900_104);
pub(crate) const DEFINED_FOUR: ItemId = ItemId(900_105);
/// The definition row of `DEFINED_THREE` and `DEFINED_FOUR`, which only ever makes the second.
pub(crate) const DEFINITION: u32 = 1;
/// The 7.3 Artifact Transmuter, Sanctifying Elixir and Dust of Enlightenment.
pub(crate) const TRANSMUTER: ItemId = ItemId(220_109);
pub(crate) const ELIXIR: ItemId = ItemId(105_005);
pub(crate) const DUST: ItemId = ItemId(105_006);
/// The 7.2 Wanderer's Advice and Hero's Wit: `ITEM_USE_ADD_EXP` 1000 and 20000.
pub(crate) const WANDERERS_ADVICE: ItemId = ItemId(104_001);
pub(crate) const HEROS_WIT: ItemId = ItemId(104_003);
/// The 7.2 Vayuda Turquoise Sliver, the first ascension's gem in the test promote row.
pub(crate) const GEM: ItemId = ItemId(104_161);
/// A made-up constellation material, the cost of each of `OTHER_AVATAR`'s talents.
pub(crate) const CONSTELLATION: ItemId = ItemId(900_301);
/// A made-up card: `ITEM_USE_GAIN_AVATAR` on gain for `OTHER_AVATAR`, its other params blank.
pub(crate) const OTHER_CARD: ItemId = ItemId(900_302);
/// A made-up card for `OTHER_AVATAR` at initial level 5, as 7.2's 3021 for Kaeya.
pub(crate) const LEVEL_5_CARD: ItemId = ItemId(900_303);
/// `OTHER_AVATAR`'s talents: ability and recharge, +3 to `skills[1]`, +3 burst and a charge.
pub(crate) const TALENTS: [u32; 3] = [901, 902, 903];
/// The ability and open config of `TALENTS[0]`.
pub(crate) const TALENT_ABILITY: &str = "Other_Constellation_1";
/// The ability and open config of `OTHER_AVATAR`'s promote 0 passive, cutting city 1 expeditions.
pub(crate) const PASSIVE_ABILITY: &str = "Other_Passive_1";
/// The ability and open config of `OTHER_AVATAR`'s promote 1 passive, 4 h extra output in city 1.
pub(crate) const PROMOTE_PASSIVE_ABILITY: &str = "Other_Passive_2";
/// Proud skill 903301's ability and open config, an `effectiveForTeam` passive raising skill 1.
pub(crate) const TEAM_PASSIVE_ABILITY: &str = "Other_Passive_Team";
/// Open configs of the level 2 proud skills of skill 90031 and of skill 90021 (a higher id).
pub(crate) const SKILL_LEVEL_ABILITY: &str = "Other_Skill_90031_Level_2";
pub(crate) const OTHER_SKILL_LEVEL_ABILITY: &str = "Other_Skill_90021_Level_2";
/// The 7.2 Masterless Stella Fortuna, `CONST_VALUE_RARE_GROWTH_PARAM`'s item.
pub(crate) const STELLA: ItemId = ItemId(104_300);
/// Made-up weapon skins for swords and bows, and the item that unlocks both and an unknown one.
pub(crate) const SWORD_SKIN: WeaponSkinId = WeaponSkinId(990_201);
pub(crate) const BOW_SKIN: WeaponSkinId = WeaponSkinId(990_205);
pub(crate) const SKIN_ITEM: ItemId = ItemId(900_304);
/// Made-up trace effects of `OTHER_AVATAR` and of Aether.
pub(crate) const OTHER_TRACE: TraceEffectId = TraceEffectId(990_101);
pub(crate) const AETHER_TRACE: TraceEffectId = TraceEffectId(990_102);
/// A trace effect's item shares its id, as every 7.2 one does.
pub(crate) const TRACE_ITEM: ItemId = ItemId(OTHER_TRACE.0);
/// Made up: `OTHER_AVATAR` at level 25, so promote 1, on the level 20 template.
pub(crate) const TRIAL: TrialId = TrialId(901);
/// Made up: Aether at level 5, the born traveler's id.
pub(crate) const AETHER_TRIAL: TrialId = TrialId(902);
/// Made up: its avatar id has no avatar row.
pub(crate) const ROWLESS_TRIAL: TrialId = TrialId(903);
/// Made up: Lumine at level 5.
pub(crate) const LUMINE_TRIAL: TrialId = TrialId(904);
/// Made up: Aether on the chosen traveler's current depot, as 7.2's `trialSkillDepotId` of the id.
pub(crate) const TRAVELER_DEPOT_TRIAL: TrialId = TrialId(905);
pub(crate) const TRAVELER_ELEMENT_TRIAL: TrialId = TrialId(909);
/// `OTHER_AVATAR` at 5 with the 3.4 server columns: its own weapon, artifact, talents and skills.
pub(crate) const SEEDED_TRIAL: TrialId = TrialId(906);
/// `SEEDED_TRIAL`'s columns at 20 without its artifact, every list flagged to take the template.
pub(crate) const TEMPLATED_TRIAL: TrialId = TrialId(907);
/// `SEEDED_TRIAL`'s columns on a dynamic level, its weapon at 10.
pub(crate) const DYNAMIC_SEEDED_TRIAL: TrialId = TrialId(908);
/// The `exp` of levels 1 to 20 in the 7.2 `AvatarLevelExcelConfigData`.
pub(crate) const AVATAR_EXP_7_2: [u32; 20] = [
    1000, 1325, 1700, 2150, 2625, 3150, 3725, 4350, 5000, 5700, 6450, 7225, 8050, 8925, 9825,
    10750, 11725, 12725, 13775, 14875,
];
/// The 7.2 travelers' pictures, unlocked by their avatar ids.
pub(crate) const AETHER_PICTURE: ProfilePictureId = ProfilePictureId(1);
pub(crate) const LUMINE_PICTURE: ProfilePictureId = ProfilePictureId(2);
/// Made up, unlocked by `OTHER_AVATAR`.
pub(crate) const OTHER_PICTURE: ProfilePictureId = ProfilePictureId(990_001);
/// The 7.2 `PROFILE_PICTURE_UNLOCK_BY_DEFAULT` picture with an icon.
pub(crate) const DEFAULT_PICTURE: ProfilePictureId = ProfilePictureId(900_003);
/// The 7.2 picture of `PICTURE_ITEM`.
pub(crate) const ITEM_PICTURE: ProfilePictureId = ProfilePictureId(99_999);
/// The 7.2 item that unlocks `ITEM_PICTURE` on gain.
pub(crate) const PICTURE_ITEM: ItemId = ItemId(320_001);
/// A 7.2 name card item, `ITEM_USE_GAIN_NAME_CARD` on gain.
pub(crate) const NAME_CARD_ITEM: ItemId = ItemId(210_002);
/// A made-up furniture item with `stackLimit` 2.
pub(crate) const CHAIR: ItemId = ItemId(900_201);
/// `OTHER_AVATAR`'s promote 1 reward: 1000 Mora.
pub(crate) const PROMOTE_REWARD: RewardId = RewardId(200_010);
/// `OTHER_AVATAR`'s friendship level 10 reward: `NAME_CARD_ITEM`.
pub(crate) const FETTER_REWARD: RewardId = RewardId(200_011);
/// `OTHER_AVATAR`'s default outfit, its costume and Aether's, all made up and owned from login.
pub(crate) const OTHER_DEFAULT_COSTUME: CostumeId = CostumeId(990_300);
pub(crate) const OTHER_COSTUME: CostumeId = CostumeId(990_301);
pub(crate) const AETHER_COSTUME: CostumeId = CostumeId(990_302);
/// Made up: what a Lumine trial wears when its row names no costume.
pub(crate) const LUMINE_REPLACE_COSTUME: CostumeId = CostumeId(990_303);
/// Made up: `ITEM_USE_GAIN_COSTUME` of `OTHER_COSTUME` on gain, as 7.2's 340000.
pub(crate) const COSTUME_ITEM: ItemId = ItemId(900_305);
/// Made up, unlocked by `OTHER_COSTUME`, as 7.2's `PROFILE_PICTURE_UNLOCK_BY_COSTUME` rows.
pub(crate) const COSTUME_PICTURE: ProfilePictureId = ProfilePictureId(990_002);
/// The 7.2 Starlit glider and its material, which gains it on gain.
pub(crate) const STARLIT: FlycloakId = FlycloakId(140_002);
pub(crate) const STARLIT_ITEM: ItemId = ItemId(140_002);
/// The 7.2 glider kept to PlayStation logins by the 3.4 exclusive rule.
pub(crate) const PSN_GLIDER: FlycloakId = FlycloakId(140_003);
pub(crate) const PC_PLATFORM: u32 = 3;
pub(crate) const PS5_PLATFORM: u32 = 8;
/// Made up: `OTHER_AVATAR`'s `ITEM_USE_GAIN_AVATAR_TALENT_MATERIAL`, as 7.2's 6002 for Ayaka.
pub(crate) const TALENT_MATERIAL_ITEM: ItemId = ItemId(900_306);
/// Made up, as 7.2's 101963: `ITEM_USE_ADD_AVATAR_EXTRA_PROPERTY` of `EXTRA_PROP` on the hero.
pub(crate) const EXTRA_PROP_ITEM: ItemId = ItemId(900_320);
/// Made up, as 7.2's 121273: `EXTRA_PROP_ITEM` used on gain.
pub(crate) const EXTRA_PROP_GAIN_ITEM: ItemId = ItemId(900_321);
/// Made up: 3 base ATK per use, at most 2 uses.
pub(crate) const EXTRA_PROP: u32 = 1001;
/// The 7.2 book 100178: `ITEM_USE_UNLOCK_CODEX` of books entry 50001001 on gain, stack limit 5.
pub(crate) const BOOK: ItemId = ItemId(100_178);
/// The 7.2 Oceanid card 330019: `ITEM_USE_GAIN_GCG_CARD` of card 2201 on gain, stack limit 1.
pub(crate) const GCG_CARD: ItemId = ItemId(330_019);
/// `OTHER_AVATAR`'s friendship entries: always finished, from friendship level 2, never finished.
pub(crate) const OPEN_FETTER: u32 = 990_401;
pub(crate) const LEVEL_2_FETTER: u32 = 990_402;
pub(crate) const UNFINISHED_FETTER: u32 = 990_403;
/// More of `OTHER_AVATAR`'s: from `FETTER_QUEST`, from scene 3's point 10, from promote level 1.
pub(crate) const QUEST_FETTER: u32 = 990_404;
pub(crate) const POINT_FETTER: u32 = 990_405;
pub(crate) const PROMOTE_FETTER: u32 = 990_406;
/// Made up: `OTHER_AVATAR`'s photograph pose entry and the item that unlocks it.
pub(crate) const POSE_FETTER: u32 = 990_407;
pub(crate) const POSE_ITEM: ItemId = ItemId(318_990);
/// `OTHER_AVATAR`'s birthday voice line, opened by a login on the player's birthday.
pub(crate) const BIRTHDAY_FETTER: u32 = 990_408;
pub(crate) const FETTER_QUEST: u32 = 990_502;
/// Made up: opens at rank 14 with its 4 and 8 hour rewards, the second also needing `WAYPOINT`.
pub(crate) const EXPEDITION: u32 = 101;
pub(crate) const WAYPOINT_EXPEDITION: u32 = 102;
/// Made up: renames `OTHER_AVATAR` for one `ORE` once `RENAME_PRE_QUEST` is finished.
pub(crate) const ITEM_RENAME: u32 = 1;
/// Made up: a rename row with no rename item, as a quest-only row would be.
pub(crate) const QUEST_ONLY_RENAME: u32 = 2;
pub(crate) const RENAME_PRE_QUEST: u32 = 990_501;
/// Refused for `ITEM_RENAME` and `UNSEEDED_RENAME`.
pub(crate) const INAPPROPRIATE_NAME: &str = "Jester";
/// Made up: renames `UNARMED_AVATAR` for one `ORE`, on a row the pack seeded no mails for.
pub(crate) const UNSEEDED_RENAME: u32 = 3;
/// `ITEM_RENAME`'s mails, the 3.4 Wanderer row's.
pub(crate) const AUDIT_FAIL_MAIL: u32 = 90;
pub(crate) const RESET_MAIL: u32 = 89;
pub(crate) const IP_RESET_MAIL: u32 = 99;
/// The 7.2 birthday mail in effect since 2022-09-28, its reward made up: one `FINE_ORE`.
pub(crate) const BIRTHDAY_MAIL: u32 = 82;
pub(crate) const BIRTHDAY_REWARD: RewardId = RewardId(240_006);
pub(crate) const BIRTHDAY_REWARD_ITEM: ItemId = FINE_ORE;
/// The 7.2 `needExp` of friendship levels 1 to 10.
pub(crate) const FETTER_EXP_7_2: [u32; 10] =
    [1000, 1550, 2050, 2600, 3175, 3750, 4350, 4975, 5650, 6325];

/// Level 2's reward: Mora and ores, as the 7.2 level rewards are.
pub(crate) const LEVEL_2_REWARD: RewardId = RewardId(200_002);

/// Level 3's reward holds more resin than the hard max, so the bag check refuses it.
pub(crate) const OVER_CAP_REWARD: RewardId = RewardId(200_003);

/// Level 4's reward id, which no reward row carries.
pub(crate) const MISSING_REWARD: RewardId = RewardId(200_004);

/// Level 5's reward: two lines of one ore whose sum passes `u32::MAX`.
pub(crate) const OVERFLOW_REWARD: RewardId = RewardId(200_005);
/// A made-up virtual furniture item, no `stackLimit`, as the 7.2 rows have.
pub(crate) const VIRTUAL_CHAIR: ItemId = ItemId(900_202);

#[derive(Resource, Default)]
struct EventLog(Vec<PlayerEventKind>);

#[derive(Resource, Default)]
struct Submitted(Vec<SubmitAudit>);

/// Quest and main quest ids the test evaluators read as finished.
#[derive(Resource, Default)]
struct FinishedQuests(BTreeSet<u32>);

fn quest_finished(world: &World, _: Entity, params: [u32; 2]) -> bool {
    world
        .get_resource::<FinishedQuests>()
        .is_some_and(|quests| quests.0.contains(&params[0]))
}

#[derive(Resource, Default)]
struct Mailed(Vec<SendOverflowMail>);

#[derive(Resource, Default)]
struct UsedOnGain(Vec<UseGainedItem>);

#[derive(Resource, Default)]
struct Posted(Vec<SendMail>);

#[derive(Resource, Default)]
struct KeyedPosted(Vec<SendKeyedMail>);

#[derive(Resource, Default)]
struct RenamesSubmitted(Vec<SubmitRenameAudit>);

const EVENT_LOG: Plugin = Plugin {
    name: "test-event-log",
    api: 1,
    build: |registrar| {
        registrar.add(crate::PLUGIN);
        registrar.on_event::<PlayerEvent>(|world, event| {
            world
                .get_resource_or_init::<EventLog>()
                .0
                .push(event.kind.clone());
        });

        registrar.on_intent::<SubmitAudit>(|world, intent| {
            world.get_resource_or_init::<Submitted>().0.push(intent);
        });

        registrar.on_intent::<SendOverflowMail>(|world, intent| {
            world.get_resource_or_init::<Mailed>().0.push(intent);
        });

        registrar.on_intent::<UseGainedItem>(|world, intent| {
            world.get_resource_or_init::<UsedOnGain>().0.push(intent);
        });

        registrar.on_intent::<SendMail>(|world, intent| {
            world.get_resource_or_init::<Posted>().0.push(intent);
        });

        registrar.on_intent::<SendKeyedMail>(|world, intent| {
            world.get_resource_or_init::<KeyedPosted>().0.push(intent);
        });

        registrar.on_intent::<SubmitRenameAudit>(|world, intent| {
            world
                .get_resource_or_init::<RenamesSubmitted>()
                .0
                .push(intent);
        });
    },
};

/// The two travelers the born screen offers, plus two avatars that are not travelers.
pub(crate) fn test_pack() -> ResourcePack {
    test_pack_with(const_values())
}

pub(crate) fn test_pack_with(const_values: ConstValues) -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(avatar_tables());
    pack.set_weapon(weapon_tables());
    pack.set_scene(crate::scene_progress::tests::scene_tables());
    pack.set_gadget(crate::scene_progress::tests::gadget_tables());
    pack.set_dungeon(crate::scene_progress::tests::dungeon_tables());
    pack.set_monster(crate::scene_progress::tests::monster_tables());
    pack.set_quest(QuestTables::default());
    let suite = FurnitureSuiteRow { suite_id: KNOWN_SUITE };
    pack.set_home(HomeTables {
        suites: Table::from_rows("suites", vec![suite]).unwrap(),
        ..HomeTables::default()
    });

    let forge = ForgeRow { id: KNOWN_FORGE, ..ForgeRow::default() };
    pack.set_craft(CraftTables {
        forges: Table::from_rows("forges", vec![forge]).unwrap(),
        reliquary_decomposes: Table::from_rows("strongbox", strongbox_rows()).unwrap(),
        ..CraftTables::default()
    });

    let loot = DropRow {
        id: LOOT_CHEST_DROP,
        random_type: 1,
        min_level: 0,
        max_level: 0,
        entries: vec![DropEntry {
            id: ORE.0,
            count: CountRange::Fixed(2),
            weight: 10_000,
        }],
        count_limits: DropCountLimits::default(),
        source_type: ItemLimitType::NONE,
    };

    let strongbox = DropRow {
        id: STRONGBOX_DROP,
        random_type: 0,
        min_level: 0,
        max_level: 0,
        entries: vec![DropEntry {
            id: RELIC_NECKLACE.0,
            count: CountRange::Fixed(1),
            weight: 10_000,
        }],
        count_limits: DropCountLimits::default(),
        source_type: ItemLimitType::NONE,
    };

    let mut drops = vec![loot, strongbox];
    drops.extend(counted_drop_rows());
    pack.set_drops(DropTables {
        drops: Table::from_rows("drops", drops).unwrap(),
        rewards: Table::from_rows("rewards", reward_rows()).unwrap(),
        reward_controls: Table::from_rows("reward controls", reward_control_rows()).unwrap(),
        mails: Table::from_rows("mails", mail_rows()).unwrap(),
        birthday_mails: Table::from_rows("birthday mails", birthday_mail_rows()).unwrap(),
        ..DropTables::default()
    });

    let chair = FurnitureRow {
        id: CHAIR,
        stack_limit: 2,
        special_furniture_type: SpecialFurnitureType::Other,
        ..FurnitureRow::default()
    };

    let virtual_chair = FurnitureRow {
        id: VIRTUAL_CHAIR,
        stack_limit: 0,
        special_furniture_type: SpecialFurnitureType::Virtual,
        ..FurnitureRow::default()
    };

    pack.set_item(ItemTables {
        const_values,
        materials: Table::from_rows("materials", material_rows()).unwrap(),
        reliquaries: Table::from_rows("reliquaries", reliquary_rows()).unwrap(),
        furniture: Table::from_rows("furniture", vec![chair, virtual_chair]).unwrap(),
        reliquary_main_props: Table::from_rows("main props", main_prop_rows()).unwrap(),
        reliquary_affixes: Table::from_rows("affixes", affix_rows()).unwrap(),
        reliquary_levels: Table::from_rows("relic levels", reliquary_level_rows()).unwrap(),
        reliquary_sets: Table::from_rows("sets", reliquary_set_rows()).unwrap(),
        main_prop_guarantees: Table::default(),
        equip_affixes: Table::from_rows("equip affixes", equip_affix_rows()).unwrap(),
        reliquary_powerups: Vec::new(),
        buffs: Table::default(),
        share_cds: Table::default(),
        material_deletes: Table::from_rows("deletes", material_delete_rows()).unwrap(),
        item_limits: item_limits(),
        miracle_rings: Table::default(),
        miracle_ring_drops: Table::default(),
        reliquary_offers: Table::from_rows("definitions", vec![definition_row()]).unwrap(),
        reliquary_lock_options: Table::default(),
        reliquary_offer_rules: Some(reliquary_offer_rules()),
        reliquary_dust_rules: Some(reliquary_dust_rules()),
        wisp_cage_rules: None,
    });

    pack
}

// Not needless: the hero row has one field today and gains more on other branches.
#[allow(clippy::needless_update)]
pub(crate) fn avatar_tables() -> AvatarTables {
    let hero = |avatar_id: AvatarId| AvatarHeroEntityRow { avatar_id, ..Default::default() };
    let lumine = GameplayRecommendationRow { avatar_id: LUMINE, ..recommendation() };
    AvatarTables {
        avatars: Table::from_rows("avatars", avatar_rows()).unwrap(),
        skill_depots: Table::from_rows("depots", depot_rows()).unwrap(),
        skills: Table::from_rows("skills", skill_rows()).unwrap(),
        proud_skills: Table::from_rows("proud", proud_rows()).unwrap(),
        hero_entities: Table::from_rows("heroes", vec![hero(AETHER), hero(LUMINE)]).unwrap(),
        curves: Table::from_rows("curves", avatar_curve_rows()).unwrap(),
        promotes: MultiTable::from_rows("promotes", promote_rows()),
        levels: Table::from_rows("levels", avatar_level_rows()).unwrap(),
        player_levels: Table::from_rows("levels", player_level_rows()).unwrap(),
        level_locks: Table::from_rows("locks", level_lock_rows()).unwrap(),
        open_states: Table::from_rows("open states", open_state_rows()).unwrap(),
        overflow_transforms: Table::from_rows("overflow", vec![exp_overflow_row()]).unwrap(),
        talents: Table::from_rows("talents", talent_rows()).unwrap(),
        open_configs: open_configs(),
        trace_effects: Table::from_rows("traces", trace_effect_rows()).unwrap(),
        weapon_skins: Table::from_rows("weapon skins", weapon_skin_rows()).unwrap(),
        extra_levels: Table::from_rows("extra levels", extra_level_rows()).unwrap(),
        profile_pictures: Table::from_rows("pictures", profile_picture_rows()).unwrap(),
        ability_groups: ability_groups(),
        trials: Table::from_rows("trials", trial_rows()).unwrap(),
        trial_templates: Table::from_rows("trial templates", trial_template_rows()).unwrap(),
        trial_reliquaries: Table::from_rows("trial relics", trial_relic_rows()).unwrap(),
        costumes: Table::from_rows("costumes", costume_rows()).unwrap(),
        replace_costumes: Table::from_rows("replace costumes", vec![lumine_replace_costume()])
            .unwrap(),
        extra_props: Table::from_rows("extra props", vec![extra_prop_row()]).unwrap(),
        flycloaks: Table::from_rows("flycloaks", flycloak_rows()).unwrap(),
        fetter_levels: Table::from_rows("fetter levels", fetter_level_rows()).unwrap(),
        fetter_cards: MultiTable::from_rows("fetter cards", fetter_card_rows()),
        fetters: MultiTable::from_rows("fetters", fetter_rows()),
        expeditions: Table::from_rows("expeditions", expedition_rows()).unwrap(),
        renames: Table::from_rows("renames", rename_rows()).unwrap(),
        inappropriate_names: Table::from_rows("names", inappropriate_name_rows()).unwrap(),
        exclusive_rules: Table::from_rows("exclusive rules", psn_rules()).unwrap(),
        recommendations: Table::from_rows("recommendations", vec![recommendation(), lumine])
            .unwrap(),
        ..Default::default()
    }
}

fn counted_drop_rows() -> Vec<DropRow> {
    let row = |id, count_limits| DropRow {
        id,
        random_type: 1,
        entries: vec![DropEntry {
            id: ORE.0,
            count: CountRange::Fixed(1),
            weight: 10_000,
        }],
        count_limits,
        ..DropRow::default()
    };
    let limits = |everyday, history, activity| DropCountLimits { everyday, history, activity };

    vec![
        row(EVERYDAY_DROP, limits(Some(1), None, None)),
        row(HISTORY_DROP, limits(None, Some(2), None)),
        row(ACTIVITY_DROP, limits(None, None, Some(1))),
        DropRow {
            source_type: SOURCED_DROP_LIMIT,
            ..row(SOURCED_DROP, limits(None, None, None))
        },
        DropRow {
            entries: vec![
                DropEntry {
                    id: ORE.0,
                    count: CountRange::Fixed(1),
                    weight: 10_000,
                },
                DropEntry {
                    id: CYCLE_CHEST.0,
                    count: CountRange::Fixed(1),
                    weight: 10_000,
                },
            ],
            ..row(CYCLE_DROP, limits(None, None, None))
        },
    ]
}

fn item_limits() -> ItemLimits {
    let material = |item: ItemId| ItemLimitKey { item_type: ItemType::Material, index: item.0 };
    let rank_1_weapon = ItemLimitKey { item_type: ItemType::Weapon, index: 1 };
    let persistent = OutputLimit {
        refresh: ItemLimitRefresh::Persistent,
        caps: HashMap::from([
            (material(ORE), 100),
            (material(FINE_ORE), 1),
            (rank_1_weapon, 1),
        ]),
        forbiddable: HashSet::from([material(ORE), rank_1_weapon]),
        ..OutputLimit::default()
    };

    let daily = OutputLimit {
        refresh: ItemLimitRefresh::Daily,
        caps: HashMap::from([(material(ORE), 10)]),
        forbiddable: HashSet::from([material(ORE)]),
        ..OutputLimit::default()
    };

    let counted = OutputLimit {
        refresh: ItemLimitRefresh::Daily,
        output_counts: DropCountLimits {
            everyday: Some(1),
            history: Some(3),
            activity: None,
        },
        ..OutputLimit::default()
    };

    let uncapped = OutputLimit {
        refresh: ItemLimitRefresh::Daily,
        ..OutputLimit::default()
    };

    // Made up: ore 1, so a third ore granted under the used item reward limit forbids.
    let use_item_reward = OutputLimit {
        refresh: ItemLimitRefresh::Persistent,
        caps: HashMap::from([(material(ORE), 1)]),
        forbiddable: HashSet::from([material(ORE)]),
        ..OutputLimit::default()
    };

    ItemLimits(HashMap::from([
        (PERSISTENT_LIMIT, persistent),
        (DAILY_LIMIT, daily),
        (UNCAPPED_LIMIT, uncapped),
        (OUTPUT_COUNTED_LIMIT, counted),
        (ItemLimitType::USE_ITEM_REWARD, use_item_reward),
    ]))
}

fn strongbox_rows() -> Vec<ReliquaryDecomposeRow> {
    let recipe = ReliquaryDecomposeRow {
        id: STRONGBOX_RECIPE,
        need_reliquary_count: 3,
        need_reliquary_rank_level: 5,
        drop_id: STRONGBOX_DROP,
    };
    vec![
        ReliquaryDecomposeRow { id: DROPLESS_RECIPE, drop_id: DropId(0), ..recipe },
        ReliquaryDecomposeRow {
            id: RANK_SIX_RECIPE,
            need_reliquary_rank_level: 6,
            ..recipe
        },
        ReliquaryDecomposeRow { id: ORE_RECIPE, drop_id: LOOT_CHEST_DROP, ..recipe },
        ReliquaryDecomposeRow {
            id: ONE_PIECE_RECIPE,
            need_reliquary_count: 1,
            ..recipe
        },
        recipe,
    ]
}

fn trial_rows() -> Vec<TrialAvatarRow> {
    let trial = |id: TrialId, avatar: AvatarId, level, is_dynamic_level| TrialAvatarRow {
        trial_avatar_id: id.0,
        trial_avatar_param_list: vec![avatar.0, level],
        is_dynamic_level,
        ..TrialAvatarRow::default()
    };

    let traveler_depot = TrialAvatarRow {
        trial_skill_depot_id: AETHER.0,
        ..trial(TRAVELER_DEPOT_TRIAL, AETHER, 5, false)
    };
    let traveler_element = TrialAvatarRow {
        trial_skill_depot_id: 2,
        ..trial(TRAVELER_ELEMENT_TRIAL, AETHER, 5, false)
    };

    let seeded = |id| TrialAvatarRow {
        trial_weapon_param_list: vec![FAVONIUS_SWORD.0, 5],
        trial_reliquary_list: vec![1],
        trial_talent_list: vec![1, 2],
        trial_inherent_proud_skill_list: vec![2],
        trial_avatar_skill_level: 4,
        specified_costume_id: OTHER_COSTUME.0,
        ..trial(id, OTHER_AVATAR, 5, false)
    };

    let templated = TrialAvatarRow {
        trial_avatar_param_list: vec![OTHER_AVATAR.0, 20],
        trial_reliquary_list: Vec::new(),
        is_trial_reliquary_list_use_template: true,
        is_trial_talent_list_use_template: true,
        is_trial_inherent_proud_skill_list_use_template: true,
        is_trial_avatar_skill_level_use_template: true,
        ..seeded(TEMPLATED_TRIAL)
    };

    let dynamic = TrialAvatarRow {
        is_dynamic_level: true,
        trial_weapon_param_list: vec![FAVONIUS_SWORD.0, 10],
        ..seeded(DYNAMIC_SEEDED_TRIAL)
    };

    vec![
        trial(TRIAL, OTHER_AVATAR, 25, false),
        trial(AETHER_TRIAL, AETHER, 5, true),
        trial(ROWLESS_TRIAL, AvatarId(10_000_999), 5, false),
        trial(LUMINE_TRIAL, LUMINE, 5, false),
        traveler_depot,
        traveler_element,
        seeded(SEEDED_TRIAL),
        templated,
        dynamic,
    ]
}

/// Shaped like 7.2's first two templates, with a talent and a higher skill level at 20.
fn trial_template_rows() -> Vec<TrialAvatarTemplateRow> {
    let low = TrialAvatarTemplateRow {
        trial_avatar_level: 1,
        trial_avatar_skill_level: 1,
        ..TrialAvatarTemplateRow::default()
    };
    let high = TrialAvatarTemplateRow {
        trial_avatar_level: 20,
        trial_avatar_skill_level: 2,
        trial_reliquary_list: vec![1],
        trial_talent_list: vec![1],
    };

    vec![low, high]
}

fn trial_relic_rows() -> Vec<TrialReliquaryRow> {
    vec![TrialReliquaryRow {
        id: 1,
        reliquary_id: RELIC,
        level: 5,
        main_prop_id: 90001,
        append_prop_list: vec![901021],
    }]
}

fn reliquary_rows() -> Vec<ReliquaryRow> {
    let relic = |id, main_prop_depot_id, equip_type| ReliquaryRow {
        id,
        main_prop_depot_id,
        append_prop_depot_id: 901,
        append_prop_num: 2,
        equip_type,
        rank_level: 5,
        set_id: RELIC_SET,
        max_level: 21,
        base_conv_exp: 3780,
        add_prop_levels: vec![5, 9, 13, 17, 21],
        ..ReliquaryRow::default()
    };
    vec![
        ReliquaryRow {
            destroy_rule: DestroyRule::ReturnMaterial,
            destroy_return_material: vec![Currency::Mora.item_id()],
            destroy_return_material_count: vec![420],
            ..relic(RELIC, 9000, EquipType::Bracer)
        },
        relic(UNWEIGHTED_RELIC, 9001, EquipType::Bracer),
        relic(RELIC_NECKLACE, 9000, EquipType::Necklace),
        ReliquaryRow {
            append_prop_depot_id: 902,
            append_prop_num: 3,
            ..relic(DEFINED_THREE, 9000, EquipType::Bracer)
        },
        ReliquaryRow {
            append_prop_depot_id: 902,
            append_prop_num: 4,
            ..relic(DEFINED_FOUR, 9000, EquipType::Bracer)
        },
    ]
}

fn definition_row() -> ReliquaryOfferPurchaseRow {
    ReliquaryOfferPurchaseRow {
        id: DEFINITION,
        set_id: RELIC_SET,
        append_num_weight_list: vec![0, 1],
        bracer_id_list: vec![DEFINED_THREE, DEFINED_FOUR],
        ..ReliquaryOfferPurchaseRow::default()
    }
}

/// The 7.3 constants, for flowers alone and with a table for levels 5 and 21.
fn reliquary_offer_rules() -> ReliquaryOfferRules {
    ReliquaryOfferRules {
        widget: TRANSMUTER,
        elixir: ELIXIR,
        chosen_affix_num: 2,
        set_limit: 2,
        cost_by_slot: HashMap::from([(EquipType::Bracer, 1)]),
        guaranteed_rolls: 2,
        min_rank: 5,
        min_level: 5,
        max_offered: 25,
        half_progress_per_elixir: 200,
        elixir_limit: 1,
        half_progress_by_level: BTreeMap::from([(5, 8), (21, 100)]),
        half_progress_by_material: BTreeMap::from([(UNCTION, 4)]),
    }
}

/// The 7.3 constants, for flowers alone.
fn reliquary_dust_rules() -> ReliquaryDustRules {
    ReliquaryDustRules {
        chosen_affix_num: 2,
        min_level: 21,
        min_rank: 5,
        min_initial_affixes: 3,
        dust: DUST,
        cost_by_slot: HashMap::from([(EquipType::Bracer, 1)]),
        progress_by_slot: HashMap::from([(EquipType::Bracer, 1)]),
        guaranteed_by_type: HashMap::from([(1, 2), (2, 3), (3, 4)]),
        thresholds: [(6, 2), (12, 2), (18, 3)]
            .map(|(progress, dust_type)| DustThreshold { progress, dust_type })
            .to_vec(),
    }
}

/// The 7.2 rank 5 level 1 values of the test main props, then the 7.2 exp of levels 2 to 21.
fn reliquary_level_rows() -> Vec<ReliquaryLevelRow> {
    let add = |prop_type, value| AddProp { prop_type, value };
    let first = ReliquaryLevelRow {
        rank: 5,
        level: 1,
        exp: 3000,
        add_props: vec![
            add(FightProp::Hp, 717.0),
            add(FightProp::HpPercent, 0.07),
            add(FightProp::AttackPercent, 0.07),
        ],
    };
    let later = (2..=21).map(|level| ReliquaryLevelRow {
        rank: 5,
        level,
        exp: RELIC_EXP_5_STAR_7_2
            .get(level as usize - 1)
            .copied()
            .unwrap_or(0),
        add_props: Vec::new(),
    });

    std::iter::once(first).chain(later).collect()
}

fn reliquary_set_rows() -> Vec<ReliquarySetRow> {
    vec![ReliquarySetRow {
        set_id: RELIC_SET,
        set_need_num: vec![2, 4],
        equip_affix_id: 290_001,
        guarantee_depot_id: 0,
    }]
}

/// The 7.2 Aquila Favonia's first two refinements, and made-up bonuses for the test set.
fn equip_affix_rows() -> Vec<EquipAffixRow> {
    let affix = |affix_id, id, level, add_props| EquipAffixRow {
        affix_id,
        id,
        level,
        add_props,
        ..EquipAffixRow::default()
    };

    let talent = |row: EquipAffixRow, open_config: &str, param_list: &[f32]| EquipAffixRow {
        open_config: open_config.to_owned(),
        param_list: param_list.to_vec(),
        ..row
    };

    let add = |prop_type, value| AddProp { prop_type, value };
    let first_refinement = affix(
        1_115_010,
        111_501,
        0,
        vec![add(FightProp::AttackPercent, 0.2)],
    );
    let two_pieces = affix(2_900_010, 290_001, 0, vec![add(FightProp::HpPercent, 0.18)]);
    let four_pieces = affix(2_900_011, 290_001, 1, vec![add(FightProp::Attack, 100.0)]);

    vec![
        talent(first_refinement, AQUILA_AFFIX, &[0.2, 1.0, 2.0, 15.0]),
        talent(
            affix(1_115_011, 111_501, 1, Vec::new()),
            AQUILA_AFFIX,
            &[0.25, 1.15, 2.3, 15.0],
        ),
        affix(1_115_012, 111_501, 2, Vec::new()),
        affix(1_115_013, 111_501, 3, Vec::new()),
        affix(1_115_014, 111_501, 4, Vec::new()),
        affix(1_114_130, 111_413, 0, Vec::new()),
        affix(1_114_134, 111_413, 4, Vec::new()),
        talent(two_pieces, SET_BONUS_2, &[0.18]),
        talent(four_pieces, SET_BONUS_4, &[]),
        talent(
            affix(2_240_121, 224_012, 0, Vec::new()),
            ICE_MAGAZINE_ABILITY,
            &[],
        ),
        talent(
            affix(2_240_010, 224_001, 0, Vec::new()),
            ICE_GUN_ABILITY,
            &[],
        ),
    ]
}

fn main_prop_rows() -> Vec<ReliquaryMainPropRow> {
    let main = |id, prop_depot_id, prop_type, weight| ReliquaryMainPropRow {
        id,
        prop_depot_id,
        prop_type,
        weight,
    };
    vec![
        main(90001, 9000, FightProp::HpPercent, 1),
        main(90002, 9000, FightProp::AttackPercent, 1),
        main(90011, 9001, FightProp::Hp, 0),
    ]
}

fn affix_rows() -> Vec<ReliquaryAffixRow> {
    let affix = |id, group_id, prop_type, prop_value| ReliquaryAffixRow {
        id,
        depot_id: 901,
        group_id,
        prop_type,
        prop_value,
        weight: 1,
        upgrade_weight: 1,
    };
    let transmuted = |id, group_id, prop_type| ReliquaryAffixRow {
        depot_id: 902,
        ..affix(id, group_id, prop_type, 1.0)
    };
    vec![
        affix(901021, 2, FightProp::Hp, 209.13),
        affix(901031, 3, FightProp::HpPercent, 0.0408),
        affix(901051, 5, FightProp::Attack, 13.62),
        transmuted(902021, 2, FightProp::Hp),
        transmuted(902051, 5, FightProp::Attack),
        transmuted(902081, 8, FightProp::Defense),
        transmuted(902201, 20, FightProp::Critical),
        transmuted(902221, 22, FightProp::CriticalHurt),
    ]
}

fn profile_picture_rows() -> Vec<ProfilePictureRow> {
    let picture = |id: ProfilePictureId, unlock_type, unlock_param| ProfilePictureRow {
        id: id.0,
        unlock_type,
        unlock_param,
        ..ProfilePictureRow::default()
    };
    let by_avatar =
        |id, avatar: AvatarId| picture(id, ProfilePictureUnlockType::ByAvatar, avatar.0);

    vec![
        by_avatar(AETHER_PICTURE, AETHER),
        by_avatar(LUMINE_PICTURE, LUMINE),
        by_avatar(OTHER_PICTURE, OTHER_AVATAR),
        picture(DEFAULT_PICTURE, ProfilePictureUnlockType::ByDefault, 0),
        picture(
            ITEM_PICTURE,
            ProfilePictureUnlockType::ByItem,
            PICTURE_ITEM.0,
        ),
        picture(
            COSTUME_PICTURE,
            ProfilePictureUnlockType::ByCostume,
            OTHER_COSTUME.0,
        ),
    ]
}

fn material_rows() -> Vec<MaterialRow> {
    let material = |id, stack_limit, use_on_gain| MaterialRow {
        id,
        item_type: ItemType::Material,
        stack_limit,
        use_on_gain,
        ..MaterialRow::default()
    };

    let exp_book = |id, exp: &str| MaterialRow {
        material_type: MaterialType::ExpFruit,
        item_use: vec![ItemUse {
            use_op: ItemUseOp::AddExp,
            use_param: vec![exp.to_owned()],
        }],
        ..material(id, 99_999, false)
    };

    let weapon_ore = |id, exp: &str| MaterialRow {
        item_use: vec![ItemUse {
            use_op: ItemUseOp::AddWeaponExp,
            use_param: vec![exp.to_owned()],
        }],
        ..material(id, 99_999, false)
    };

    let relic_exp = |id, exp: &str| MaterialRow {
        item_use: vec![ItemUse {
            use_op: ItemUseOp::AddReliquaryExp,
            use_param: vec![exp.to_owned()],
        }],
        ..material(id, 99_999, false)
    };

    let usable = |id, use_op, params: &[&str], max_use_count| MaterialRow {
        item_use: vec![ItemUse {
            use_op,
            use_param: params.iter().map(|param| (*param).to_owned()).collect(),
        }],
        max_use_count,
        ..material(id, 2000, false)
    };

    let card = |id, level: &str| MaterialRow {
        material_type: MaterialType::Avatar,
        item_use: vec![ItemUse {
            use_op: ItemUseOp::GainAvatar,
            use_param: vec![OTHER_AVATAR.0.to_string(), level.to_owned(), String::new()],
        }],
        ..material(id, 1000, true)
    };

    let dish = |row: MaterialRow, cd_group, cd_time_s| MaterialRow {
        use_target: ItemUseTarget::CurTeam,
        cd_group,
        cd_time_s,
        ..row
    };

    vec![
        usable(GADGET_ITEM, ItemUseOp::MakeGadget, &["70300080", ""], 1),
        dish(
            usable(STAMINA_DISH, ItemUseOp::AddCurStamina, &["40"], 1),
            98,
            300,
        ),
        dish(
            usable(ENERGY_DISH, ItemUseOp::AddElemEnergy, &["1", "50"], 1),
            1,
            5,
        ),
        dish(
            usable(BUFF_DISH, ItemUseOp::AddServerBuff, &["120201", "300"], 1),
            0,
            0,
        ),
        MaterialRow {
            use_target: ItemUseTarget::SpecifyDeadAvatar,
            item_use: vec![
                ItemUse {
                    use_op: ItemUseOp::ReliveAvatar,
                    use_param: vec![String::new()],
                },
                ItemUse {
                    use_op: ItemUseOp::AddServerBuff,
                    use_param: vec!["200102".to_owned(), String::new()],
                },
            ],
            cd_group: 99,
            cd_time_s: 120,
            ..usable(REVIVE_DISH, ItemUseOp::None, &[], 1)
        },
        MaterialRow {
            use_target: ItemUseTarget::SpecifyAliveAvatar,
            satiation_params: vec![14.0, 69000.0],
            ..usable(HEAL_DISH, ItemUseOp::AddServerBuff, &["100102", "31"], 1)
        },
        usable(FRAGILE_RESIN, ItemUseOp::AddItem, &["106", "60"], 20),
        usable(
            ORE_PIECE,
            ItemUseOp::CombineItem,
            &["3", FINE_ORE.to_string().as_str(), "1"],
            10,
        ),
        usable(
            SINGLE_PIECE,
            ItemUseOp::CombineItem,
            &["3", SINGLE.to_string().as_str(), "1"],
            10,
        ),
        material(ICE_MAGAZINE_ITEM, 99, false),
        usable(LOOT_CHEST, ItemUseOp::OpenRandomChest, &["7000600"], 99),
        usable(CLAIMABLE, ItemUseOp::AddExp, &["1000"], 99),
        usable(FORGE_FORMULA, ItemUseOp::UnlockForge, &["901"], 1),
        usable(STRAY_RECIPE, ItemUseOp::UnlockCookRecipe, &["4242"], 1),
        usable(STRAY_FORGE, ItemUseOp::UnlockForge, &["4242"], 1),
        usable(STRAY_COMBINE, ItemUseOp::UnlockCombine, &["4242"], 1),
        usable(BLANK_FORMULA, ItemUseOp::UnlockForge, &[""], 1),
        usable(SUITE_SCROLL, ItemUseOp::UnlockFurnitureSuite, &["31"], 1),
        usable(
            STRAY_SUITE_SCROLL,
            ItemUseOp::UnlockFurnitureSuite,
            &["4242"],
            1,
        ),
        MaterialRow {
            use_target: ItemUseTarget::CurTeam,
            ..usable(STAMINA_LIMIT_ITEM, ItemUseOp::AddPersistStamina, &["20"], 5)
        },
        usable(
            ORE_SELECTOR,
            ItemUseOp::ChestSelectItem,
            &[format!("{ORE}:2,{FINE_ORE}:1,999999:1").as_str(), ""],
            99,
        ),
        usable(
            ITEM_SELECTOR,
            ItemUseOp::AddSelectItem,
            &[format!("{ORE},{FINE_ORE}").as_str(), ""],
            99,
        ),
        usable(
            REWARD_SELECTOR,
            ItemUseOp::GrantSelectReward,
            &[
                format!("{PROMOTE_REWARD},{ONCE_REWARD},{MISSING_REWARD}").as_str(),
                "",
            ],
            99,
        ),
        MaterialRow {
            use_target: ItemUseTarget::PlayerAvatar,
            ..usable(
                EXTRA_PROP_ITEM,
                ItemUseOp::AddAvatarExtraProperty,
                &["1001"],
                5,
            )
        },
        MaterialRow {
            use_target: ItemUseTarget::PlayerAvatar,
            use_on_gain: true,
            ..usable(
                EXTRA_PROP_GAIN_ITEM,
                ItemUseOp::AddAvatarExtraProperty,
                &["1001"],
                1,
            )
        },
        MaterialRow {
            use_target: ItemUseTarget::CurTeam,
            ..usable(HP_ITEM, ItemUseOp::AddCurHp, &["300"], 2)
        },
        usable(
            CHAIN_ITEM,
            ItemUseOp::AddGadgetChainLevel,
            &[ITEM_CHAIN.to_string().as_str(), "2", ""],
            1,
        ),
        MaterialRow {
            global_item_limit: 10,
            ..material(KEEPSAKE, 100, false)
        },
        weapon_ore(ORE, "400"),
        weapon_ore(FINE_ORE, "2000"),
        weapon_ore(MYSTIC_ORE, "10000"),
        relic_exp(UNCTION, "2500"),
        material(TRANSMUTER, 1, false),
        material(ELIXIR, 99_999, false),
        material(DUST, 99_999, false),
        MaterialRow {
            destroy_rule: DestroyRule::ReturnMaterial,
            ..material(PROMOTE_ORE, 2000, false)
        },
        material(AWAKEN_MATERIAL, 9999, false),
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::AddWeaponSkin,
                use_param: vec![format!("{},{},990299", SWORD_SKIN.0, BOW_SKIN.0)],
            }],
            ..material(SKIN_ITEM, 1, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::UnlockAvatarTrace,
                use_param: vec![OTHER_TRACE.0.to_string()],
            }],
            ..material(TRACE_ITEM, 1000, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::UnlockPhotographPose,
                use_param: vec![POSE_FETTER.to_string()],
            }],
            ..material(POSE_ITEM, 1, true)
        },
        material(SINGLE, 1, false),
        material(ON_GAIN, 1, true),
        MaterialRow {
            material_type: MaterialType::MusicGameBookTheme,
            item_use: vec![ItemUse {
                use_op: ItemUseOp::MusicGameBookUnlockTheme,
                use_param: vec!["1".to_owned()],
            }],
            ..material(BOOK_THEME, 1, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::UnlockProfileFrame,
                use_param: vec!["100011".to_owned()],
            }],
            ..material(FRAME_ITEM, 1, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::GainNameCard,
                use_param: Vec::new(),
            }],
            is_force_get_hint: true,
            ..material(NAME_CARD_ITEM, 1000, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::UnlockProfilePicture,
                use_param: vec![ITEM_PICTURE.0.to_string()],
            }],
            ..material(PICTURE_ITEM, 1000, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::AddRegionalPlayVar,
                use_param: vec!["LightStoneEnergy".to_owned(), "1".to_owned()],
            }],
            ..material(LIGHT_STONE_ENERGY, 9999, true)
        },
        MaterialRow {
            item_use: vec![
                ItemUse {
                    use_op: ItemUseOp::AddRegionalPlayVar,
                    use_param: vec!["MichiaeMatsuriCrystalEnergy".to_owned(), "50".to_owned()],
                },
                ItemUse {
                    use_op: ItemUseOp::OpenRandomChest,
                    use_param: vec![SOURCED_DROP.0.to_string()],
                },
            ],
            ..material(GAIN_CHEST, 9999, true)
        },
        MaterialRow {
            use_target: ItemUseTarget::CurTeam,
            item_use: vec![ItemUse {
                use_op: ItemUseOp::AddServerBuff,
                use_param: vec!["500101".to_owned(), "25".to_owned()],
            }],
            ..material(SCARLET_QUARTZ, 1000, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::AddItem,
                use_param: vec![ORE.to_string(), "3".to_owned()],
            }],
            ..material(ORE_POUCH, 2000, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::AddPhlogiston,
                use_param: vec!["20".to_owned()],
            }],
            ..material(PHLOGISTON, 1000, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::OpenRandomChest,
                use_param: vec![CYCLE_DROP.0.to_string()],
            }],
            ..material(CYCLE_CHEST, 9999, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::OpenRandomChest,
                use_param: vec!["9100099".to_owned()],
            }],
            ..material(DROPLESS_CHEST, 9999, true)
        },
        card(OTHER_CARD, ""),
        card(LEVEL_5_CARD, "5"),
        material(GEM, 2000, false),
        material(CONSTELLATION, 2000, false),
        material(STELLA, 2000, false),
        exp_book(WANDERERS_ADVICE, "1000"),
        exp_book(HEROS_WIT, "20000"),
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::GainCostume,
                use_param: vec![OTHER_COSTUME.0.to_string()],
            }],
            ..material(COSTUME_ITEM, 1, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::GainFlycloak,
                use_param: vec![STARLIT.0.to_string()],
            }],
            ..material(STARLIT_ITEM, 1, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::GainAvatarTalentMaterial,
                use_param: vec![OTHER_AVATAR.0.to_string()],
            }],
            ..material(TALENT_MATERIAL_ITEM, 1000, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::UnlockCodex,
                use_param: vec!["50001001".to_owned()],
            }],
            ..material(BOOK, 5, true)
        },
        MaterialRow {
            item_use: vec![ItemUse {
                use_op: ItemUseOp::GainGcgCard,
                use_param: vec!["2201".to_owned()],
            }],
            ..material(GCG_CARD, 1, true)
        },
        material(EXPIRING, 2000, false),
        material(WEEKLY, 2000, false),
        material(DATED, 2000, false),
        MaterialRow {
            material_type: MaterialType::HomeSeed,
            ..material(EXPIRING_SEED, 2000, false)
        },
    ]
}

fn material_delete_rows() -> Vec<MaterialDeleteRow> {
    let row = |item_id, rule, returns: &[(ItemId, f32)]| MaterialDeleteRow {
        item_id,
        rule,
        returns: returns.to_vec(),
        round: RoundType::Floor,
    };
    let count_down = ExpireRule::CountDown { secs: 60 };
    let weekly = ExpireRule::DelayWeekCountDown { weeks: 1, secs: 3600 };

    vec![
        row(EXPIRING, count_down, &[(ItemId(202), 1.5), (ORE, 0.1)]),
        row(WEEKLY, weekly, &[]),
        row(DATED, ExpireRule::DateTime { at: DATED_AT }, &[]),
        row(EXPIRING_SEED, count_down, &[]),
    ]
}

/// `OTHER_AVATAR`'s default outfit and costume, and Aether's costume owned from login.
fn costume_rows() -> Vec<AvatarCostumeRow> {
    let costume = |id: CostumeId, character_id, item_id, is_default| AvatarCostumeRow {
        skin_id: id.0,
        character_id,
        item_id,
        is_default,
        is_default_unlock: false,
    };
    let aether = AvatarCostumeRow {
        is_default_unlock: true,
        ..costume(AETHER_COSTUME, AETHER, ItemId(900_307), false)
    };

    vec![
        costume(OTHER_DEFAULT_COSTUME, OTHER_AVATAR, ItemId(0), true),
        costume(OTHER_COSTUME, OTHER_AVATAR, COSTUME_ITEM, false),
        aether,
    ]
}

fn extra_prop_row() -> AvatarExtraPropRow {
    AvatarExtraPropRow {
        id: EXTRA_PROP,
        extra_props: vec![ExtraProp { prop_type: FightProp::BaseAttack, prop_value: 3.0 }],
        max_count: 2,
    }
}

fn lumine_replace_costume() -> AvatarReplaceCostumeRow {
    AvatarReplaceCostumeRow {
        avatar_id: LUMINE,
        replace_costume_id: LUMINE_REPLACE_COSTUME.0,
    }
}

/// Made up: `OTHER_AVATAR`'s skill order on depot 9901, its sands and weapons plain and for 7.
fn recommendation() -> GameplayRecommendationRow {
    let share = |main_prop_id, permillage| MainPropShare { main_prop_id, permillage };
    let sands =
        |element_type, main_props| RecommendedMainProps { element_type, equip_type: 4, main_props };
    let weapon = |element_type, use_weapon_id, weapon_tier| RecommendedWeapon {
        element_type,
        use_weapon_id,
        weapon_tier,
    };

    GameplayRecommendationRow {
        avatar_id: OTHER_AVATAR,
        skills: vec![RecommendedSkills { skill_depot_id: 9901, skill_id_list: vec![3, 1, 2] }],
        reliquaries: vec![sands(0, vec![share(10004, 700), share(10007, 300)])],
        element_reliquaries: vec![sands(7, vec![share(10007, 1000)])],
        weapons: vec![
            weapon(0, 11509, 3),
            weapon(7, 11401, 2),
            weapon(0, 11301, 1),
        ],
    }
}

fn psn_rules() -> Vec<ExclusiveRuleRow> {
    let rule = |id, rule_type, object_id| ExclusiveRuleRow {
        id,
        exclusive_platform: ExclusivePlatform::Psn,
        rule_type,
        object_id,
    };
    vec![
        rule(1001, ExclusiveRuleType::WeaponAffix, PSN_SWORD.0),
        rule(2001, ExclusiveRuleType::Flycloak, PSN_GLIDER.0),
    ]
}

/// The 7.2 default glider, the Starlit one and the PlayStation one.
fn flycloak_rows() -> Vec<AvatarFlycloakRow> {
    [140_001, STARLIT.0, PSN_GLIDER.0]
        .into_iter()
        .map(|flycloak_id| AvatarFlycloakRow { flycloak_id })
        .collect()
}

fn fetter_level_rows() -> Vec<FetterLevelRow> {
    (1..=10)
        .zip(FETTER_EXP_7_2)
        .map(|(fetter_level, need_exp)| FetterLevelRow { fetter_level, need_exp })
        .collect()
}

fn fetter_card_rows() -> Vec<FetterCardRow> {
    vec![FetterCardRow {
        avatar_id: OTHER_AVATAR,
        fetter_level: 10,
        reward_id: FETTER_REWARD,
    }]
}

fn fetter_rows() -> Vec<FetterRow> {
    let cond = |cond_type, param_list: Vec<u32>| FetterCond { cond_type, param_list };
    let fetter = |fetter_id, open_conds, finish_conds| FetterRow {
        fetter_id,
        avatar_id: OTHER_AVATAR,
        open_conds,
        finish_conds,
    };

    vec![
        fetter(OPEN_FETTER, vec![], vec![]),
        fetter(
            LEVEL_2_FETTER,
            vec![
                cond(FetterCondType::AvatarLevel, vec![1]),
                cond(FetterCondType::FetterLevel, vec![2]),
            ],
            vec![],
        ),
        fetter(
            UNFINISHED_FETTER,
            vec![],
            vec![
                cond(FetterCondType::AvatarLevel, vec![1]),
                cond(FetterCondType::NotOpen, vec![]),
            ],
        ),
        fetter(
            QUEST_FETTER,
            vec![cond(FetterCondType::FinishQuest, vec![FETTER_QUEST])],
            vec![],
        ),
        fetter(
            POINT_FETTER,
            vec![cond(FetterCondType::UnlockTransPoint, vec![3, 10])],
            vec![],
        ),
        fetter(
            PROMOTE_FETTER,
            vec![cond(FetterCondType::AvatarPromoteLevel, vec![1])],
            vec![],
        ),
        fetter(
            POSE_FETTER,
            vec![cond(
                FetterCondType::UnlockPhotographPose,
                vec![POSE_FETTER],
            )],
            vec![],
        ),
        fetter(
            BIRTHDAY_FETTER,
            vec![cond(FetterCondType::PlayerBirthday, vec![])],
            vec![],
        ),
    ]
}

fn expedition_rows() -> Vec<ExpeditionRow> {
    let reward = |htime| ExpeditionTimeReward { htime, reward_drop_id: LOOT_CHEST_DROP };
    let level = ExpeditionOpenCond {
        cond_type: ExpeditionOpenCondType::Level,
        para: 14,
        para2: 0,
    };

    let waypoint = ExpeditionOpenCond {
        cond_type: ExpeditionOpenCondType::Point,
        para: 10,
        para2: 3,
    };

    let expedition = |id, open_condition_vec| ExpeditionRow {
        id,
        city_id: 1,
        open_condition_vec,
        time_reward_vec: vec![reward(4), reward(8)],
    };

    vec![
        expedition(EXPEDITION, vec![level, ExpeditionOpenCond::default()]),
        expedition(WAYPOINT_EXPEDITION, vec![level, waypoint]),
    ]
}

fn rename_rows() -> Vec<AvatarRenameRow> {
    let item_rename = AvatarRenameRow {
        id: ITEM_RENAME,
        related_avatar_id: OTHER_AVATAR,
        rename_item_id: ORE,
        rename_pre_quest_id: QuestId(RENAME_PRE_QUEST),
        audit_fail_mail_id: AUDIT_FAIL_MAIL,
        reset_mail_id: RESET_MAIL,
        ip_reset_mail_id: IP_RESET_MAIL,
        ..Default::default()
    };
    let quest_only = AvatarRenameRow {
        id: QUEST_ONLY_RENAME,
        related_avatar_id: LUMINE,
        rename_pre_quest_id: QuestId(RENAME_PRE_QUEST),
        ..Default::default()
    };
    let unseeded = AvatarRenameRow {
        id: UNSEEDED_RENAME,
        related_avatar_id: UNARMED_AVATAR,
        rename_item_id: ORE,
        rename_pre_quest_id: QuestId(RENAME_PRE_QUEST),
        ..Default::default()
    };

    vec![item_rename, quest_only, unseeded]
}

fn inappropriate_name_rows() -> Vec<AvatarInappropriateNameRow> {
    vec![AvatarInappropriateNameRow {
        id: 1,
        rename_ids: vec![ITEM_RENAME, UNSEEDED_RENAME],
        names: vec![INAPPROPRIATE_NAME.to_owned()],
    }]
}

fn avatar_level_rows() -> Vec<AvatarLevelRow> {
    (1..=20)
        .zip(AVATAR_EXP_7_2)
        .map(|(level, exp)| AvatarLevelRow { level, exp })
        .collect()
}

/// Promote 0 caps at 20.
///
/// Promote 1, the top row, costs a gem and 20000 Mora at rank 15.
fn promote_rows() -> Vec<AvatarPromoteRow> {
    let first = AvatarPromoteRow {
        avatar_promote_id: 12,
        unlock_max_level: 20,
        ..Default::default()
    };
    let second = AvatarPromoteRow {
        avatar_promote_id: 12,
        promote_level: 1,
        cost_items: vec![ItemCount { item: GEM, count: 1 }],
        scoin_cost: 20000,
        unlock_max_level: 40,
        required_player_level: 15,
        ..Default::default()
    };

    vec![first, second]
}

/// Made up like 7.2's 90 to 95 and 95 to 100.
///
/// The 35 row is below the cap of 40, so refused.
fn extra_level_rows() -> Vec<AvatarExtraLevelRow> {
    let step = |from_level, count| AvatarExtraLevelRow {
        from_level,
        to_level: from_level + 5,
        cost_items: vec![ItemCount { item: STELLA, count }],
    };
    vec![step(35, 1), step(40, 1), step(45, 2)]
}

/// Made up: every curve is worth its level, so a level up shows in the base props.
fn avatar_curve_rows() -> Vec<AvatarCurveRow> {
    let curve = |level: u32, grow_curve: &str| CurveInfo {
        grow_curve: grow_curve.to_owned(),
        value: level as f32,
    };
    (1..=50)
        .map(|level| AvatarCurveRow {
            level,
            curve_infos: vec![
                curve(level, "GROW_CURVE_HP_S4"),
                curve(level, "GROW_CURVE_ATTACK_S4"),
            ],
        })
        .collect()
}

fn avatar_rows() -> Vec<AvatarRow> {
    let grow = |prop_type, grow_curve: &str| PropGrowCurve {
        prop_type,
        grow_curve: grow_curve.to_owned(),
    };

    let avatar = |id: AvatarId, depot: u32| AvatarRow {
        id,
        skill_depot_id: SkillDepotId(depot),
        initial_weapon: DULL_BLADE,
        hp_base: TRAVELER_HP,
        attack_base: 17.808,
        defense_base: 57.225,
        critical: 0.05,
        critical_hurt: 0.5,
        quality_type: QualityType::Orange,
        weapon_type: WeaponType::SwordOneHand,
        prop_grow_curves: vec![
            grow(FightProp::BaseHp, "GROW_CURVE_HP_S4"),
            grow(FightProp::BaseAttack, "GROW_CURVE_ATTACK_S4"),
            grow(FightProp::BaseDefense, "GROW_CURVE_HP_S4"),
        ],
        avatar_promote_id: 12,
        ..Default::default()
    };

    let unarmed = AvatarRow {
        initial_weapon: ItemId(42),
        ..avatar(UNARMED_AVATAR, 9003)
    };

    let aether = AvatarRow {
        cand_skill_depot_ids: vec![SkillDepotId(9001), AETHER_WIND_DEPOT],
        ..avatar(AETHER, 9001)
    };

    let other = AvatarRow {
        avatar_identity_type: AvatarIdentityType::Normal,
        avatar_promote_reward_level_list: vec![1],
        avatar_promote_reward_id_list: vec![PROMOTE_REWARD],
        ..avatar(OTHER_AVATAR, 9003)
    };

    let cand_depots = AvatarRow {
        avatar_identity_type: AvatarIdentityType::Normal,
        cand_skill_depot_ids: vec![SkillDepotId(9001), AETHER_WIND_DEPOT],
        ..avatar(CAND_DEPOT_AVATAR, 9001)
    };

    let shooter = |id| AvatarRow { initial_weapon: CROSSBOW, ..avatar(id, 9003) };

    vec![
        aether,
        avatar(LUMINE, 9002),
        other,
        unarmed,
        cand_depots,
        shooter(SHOOTER),
        shooter(SHOOTER_TWIN),
    ]
}

/// Travelers' depots are shaped like 7.2's 501.
///
/// Lumine's names a group the pack lacks, as 702.
fn depot_rows() -> Vec<AvatarSkillDepotRow> {
    let traveler = |id: u32, skill: u32, group: &str| AvatarSkillDepotRow {
        id: SkillDepotId(id),
        skills: vec![SkillId(skill), SkillId(0), SkillId(0), SkillId(0)],
        skill_depot_ability_group: group.to_owned(),
        ..Default::default()
    };

    let open = |proud_skill_group_id, need_avatar_promote_level| InherentProudSkillOpen {
        proud_skill_group_id,
        need_avatar_promote_level,
    };

    let special_open = || SpecialProudSkillOpen {
        proud_skill_group_id: 9035,
        quest_ids: vec![SPECIAL_PROUD_QUEST],
    };

    let other = AvatarSkillDepotRow {
        id: SkillDepotId(9003),
        skills: vec![SkillId(90031), SkillId(90032), SkillId(0), SkillId(0)],
        sub_skills: vec![SkillId(90034)],
        energy_skill: SkillId(90033),
        talents: vec![TALENTS[0], TALENTS[1], TALENTS[2], 0, 0, 0],
        inherent_proud_skill_opens: vec![open(9031, 0), open(9032, 1)],
        special_proud_skill_opens: vec![special_open()],
        ..Default::default()
    };

    let wind = AvatarSkillDepotRow {
        energy_skill: SkillId(90041),
        special_proud_skill_opens: vec![special_open()],
        ..traveler(AETHER_WIND_DEPOT.0, 90011, "Test_AbilityGroup_Boy_Wind")
    };

    vec![
        traveler(9001, 90011, "Test_AbilityGroup_Boy_Common"),
        traveler(9002, 90021, "Test_AbilityGroup_Girl_Fire"),
        other,
        wind,
    ]
}

fn ability_groups() -> AbilityGroupTable {
    let group = |names: &[&str]| AbilityGroup {
        target_type: "ABILITY_GROUP_TARGET_AVATAR".to_owned(),
        target_abilities: names
            .iter()
            .map(|name| EntityAbility {
                ability_name: (*name).to_owned(),
                ..EntityAbility::default()
            })
            .collect(),
    };
    let file = [
        (
            "Test_AbilityGroup_Boy_Common".to_owned(),
            group(&[AETHER_DEPOT_ABILITY]),
        ),
        (
            "Test_AbilityGroup_Boy_Wind".to_owned(),
            group(&AETHER_WIND_ABILITIES),
        ),
    ];

    AbilityGroupTable::from_files(vec![file.into_iter().collect()])
}

fn skill_rows() -> Vec<AvatarSkillRow> {
    let skill = |id: u32, proud_skill_group_id| AvatarSkillRow {
        id: SkillId(id),
        proud_skill_group_id,
        ..Default::default()
    };
    let energy = AvatarSkillRow {
        cost_elem_type: ElementType::Wind,
        cost_elem_val: 60.0,
        need_store: true,
        ..skill(90033, 9039)
    };

    vec![
        skill(90011, 9011),
        skill(90021, 9021),
        skill(90031, 9301),
        AvatarSkillRow {
            max_charge_num: 1,
            need_store: true,
            ..skill(90032, 9302)
        },
        energy,
        skill(90034, 0),
        AvatarSkillRow {
            cost_elem_type: ElementType::Wind,
            cost_elem_val: 60.0,
            ..skill(90041, 0)
        },
    ]
}

fn proud_rows() -> Vec<ProudSkillRow> {
    let proud = |proud_skill_id, proud_skill_group_id, level| ProudSkillRow {
        proud_skill_id,
        proud_skill_group_id,
        level,
        ..Default::default()
    };
    vec![
        ProudSkillRow {
            open_config: PASSIVE_ABILITY.to_owned(),
            param_list: vec![2.0],
            life_effect_type: "PROUD_EFFECT_EXPEDITION_SHORTEN_TIME".to_owned(),
            life_effect_params: vec!["1".to_owned(), "0.25".to_owned()],
            ..proud(903_101, 9031, 1)
        },
        proud(903_102, 9031, 2),
        ProudSkillRow {
            open_config: PROMOTE_PASSIVE_ABILITY.to_owned(),
            life_effect_type: "PROUD_EFFECT_EXPEDITION_EXTRA_OUTPUT".to_owned(),
            life_effect_params: ["1", "4", "10000", "0.25"].map(str::to_owned).to_vec(),
            ..proud(903_201, 9032, 1)
        },
        ProudSkillRow {
            open_config: TEAM_PASSIVE_ABILITY.to_owned(),
            proud_skill_type: 2,
            effective_for_team: true,
            ..proud(903_301, 9033, 1)
        },
        ProudSkillRow { proud_skill_type: 5, ..proud(903_501, 9035, 1) },
        proud(930_101, 9301, 1),
        ProudSkillRow {
            coin_cost: 125,
            cost_items: vec![ItemCount { item: GEM, count: 1 }],
            open_config: SKILL_LEVEL_ABILITY.to_owned(),
            param_list: vec![1.5],
            ..proud(930_102, 9301, 2)
        },
        ProudSkillRow {
            open_config: OTHER_SKILL_LEVEL_ABILITY.to_owned(),
            ..proud(990_102, 9021, 2)
        },
        ProudSkillRow { break_level: 1, ..proud(930_103, 9301, 3) },
        ProudSkillRow {
            life_effect_type: "PROUD_EFFECT_WEAPON_PROMOTE_REDUCE_SCOIN".to_owned(),
            life_effect_params: vec!["1,13".to_owned(), "0.5".to_owned()],
            ..proud(HALF_PROMOTE_MORA, 5225, 1)
        },
    ]
}

fn talent_rows() -> Vec<AvatarTalentRow> {
    let talent = |talent_id, prev_talent, open_config: &str| AvatarTalentRow {
        talent_id,
        main_cost_item_id: CONSTELLATION,
        main_cost_item_count: 1,
        prev_talent,
        open_config: open_config.to_owned(),
        ..Default::default()
    };
    let first = AvatarTalentRow {
        add_props: vec![AddProp {
            prop_type: FightProp::ChargeEfficiency,
            value: 0.16,
        }],
        param_list: vec![0.5],
        ..talent(TALENTS[0], 0, TALENT_ABILITY)
    };

    vec![
        first,
        talent(TALENTS[1], TALENTS[0], "Other_Constellation_2"),
        talent(TALENTS[2], TALENTS[1], "Other_Constellation_3"),
    ]
}

fn trace_effect_rows() -> Vec<AvatarTraceEffectRow> {
    let trace = |trace: TraceEffectId, avatar_id| AvatarTraceEffectRow {
        item_id: ItemId(trace.0),
        avatar_id,
    };
    vec![
        trace(OTHER_TRACE, OTHER_AVATAR),
        trace(AETHER_TRACE, AETHER),
    ]
}

fn weapon_skin_rows() -> Vec<AvatarWeaponSkinRow> {
    let skin = |skin: WeaponSkinId, item_id, weapon_type| AvatarWeaponSkinRow {
        weapon_skin_id: skin.0,
        item_id: ItemId(item_id),
        weapon_type,
    };
    vec![
        skin(SWORD_SKIN, 900_311, WeaponType::SwordOneHand),
        skin(BOW_SKIN, 900_315, WeaponType::Bow),
    ]
}

fn open_configs() -> OpenConfigTable {
    let extra = |talent_index| {
        vec![TalentMixin::AddTalentExtraLevel {
            talent_type: TalentType::AvatarSkill,
            talent_index,
            extra_level: 3,
        }]
    };

    let add =
        |ability_name: &str| TalentMixin::AddAbility { ability_name: ability_name.to_owned() };
    let mut third = extra(9);
    third.push(TalentMixin::ModifySkillPoint { skill_id: SkillId(90032), point_delta: 1 });
    let file = [
        (
            TALENT_ABILITY.to_owned(),
            vec![TalentMixin::Other, add(TALENT_ABILITY)],
        ),
        ("Other_Constellation_2".to_owned(), extra(2)),
        ("Other_Constellation_3".to_owned(), third),
        (PASSIVE_ABILITY.to_owned(), vec![add(PASSIVE_ABILITY)]),
        (
            PROMOTE_PASSIVE_ABILITY.to_owned(),
            vec![add(PROMOTE_PASSIVE_ABILITY)],
        ),
        (
            TEAM_PASSIVE_ABILITY.to_owned(),
            vec![
                add(TEAM_PASSIVE_ABILITY),
                TalentMixin::AddTalentExtraLevel {
                    talent_type: TalentType::AvatarSkill,
                    talent_index: 1,
                    extra_level: 1,
                },
            ],
        ),
        (
            SKILL_LEVEL_ABILITY.to_owned(),
            vec![add(SKILL_LEVEL_ABILITY)],
        ),
        (
            OTHER_SKILL_LEVEL_ABILITY.to_owned(),
            vec![add(OTHER_SKILL_LEVEL_ABILITY)],
        ),
        (AQUILA_AFFIX.to_owned(), vec![add(AQUILA_AFFIX)]),
        (SET_BONUS_2.to_owned(), vec![add(SET_BONUS_2)]),
        (SET_BONUS_4.to_owned(), vec![add(SET_BONUS_4)]),
        (ICE_GUN_ABILITY.to_owned(), vec![add(ICE_GUN_ABILITY)]),
        (
            ICE_MAGAZINE_ABILITY.to_owned(),
            vec![add(ICE_MAGAZINE_ABILITY)],
        ),
    ];

    OpenConfigTable::from_files(vec![file.into_iter().collect()])
}

fn curve_row(curves: &[&str]) -> AvatarCurveRow {
    AvatarCurveRow {
        level: 1,
        curve_infos: curves
            .iter()
            .map(|grow_curve| CurveInfo { grow_curve: (*grow_curve).to_owned(), value: 1.0 })
            .collect(),
    }
}

/// 7.2's Dull Blade, Aquila Favonia, Favonius Sword and Hunter's Bow at level 1.
pub(crate) fn weapon_tables() -> WeaponTables {
    let attack = |init_value, grow_curve: &str| WeaponProp {
        prop_type: FightProp::BaseAttack,
        init_value,
        grow_curve: grow_curve.to_owned(),
    };

    let dull_blade = WeaponRow {
        id: DULL_BLADE,
        weapon_type: WeaponType::SwordOneHand,
        gadget_id: GadgetId(50_011_101),
        rank_level: 1,
        weapon_base_exp: 600,
        weapon_promote_id: 11101,
        weapon_prop: vec![attack(23.245, "GROW_CURVE_ATTACK_101")],
        skill_affix: vec![0, 0],
        destroy_rule: DestroyRule::ReturnMaterial,
        destroy_return_material: vec![ORE],
        destroy_return_material_count: vec![1],
        ..Default::default()
    };

    let aquila = WeaponRow {
        id: AQUILA_FAVONIA,
        weapon_type: WeaponType::SwordOneHand,
        rank_level: 5,
        weapon_promote_id: 11501,
        weapon_prop: vec![attack(47.537, "GROW_CURVE_ATTACK_302")],
        skill_affix: vec![111_501, 0],
        awaken_costs: vec![2000, 4000, 8000, 16000],
        initial_lock_state: 1,
        ..Default::default()
    };

    let favonius = WeaponRow {
        id: FAVONIUS_SWORD,
        weapon_type: WeaponType::SwordOneHand,
        rank_level: 4,
        weapon_promote_id: 11401,
        skill_affix: vec![111_401, 0],
        initial_lock_state: 2,
        ..Default::default()
    };

    let psn_sword = WeaponRow {
        id: PSN_SWORD,
        weapon_type: WeaponType::SwordOneHand,
        rank_level: 4,
        weapon_promote_id: 11401,
        weapon_prop: vec![attack(23.245, "GROW_CURVE_ATTACK_101")],
        skill_affix: vec![111_501, 0],
        ..Default::default()
    };

    let bow = WeaponRow {
        id: HUNTERS_BOW,
        weapon_type: WeaponType::Bow,
        rank_level: 1,
        weapon_promote_id: 11101,
        destroy_rule: DestroyRule::ReturnMaterial,
        // 42 is in no table, so that return is unknown.
        destroy_return_material: vec![SINGLE, ItemId(42)],
        destroy_return_material_count: vec![2, 1],
        ..Default::default()
    };

    let unfeedable = WeaponRow {
        id: UNFEEDABLE_SWORD,
        weapon_type: WeaponType::SwordOneHand,
        rank_level: 4,
        weapon_base_exp: 400,
        weapon_promote_id: 11401,
        skill_affix: vec![111_413, 0],
        awaken_costs: vec![1000, 2000, 4000, 8000],
        awaken_material: AWAKEN_MATERIAL,
        enhance_rule: 1,
        ..Default::default()
    };

    let promote = |weapon_promote_id| WeaponPromoteRow {
        weapon_promote_id,
        unlock_max_level: 20,
        ..Default::default()
    };

    let aquila_first = WeaponPromoteRow {
        weapon_promote_id: 11501,
        promote_level: 1,
        cost_items: vec![ItemCount { item: PROMOTE_ORE, count: 5 }],
        coin_cost: 10000,
        unlock_max_level: 40,
        required_player_level: 15,
        ..Default::default()
    };

    let levels = (1..=40)
        .zip(WEAPON_EXP_5_STAR_7_2)
        .map(|(level, exp)| WeaponLevelRow { level, required_exps: vec![0, 0, 0, 0, exp] })
        .collect();
    // The shooter's row says crossbow, the weapon it is made with is a sword.
    let crossbow = WeaponRow {
        id: CROSSBOW,
        weapon_type: WeaponType::SwordOneHand,
        rank_level: 1,
        ..Default::default()
    };
    let weapons = vec![
        dull_blade, aquila, favonius, psn_sword, bow, unfeedable, crossbow,
    ];
    let ice_gun = TpsWeaponRow {
        id: ICE_GUN,
        gadget_id: GadgetId(50_016_001),
        skill_affix: vec![224_001],
        slot: 1,
        is_worn_on_gain: true,
    };
    let shooter_weapon = |id, slot, is_worn_on_gain| TpsWeaponRow {
        id,
        slot,
        is_worn_on_gain,
        ..TpsWeaponRow::default()
    };
    let guns = vec![
        ice_gun,
        shooter_weapon(ELECTRIC_GUN, 1, false),
        shooter_weapon(LAUNCHER, 1, true),
        shooter_weapon(FIRE_GRENADE, 2, true),
    ];
    let magazine = TpsAccessoryRow {
        id: ICE_MAGAZINE,
        weapon_id: ICE_GUN,
        unlock_material: ICE_MAGAZINE_ITEM,
        skill_affix: vec![224_012],
    };
    let ammunition =
        [(1001, 2000), (1002, 90)].map(|(id, max_count)| TpsAmmunitionRow { id, max_count });

    WeaponTables {
        weapons: Table::from_rows("weapons", weapons).unwrap(),
        curves: Table::from_rows(
            "weapon curves",
            vec![curve_row(&[
                "GROW_CURVE_ATTACK_101",
                "GROW_CURVE_ATTACK_302",
            ])],
        )
        .unwrap(),
        promotes: MultiTable::from_rows(
            "weapon promotes",
            vec![promote(11101), promote(11401), promote(11501), aquila_first],
        ),
        levels: Table::from_rows("weapon levels", levels).unwrap(),
        tps_weapons: Table::from_rows("shooter weapons", guns).unwrap(),
        tps_accessories: Table::from_rows("shooter accessories", vec![magazine]).unwrap(),
        tps_ammunition: Table::from_rows("shooter ammunition", ammunition.into()).unwrap(),
        snezhnaya_enhances: Table::default(),
    }
}

/// `exp` of levels 1 to 60 in the 7.2 `PlayerLevelExcelConfigData`.
pub(crate) const PLAYER_EXP_7_2: [u32; 60] = [
    375, 500, 625, 725, 850, 950, 1075, 1200, 1300, 1425, 1525, 1650, 1775, 1875, 2000, 2375, 2500,
    2625, 2775, 2825, 3425, 3725, 4000, 4300, 4575, 4875, 5150, 5450, 5725, 6025, 6300, 6600, 6900,
    7175, 7475, 7750, 8050, 8325, 8625, 10550, 11525, 12475, 13450, 14400, 15350, 16325, 17275,
    18250, 19200, 26400, 28800, 31200, 33600, 36000, 232350, 258950, 285750, 312825, 340125, 0,
];

// Not needless: these rows gain fields on other branches.
#[allow(clippy::needless_update)]
fn player_level_rows() -> Vec<PlayerLevelRow> {
    let reward_of = |level| match level {
        2 => LEVEL_2_REWARD,
        3 => OVER_CAP_REWARD,
        4 => MISSING_REWARD,
        5 => OVERFLOW_REWARD,
        _ => RewardId(0),
    };
    (1..=60)
        .zip(PLAYER_EXP_7_2)
        .map(|(level, exp)| PlayerLevelRow {
            level,
            exp,
            reward_id: reward_of(level),
            expedition_limit_add: u32::from(matches!(level, 26 | 31 | 36)),
            ..Default::default()
        })
        .collect()
}

fn reward_rows() -> Vec<RewardRow> {
    let line = |item, count| ItemCount { item, count };
    vec![
        RewardRow {
            reward_id: LEVEL_2_REWARD,
            reward_item_list: vec![line(ItemId(202), 10_000), line(FINE_ORE, 3)],
        },
        RewardRow {
            reward_id: OVER_CAP_REWARD,
            reward_item_list: vec![line(ItemId(106), 2_001)],
        },
        RewardRow {
            reward_id: OVERFLOW_REWARD,
            reward_item_list: vec![line(FINE_ORE, u32::MAX), line(FINE_ORE, 1)],
        },
        RewardRow {
            reward_id: PROMOTE_REWARD,
            reward_item_list: vec![line(ItemId(202), 1000)],
        },
        RewardRow {
            reward_id: FETTER_REWARD,
            reward_item_list: vec![line(NAME_CARD_ITEM, 1)],
        },
        RewardRow {
            reward_id: BIRTHDAY_REWARD,
            reward_item_list: vec![line(BIRTHDAY_REWARD_ITEM, 1)],
        },
        RewardRow {
            reward_id: ONCE_REWARD,
            reward_item_list: vec![line(ORE, 1)],
        },
        RewardRow {
            reward_id: SOURCED_REWARD,
            reward_item_list: vec![line(ORE, 1)],
        },
    ]
}

fn reward_control_rows() -> Vec<RewardControlRow> {
    vec![
        RewardControlRow {
            reward_id: ONCE_REWARD,
            count_limits: DropCountLimits { history: Some(1), ..DropCountLimits::default() },
            ..RewardControlRow::default()
        },
        RewardControlRow {
            reward_id: SOURCED_REWARD,
            source_type: SOURCED_DROP_LIMIT,
            ..RewardControlRow::default()
        },
    ]
}

fn mail_rows() -> Vec<MailRow> {
    let row = |id, reward_id| MailRow { id, reward_id, ..MailRow::default() };
    vec![
        row(ONCE_REWARD_MAIL, ONCE_REWARD),
        row(MISSING_REWARD_MAIL, MISSING_REWARD),
    ]
}

/// The 7.2 rows' dates.
///
/// The 2021 one names a reward the pack lacks, so it must not be picked.
fn birthday_mail_rows() -> Vec<BirthdayMailRow> {
    let row = |id, mail_id, reward_id, date| BirthdayMailRow {
        id,
        mail_id,
        reward_id,
        effective_date: LocalTime::parse(date).unwrap(),
    };
    vec![
        row(2, 35, MISSING_REWARD, "2021-09-28 03:59:59"),
        row(3, BIRTHDAY_MAIL, BIRTHDAY_REWARD, "2022-09-28 00:00:00"),
    ]
}

/// The 7.2 `PlayerLevelLockExcelConfigData`: world level, level cap, unlock level, main quest.
fn level_lock_rows() -> Vec<LevelLockRow> {
    [
        (0, 20, 0, 0),
        (1, 25, 20, 0),
        (2, 30, 0, 25001),
        (3, 35, 30, 0),
        (4, 40, 0, 25005),
        (5, 45, 40, 0),
        (6, 50, 0, 25009),
        (7, 55, 50, 25011),
        (8, 60, 55, 0),
        (9, 60, 58, 25015),
    ]
    .into_iter()
    .map(|(world_level, cap, unlock_level, quest)| LevelLockRow {
        world_level,
        player_level_upper_limit: cap,
        unlock_player_level: unlock_level,
        unlock_main_quest_id: MainQuestId(quest),
    })
    .collect()
}

/// 7.2 rows 1, 3, 7, 30, 31, 45 (shut here), 1002, 1404, 1600.
///
/// Made-up 9001, client-opened.
fn open_state_rows() -> Vec<OpenStateRow> {
    let cond = |cond_type, param| OpenStateCond { cond_type, param, param2: 0 };
    let reputation = OpenStateCond {
        cond_type: OpenStateCondType::CityReputationLevel,
        param: 1,
        param2: 2,
    };
    let row = |id, default_state, allow_client_open, cond| OpenStateRow {
        id,
        default_state,
        allow_client_open,
        cond,
    };

    vec![
        row(1, false, true, vec![]),
        row(3, true, false, vec![]),
        row(5, true, false, vec![]),
        row(6, true, false, vec![]),
        row(7, true, true, vec![]),
        row(10, true, false, vec![]),
        row(11, true, false, vec![]),
        row(
            30,
            false,
            false,
            vec![cond(OpenStateCondType::PlayerLevel, 2)],
        ),
        row(
            31,
            false,
            false,
            vec![cond(OpenStateCondType::Quest, 2010001)],
        ),
        row(
            1002,
            false,
            false,
            vec![
                cond(OpenStateCondType::PlayerLevel, 1),
                cond(OpenStateCondType::Quest, 31101),
            ],
        ),
        row(45, false, false, vec![]),
        row(
            39,
            false,
            false,
            vec![cond(OpenStateCondType::PlayerLevel, 14)],
        ),
        row(54, true, false, vec![]),
        row(1404, false, false, vec![reputation]),
        row(
            1600,
            false,
            false,
            vec![cond(OpenStateCondType::PlayerLevel, 45)],
        ),
        row(
            9001,
            false,
            true,
            vec![cond(OpenStateCondType::PlayerLevel, 2)],
        ),
    ]
}

/// The 7.2 adventure exp row: 10 Mora per point past the max.
fn exp_overflow_row() -> OverflowTransformRow {
    OverflowTransformRow {
        transform_id: ItemId(102),
        transform_base_count: 1,
        transform_results: vec![ItemCount { item: ItemId(202), count: 10 }],
    }
}

/// The 7.2 store limits, avatar upgrade Mora ratios and the rest of the rows below.
fn const_values() -> ConstValues {
    const_values_without("")
}

pub(crate) fn const_values_without(skipped: &str) -> ConstValues {
    let rows = const_rows()
        .into_iter()
        .filter(|row| row.name != skipped)
        .collect();
    ConstValues::from_rows("consts", rows).unwrap()
}

/// The shared const values plus `name`'s row.
pub(crate) fn const_values_and(name: &str, values: &[&str]) -> ConstValues {
    let mut rows = const_rows();
    rows.push(ConstValueRow {
        name: name.to_owned(),
        value: values.iter().map(|value| (*value).to_owned()).collect(),
    });

    ConstValues::from_rows("consts", rows).unwrap()
}

fn const_rows() -> Vec<ConstValueRow> {
    let row = |name: &str, values: &[&str]| ConstValueRow {
        name: name.to_owned(),
        value: values.iter().map(|value| (*value).to_owned()).collect(),
    };
    vec![
        row("CONST_VALUE_MATERIAL_ITEM_LIMIT", &["2600", "3000", "2400"]),
        row("CONST_VALUE_WEAPON_ITEM_LIMIT", &["2000", "2400"]),
        row("CONST_VALUE_RELIQUARY_ITEM_LIMIT", &["2700", "2900"]),
        row("CONST_VALUE_FURNITURE_ITEM_LIMIT", &["2600", "3000"]),
        row("CONST_VALUE_PACK_MAX_WEIGHT", &["30000"]),
        row(
            "CONST_VALUE_PRODUCT_PARAM",
            &[
                "2020-04-26 19:00:00",
                "10",
                "1",
                "320000",
                "1790118000",
                "1790118000",
            ],
        ),
        row(
            "CONST_VALUE_AVATAR_UPGRADE_COST_RATIO",
            &["0.2", "0.2", "0.2"],
        ),
        row(
            "CONST_VALUE_WEAPON_LEVELUP_COST",
            &["0.1", "0.1", "0.1", "0.1", "0.1"],
        ),
        row(
            "CONST_VALUE_RELIQUARY_LEVELUP_COST",
            &["1", "1", "1", "1", "1"],
        ),
        row("CONST_VALUE_FOOD_WEAPON_EXP_DISCOUNT_PARAM", &["0.8"]),
        row("CONST_VALUE_FOOD_RELIQUARY_EXP_DISCOUNT_PARAM", &["0.8"]),
        row("CONST_VALUE_RELIQUARY_TRANSFER_MATERIALS", &["105003"]),
        row(
            "CONST_VALUE_UPGRADE_WEAPON_RETURN_MATERIAL_ID",
            &["104013", "104012", "104011"],
        ),
        row("CONST_VALUE_ACTIVE_SKILL_MAX_LEVEL", &["10"]),
        row("CONST_VALUE_WORLD_LEVEL_FORMULA", &["-15", "15", "60"]),
        row(
            "CONST_VALUE_AVATAR_COMBAT_FORCE_PARAM",
            &["1,15,25,20000,10000,4000,40,14000,10000"],
        ),
        row(
            "CONST_VALUE_RARE_GROWTH_PARAM",
            &["5", "225", "104300", "7016", "6"],
        ),
        row("CONST_VALUE_EXPEDITION_INIT_LIMIT", &["2"]),
        row("CONST_VALUE_SKILL_CD_MIN_PRESERVE_TIME", &["5"]),
        row("CONST_VALUE_AVATAR_RENAME_AUTO_FAIL_HOUR", &["24"]),
        row(
            "CONST_VALUE_AVATAR_RENAME_COOL_DOWM",
            &["1", "1440", "3", "10080", "", ""],
        ),
        row(
            "CONST_VALUE_OUTPUT_CONTROL_SWITCH",
            &["1", "", "", "", "", ""],
        ),
        row("CONST_VALUE_PLAYER_PHLOGISTON_LIMIT", &["100"]),
        row("CONST_VALUE_TPS_AVATAR_CONFIG_ID_MALE", &["10000134"]),
        row("CONST_VALUE_TPS_AVATAR_CONFIG_ID_FEMALE", &["10000135"]),
        row("CONST_VALUE_INIT_TPS_WEAPON_ID", &["224001"]),
        row("CONST_VALUE_TPS_SLOT_WEAR_NUM_LIMIT", &["1:2;2:1", "1:1"]),
        row("CONST_VALUE_TPS_AVATAR_INIT_LEVEL", &["20"]),
    ]
}

/// A world with player-core's plugin, its rules at their 7.2 defaults, and one player.
pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A first login: an empty save restored, `Spawned` and `FirstLogin` run.
    pub fn spawned() -> Self {
        Self::restored(&SaveEnvelope::default(), NOW, true)
    }

    /// Settled, its packets dropped as the login's silent stage drops them.
    ///
    /// Its events stay logged.
    pub fn restored(envelope: &SaveEnvelope, now: UnixMillis, first_login: bool) -> Self {
        Self::restored_on(test_pack(), envelope, now, first_login)
    }

    /// `restored` on another pack, such as the real one.
    pub fn restored_on(
        data: ResourcePack,
        envelope: &SaveEnvelope,
        now: UnixMillis,
        first_login: bool,
    ) -> Self {
        let mut harness = Self::empty_on(data, now);
        harness.player = harness
            .registry
            .restore_player(&mut harness.world, UID, envelope, WorldRole::Owner)
            .unwrap();
        if first_login {
            harness.registry.run_player_hooks(
                &mut harness.world,
                PlayerPhase::FirstLogin,
                harness.player,
            );
        }

        harness.settle();
        harness.sent();

        harness
    }

    pub fn empty(now: UnixMillis) -> Self {
        Self::empty_on(test_pack(), now)
    }

    fn empty_on(data: ResourcePack, now: UnixMillis) -> Self {
        let mut registrar = Registrar::new();
        registrar.add(EVENT_LOG);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(data),
            now,
        };

        let parts = registry.new_world(&init, &|world| {
            world.insert_resource(ResinRules::default());
            world.insert_resource(NameLimits::default());
            world.insert_resource(StaminaRules::default());
            world.insert_resource(DefaultNameCard::default());
        });

        let mut world = parts.world;
        cond::register_cond(&mut world, CondKind::QuestFinished, quest_finished);
        cond::register_cond(&mut world, CondKind::MainQuestFinished, quest_finished);

        Self {
            registry,
            world,
            react: parts.react,
            player: Entity::PLACEHOLDER,
        }
    }

    /// Runs the `Login` hooks and settles, then drops what they sent.
    pub fn login(&mut self) {
        let player = self.player;
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Login, player);
        self.settle();
    }

    pub fn settle(&mut self) {
        let routes = self.registry.routes();
        let report = settle(
            &mut self.world,
            routes,
            &mut self.react,
            SettleLimits::default(),
        );
        assert!(report.tripped.is_none());
    }

    /// Everything sent since the last call, packets only.
    pub fn sent(&mut self) -> Vec<Packet> {
        self.world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| outbound.packet)
            .collect()
    }

    /// Every player event delivered by a settle so far.
    pub fn events(&self) -> Vec<PlayerEventKind> {
        self.world
            .get_resource::<EventLog>()
            .map(|log| log.0.clone())
            .unwrap_or_default()
    }

    /// Settles, then takes every `SubmitAudit` executed so far.
    pub fn submitted(&mut self) -> Vec<SubmitAudit> {
        self.settle();
        self.world
            .get_resource_mut::<Submitted>()
            .map(|mut log| std::mem::take(&mut log.0))
            .unwrap_or_default()
    }

    /// Settles, then takes every `SendOverflowMail` executed so far.
    pub fn mailed(&mut self) -> Vec<SendOverflowMail> {
        self.settle();
        self.world
            .get_resource_mut::<Mailed>()
            .map(|mut log| std::mem::take(&mut log.0))
            .unwrap_or_default()
    }

    /// Settles, then takes every `UseGainedItem` executed so far.
    pub fn used_on_world(&mut self) -> Vec<UseGainedItem> {
        self.settle();
        self.world
            .get_resource_mut::<UsedOnGain>()
            .map(|mut log| std::mem::take(&mut log.0))
            .unwrap_or_default()
    }

    /// Settles, then takes every `SendMail` executed so far.
    pub fn posted(&mut self) -> Vec<SendMail> {
        self.settle();
        self.world
            .get_resource_mut::<Posted>()
            .map(|mut log| std::mem::take(&mut log.0))
            .unwrap_or_default()
    }

    /// Settles, then takes every `SendKeyedMail` executed so far.
    pub fn keyed_posted(&mut self) -> Vec<SendKeyedMail> {
        self.settle();
        self.world
            .get_resource_mut::<KeyedPosted>()
            .map(|mut log| std::mem::take(&mut log.0))
            .unwrap_or_default()
    }

    /// Settles, then takes every `SubmitRenameAudit` executed so far.
    pub fn renames_submitted(&mut self) -> Vec<SubmitRenameAudit> {
        self.settle();
        self.world
            .get_resource_mut::<RenamesSubmitted>()
            .map(|mut log| std::mem::take(&mut log.0))
            .unwrap_or_default()
    }

    pub fn ctx(&self) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        }
    }

    /// Read as finished by the quest and main quest evaluators.
    ///
    /// Rechecks nothing.
    pub fn finish_quest(&mut self, id: u32) {
        let mut quests = self.world.get_resource_or_init::<FinishedQuests>();
        quests.0.insert(id);
    }

    pub fn set_now(&mut self, now: UnixMillis) {
        self.world.resource_mut::<WallClock>().set(now);
    }

    pub fn snapshot(&mut self) -> SaveEnvelope {
        self.registry
            .snapshot_player(&mut self.world, self.player)
            .unwrap()
            .envelope
    }
}
