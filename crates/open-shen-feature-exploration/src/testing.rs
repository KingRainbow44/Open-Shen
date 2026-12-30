//! Test-only `Harness`: one restored player over a hand-built city, its handbook and its enemies.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::avatar::{self, AddNotify, AvatarDepots, ProudSkillId};
use open_shen_player_core::basic::cond::{self, CondKey, CondKind, register_cond};
use open_shen_player_core::basic::open_state::{self, OpenStateId};
use open_shen_player_core::event::{PlayerEventKind, emit_player};
use open_shen_player_core::item;
use open_shen_player_core::item::ActionReason;
use open_shen_player_core::scene_progress;
use open_shen_player_quest::intent::SetSceneTag;
use open_shen_player_watcher::{WatcherId, WatcherKind};
use open_shen_proto::Packet;
use open_shen_proto::game::{
    ActionReasonType, LevelupCityReq, LevelupCityRsp, PlayerOfferingReq, PlayerOfferingRsp,
    TakeOfferingLevelRewardReq, TakeOfferingLevelRewardRsp,
};
use open_shen_proto::game::{
    TakeCityReputationExploreRewardReq, TakeCityReputationExploreRewardRsp,
    TakeCityReputationLevelRewardReq, TakeCityReputationLevelRewardRsp,
    TakeCityReputationParentQuestReq, TakeCityReputationParentQuestRsp, TakeInvestigationRewardReq,
    TakeInvestigationTargetRewardReq,
};
use open_shen_resources::{
    ActivityItemLimits, ActivityTables, AranaraCollectionRow, AranaraCollectionType, AvatarRow,
    AvatarTables, BlossomCampRow, BlossomChestRow, BlossomDrop, BlossomOpenRow, BlossomRefreshCond,
    BlossomRefreshCondType, BlossomRefreshRow, BlossomRefreshType, BlossomSectionOrderRow,
    CityLevelupAction, CityLevelupCost, CityLevelupRow, CityRow, CityTotalRewardRow, ConstValueRow,
    ConstValues, CountRange, DeathRegionLevelRow, DeathZoneConfig, DonationRow, DropEntry, DropRow,
    DropTables, EntranceCond, EntranceCondType, ExplorationTables, ExploreAreaTotalRow,
    GadgetChainRow, GadgetTables, GroupLinkRewardType, GroupLinksBundleRewardRow,
    GroupLinksBundleRow, HuntingClueGatherRow, HuntingClueMonsterRow, HuntingDifficulty,
    HuntingFinishType, HuntingGroupRow, HuntingMonsterRow, HuntingPointType, HuntingRefreshCond,
    HuntingRefreshCondType, HuntingRefreshRow, HuntingRegionRow, IceCreatureAreaRow,
    IceCreatureGadgetRow, IceCreatureMiscRow, IceCreatureRow, IceCreatureTables,
    IceCreatureUnlockRow, IntelligenceCondType, IntelligenceGoodsCond, IntelligenceGoodsRow,
    IntelligenceRules, InvestigationMonsterRow, InvestigationRow, InvestigationTargetRow,
    ItemLimitKey, ItemLimits, ItemTables, ItemUse, ItemUseOp, LogicType, MapMarkConditionType,
    MapMarkCreateCondition, MapMarkCreateType, MaterialRow, MichiaeAntiErosionRow,
    MichiaeErosionAreaRow, NatlanBountyBundleRow, NatlanBountyMonsterRow, NatlanBountyRegionRow,
    NewActivityRow, NewActivityType, NpcIntelligenceRow, OfferingAction, OfferingActionType,
    OfferingLevelRow, OfferingMaxLevelLimit, OfferingOpenStateRow, OfferingPariRow,
    OfferingVersionRow, OpenStateRow, OutputLimit, PlaySgvNames, ProudSkillRow, QuestTables,
    RefreshPolicyRow, RefreshType, RegionSearchCond, RegionSearchCondRow, RegionSearchCondType,
    RegionSearchRecycleType, RegionSearchRegionRow, RegionSearchRow, RegionalPlayConfig,
    RegionalPlayConfigs, RegionalPlayType, RegionalPlayVar, RegionalPlayVarType, ReputationCityRow,
    ReputationEntrance, ReputationEntranceRow, ReputationExploreRow, ReputationLevelRow,
    ReputationQuestRow, ReputationRequestRow, ResourcePack, ReviseLevelGrowRow, RewardRow,
    RoutineDetailRow, RoutineFinishContent, RoutineFinishType, RoutineType, RoutineTypeRow,
    ScenePoint, ScenePointKind, ScenePoints, SceneTables, SubQuestRow, Table, TransPointRewardRow,
    TribeEntranceRow, TribeExploreRow, TribeLevelRow, TribeQuestRow, TribeRow, TriggerConfig,
    TypeName, WatcherTables, WatcherTriggerType, WeaponRow, WeaponTables, WorldAreaAction,
    WorldAreaRow, WorldAreaType,
};
use open_shen_types::{
    AvatarId, DropId, GadgetId, GroupId, ItemCount, ItemId, ItemLimitType, ItemType, MainQuestId,
    MonsterId, PointId, QuestId, RewardId, SceneId, Uid, UnixMillis, Vec3,
};

use crate::events::groups::GroupRequest;
use crate::events::{
    AranaraStateChanged, BlossomProgressFinished, CityActionRequested, CityLevelChanged,
    DropBundleReward, GrantBlossomBagReward, GroupBundleFinished, HuntingAbilityGroup,
    HuntingSettled, IntelligenceChanged, NatlanBountyMonster, NotifyHuntingFinal,
    NotifyOfferingGroup, NotifyTransPointGroup, OfferingLevelChanged, RegionSearchAbilityGroup,
    RegionSearchFinished, ReputationRequestFinished, RoutineFinished,
};
use crate::ice_creature::IceMaterialChanged;
use crate::offering::{OfferingRecord, Offerings};
use crate::open_world::blossom::BlossomReads;
use crate::open_world::group_link::GroupLinkReads;
use crate::open_world::hunting::HuntingReads;
use crate::open_world::region_search::RegionSearchReads;
use crate::open_world::regional_play::{
    DARK_PRESSURE_MAX, DIRTY_WATER_PARAM, PlayStatus, RegionalPlayHooks, death_zone, michiae,
};
use crate::{
    city::{self, reputation},
    investigation, offering,
};

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC.
const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
/// 2026-11-19 04:00 UTC, the next `"04:00:00"` refresh time under the default daily rules.
pub(crate) const NEXT_REFRESH: UnixMillis = UnixMillis(NOW.0 + 16 * 3_600_000);
pub(crate) const DAY_SECS: u32 = 86_400;

/// Made up, as is every id below.
///
/// Its areas total 100 and 25 explore points.
pub(crate) const CITY: u32 = 1;
pub(crate) const AREA_1: u32 = 1;
pub(crate) const AREA_2: u32 = 2;
/// Mondstadt's open state id, which the city row names.
const CITY_OPEN_STATE: u32 = 800;
pub(crate) const HOME_OPEN_STATE: u32 = 1500;
/// `OPEN_ADVENTURE_MANUAL_CITY_MENGDE`.
///
/// As its 7.2 row, it is open by default and never stored.
const MANUAL_OPEN_STATE: u32 = 1101;

pub(crate) const GEM: ItemId = ItemId(9001);

/// Fishing talents in `CITY`: one extra always, two extra always, five extra never.
pub(crate) const FISH_TALENT: u32 = 501;
pub(crate) const FISH_TALENT_TWO: u32 = 502;
pub(crate) const FISH_TALENT_NEVER: u32 = 503;
pub(crate) const FISHER: AvatarId = AvatarId(10000021);
/// Each pays `OFFERING_GEMS` once `FISHER` scanned it.
pub(crate) const INTEL_NPCS: [u32; 3] = [670001, 670002, 670003];
pub(crate) const INTEL_PER_WEEK: u32 = 2;
/// Costs `INTEL_COST` of `FRUIT`.
pub(crate) const INTEL_PAID: u32 = 1;
pub(crate) const INTEL_COST: u32 = 5;
/// Free to who bought `INTEL_PAID` and holds `FISHER`.
pub(crate) const INTEL_FREE: u32 = 5;
const FISHER_WEAPON: ItemId = ItemId(11101);
/// Sorts before `GEM`, so a reward lists it first.
pub(crate) const CITY_EXP_ITEM: ItemId = ItemId(315);
pub(crate) const LEVEL_1_GEMS: u32 = 10;
pub(crate) const EXPLORE_GEMS: u32 = 20;
pub(crate) const TARGET_GEMS: u32 = 5;
pub(crate) const CHAPTER_GEMS: u32 = 50;

const LEVEL_REWARD: RewardId = RewardId(8101);
/// 150 city exp and `EXPLORE_GEMS`.
const EXPLORE_REWARD: RewardId = RewardId(8102);
const QUEST_REWARD: RewardId = RewardId(8103);
const TARGET_REWARD: RewardId = RewardId(8104);
const CHAPTER_REWARD: RewardId = RewardId(8105);

/// Needs 20% of the city explored.
pub(crate) const EXPLORE_20: u32 = 101;
pub(crate) const PARENT_QUEST: u32 = 391;

/// Open from the start, `CHAPTER_2` after its reward.
pub(crate) const CHAPTER_1: u32 = 1;
pub(crate) const CHAPTER_2: u32 = 2;
/// Opens at player level 20.
pub(crate) const CHAPTER_LEVEL: u32 = 3;
/// Opens with `HOME_OPEN_STATE`.
pub(crate) const CHAPTER_HOME: u32 = 4;
pub(crate) const TARGET_1: u32 = 1001;
pub(crate) const TARGET_2: u32 = 1002;
pub(crate) const TARGET_DISUSED: u32 = 1003;
/// In `CHAPTER_2`, which login leaves closed.
pub(crate) const TARGET_LOCKED: u32 = 2001;
/// In `CHAPTER_HOME`: the city at levels 2 and 3, as the handbook's statue targets.
pub(crate) const TARGET_CITY_2: u32 = 4001;
pub(crate) const TARGET_CITY_3: u32 = 4002;
/// In `CHAPTER_LEVEL`, with no `progress`: finished the moment its watcher is added.
pub(crate) const TARGET_ZERO: u32 = 3001;

/// The city's statue scene.
///
/// `AREA_1` and `AREA_2` are its level 1 areas.
pub(crate) const CITY_SCENE: u32 = 3;
pub(crate) const OCULUS: ItemId = ItemId(107001);
pub(crate) const CITY_LEVEL_2_GEMS: u32 = 7;
pub(crate) const LEVEL_2_STAMINA: u32 = 7;
pub(crate) const CITY_FORCE: u32 = 1;
pub(crate) const STATUE_GADGET: u32 = 70220012;
const CITY_LEVEL_REWARD: RewardId = RewardId(8106);

pub(crate) const FRUIT: ItemId = ItemId(107010);
/// Levels 1 to 4, capped at 3 by its versions.
///
/// Level 2 notifies `OFFERING_GROUP` and sets the chain.
pub(crate) const OFFERING_STEP: u32 = 1;
/// Continuous, levels 0 to 3 at one fruit each, no version rows.
///
/// Level 3 needs `AREA_1` at 50%.
pub(crate) const OFFERING_CONTINUOUS: u32 = 2;
/// Level 1 pays its reward at once.
///
/// Open to a host in a coop world.
pub(crate) const OFFERING_AUTO: u32 = 3;
pub(crate) const OFFERING_GROUP: u32 = 133008191;
/// Starts at 0, at most 5.
pub(crate) const OFFERING_CHAIN: u32 = 100003;
pub(crate) const OFFERING_GEMS: u32 = 3;
const OFFERING_REWARD: RewardId = RewardId(8107);
/// `OPEN_STATE_SNOW_MOUNTAIN_ELDER_TREE`, `OPEN_STATE_ORAIONOKAMI`, `OPEN_STATE_LUMEN_STONE`.
const OFFERING_OPEN_STATES: [u32; 3] = [1406, 2000, 2600];

/// Levels 0 to 2, each granting `WIDGET`.
///
/// Level 1 raises TPS stamina by 40, and level 2 sets `SHRINE_VAR` to 1.
pub(crate) const OFFERING_SHRINE: u32 = 4;
/// `OPEN_STATE_NORDKALAI_OFFERING_01`, the shrine's.
///
/// Opening it runs the row's actions.
pub(crate) const SHRINE_OPEN_STATE: u32 = 6004;
/// What the shrine's `SET_OPEN_STATE` opens.
pub(crate) const SHRINE_UI_STATE: u32 = 6013;
/// A waypoint of `CITY_SCENE`, the shrine row's scene.
pub(crate) const SHRINE_POINT: u32 = 1708;
/// A waypoint of `CITY_SCENE` whose unlock grants `WAYPOINT_GEMS`.
pub(crate) const REWARD_POINT: u32 = 1709;
pub(crate) const WAYPOINT_GEMS: u32 = 5;
const WAYPOINT_REWARD: RewardId = RewardId(8124);
/// What `REWARD_POINT`'s row tells of its unlock.
///
/// The row also unlocks `AREA_2`.
pub(crate) const WAYPOINT_GROUP: GroupId = GroupId(133003010);
/// A waypoint of `ROOM_SCENE`, unlocked as `"<point>,<scene>"`.
pub(crate) const ROOM_POINT: u32 = 2;
pub(crate) const ROOM_SCENE: u32 = 1159;
pub(crate) const SHRINE_TAG_OLD: u32 = 1647;
pub(crate) const SHRINE_TAG_NEW: u32 = 1648;
pub(crate) const SHRINE_GROUP: u32 = 133602047;
pub(crate) const SHRINE_CUTSCENE: u32 = 188;
pub(crate) const SHRINE_VAR: u32 = 7603901;
/// A stack-limit-1 widget.
pub(crate) const WIDGET: ItemId = ItemId(220123);

/// `OFFERING_STEP`'s pari groups, open at one got.
///
/// `OFFERING_AUTO`'s row pays no finish reward.
pub(crate) const PARI_GROUP: GroupId = GroupId(133316110);
pub(crate) const PARI_SECOND_GROUP: GroupId = GroupId(133316121);
pub(crate) const PARI_GADGET: GadgetId = GadgetId(70350496);

/// `CITY`'s wealth blossom, one camp moving after every claim.
pub(crate) const BLOSSOM_WEALTH: u32 = 1;
/// `CITY`'s exp blossom from `BLOSSOM_LOCKED_LEVEL`.
pub(crate) const BLOSSOM_LOCKED: u32 = 2;
pub(crate) const BLOSSOM_LOCKED_LEVEL: u32 = 40;
/// `CITY`'s exp blossom while activity `EVENT_ACTIVITY`'s cond `EVENT_COND` is met.
pub(crate) const BLOSSOM_EVENT: u32 = 3;
pub(crate) const EVENT_ACTIVITY: u32 = 2005;
pub(crate) const EVENT_COND: u32 = 2005011;
/// `CITY`'s exp blossom once any of its level 1 areas is unlocked.
pub(crate) const BLOSSOM_AREA: u32 = 4;
/// The wealth blossom's only initial camp, in section 1.
///
/// It moves to `CAMP_NEXT` in section 2.
pub(crate) const CAMP_FIRST: u32 = 101;
pub(crate) const CAMP_NEXT: u32 = 102;
/// Section 2's initial camp, for exp only.
pub(crate) const CAMP_SECOND: u32 = 103;
pub(crate) const CAMP_GROUP: GroupId = GroupId(133001101);
pub(crate) const CAMP_DECOR: GroupId = GroupId(133001102);
pub(crate) const NEXT_GROUP: GroupId = GroupId(133001103);
const SECOND_GROUP: GroupId = GroupId(133001104);
pub(crate) const CAMP_FINISH: u32 = 3;
pub(crate) const BLOSSOM_DROP_WL1: DropId = DropId(9101);
pub(crate) const BLOSSOM_PREVIEW: RewardId = RewardId(9200);
pub(crate) const BLOSSOM_RESIN: u32 = 20;
/// Grade at world level 0 of the wealth blossom's revise row.
pub(crate) const BLOSSOM_REVISE_LEVEL: u32 = 5;
/// Where the test reads place every group, in `CITY_SCENE`.
pub(crate) const BLOSSOM_POS: Vec3 = Vec3::new(1.0, 2.0, 3.0);

/// Group 1's board: one request of each npc is drawn, two at a time.
pub(crate) const NPC_1_REQUESTS: [u32; 2] = [11, 12];
pub(crate) const NPC_2_REQUESTS: [u32; 2] = [21, 22];
/// Its quest has no row in the pack.
pub(crate) const REQUEST_NO_QUEST: u32 = 31;
/// Level 4's group holds only this one.
pub(crate) const GROUP_2_REQUEST: u32 = 41;
/// City exp every request pays.
pub(crate) const REQUEST_EXP: u32 = 50;
const REQUEST_REWARD: RewardId = RewardId(8109);

/// A request's quest.
///
/// Its main quest takes the request's own id.
pub(crate) fn request_quest(request_id: u32) -> QuestId {
    QuestId(request_id * 100 + 1)
}

/// The bounty region's center, where the test avatar walks in.
pub(crate) const HUNT_CENTER: Vec3 = Vec3::new(100.0, 0.0, 100.0);
/// The first lies ahead of the avatar toward the final group, the second behind it.
pub(crate) const HUNT_CLUE_GROUPS: [GroupId; 2] = [GroupId(133002001), GroupId(133002002)];
pub(crate) const HUNT_FINAL_GROUP: GroupId = GroupId(133002003);
pub(crate) const HUNT_GEMS: u32 = 40;
/// A clue gather group outside the region's clue list, spawning gather group `HUNT_GATHERS`.
pub(crate) const HUNT_GATHER_GROUP: GroupId = GroupId(133002004);
/// An interact clue group, also outside the region's list.
pub(crate) const HUNT_INTERACT_GROUP: GroupId = GroupId(133002005);
/// The monster clue groups' `refIndex`: clue monster `HUNT_CLUE_MONSTER` and two others.
pub(crate) const HUNT_MONSTERS: u32 = 1001;
pub(crate) const HUNT_CLUE_MONSTER: u32 = 20001;
pub(crate) const HUNT_OTHER_MONSTERS: [u32; 2] = [20002, 20003];
pub(crate) const HUNT_GATHERS: u32 = 2001;
pub(crate) const HUNT_CLUE_GATHER: u32 = 30001;
pub(crate) const HUNT_GATHER_ID: u32 = 9130;
/// `CONST_VALUE_CITY_REPUTATION_PARAM` slot 3, the clue monster's affixes.
pub(crate) const HUNT_CLUE_AFFIX: u32 = 4043;
/// Every bounty row's.
pub(crate) const HUNT_BOUNTY_AFFIX: u32 = 4011;
pub(crate) const HUNT_BOUNTY_SUITES: [u32; 2] = [2, 3];
pub(crate) const HUNT_BOUNTY_POSE: u32 = 4;
pub(crate) const HUNT_BOUNTY_ROUTE: u32 = 321300027;
const HUNT_REWARD: RewardId = RewardId(8110);
/// Every bounty's.
pub(crate) const HUNT_ABILITY: &str = "AbilityGroup_Reputation_Hunting_BowVulnerable";
/// The medium bounty: `HUNTING_FINISH_TYPE_ALL`, with `HUNT_MONSTERS` beside it.
pub(crate) const HUNT_ALL_BOUNTY: u32 = 10002;
/// The hard bounty's time cond, `[from, to)` game hours.
pub(crate) const HUNT_HOURS: [u32; 2] = [6, 18];
const HUNT_TIMED_BOUNTY: u32 = 10003;
pub(crate) const HUNT_SAFE_CLUE_GROUP: GroupId = GroupId(133002006);
pub(crate) const HUNT_SAFE_FINAL_GROUP: GroupId = GroupId(133002007);

/// Its open state resolves to no id.
///
/// Its one area is `AREA_2`, and it tops out at level 2.
pub(crate) const TRIBE: u32 = 1;
/// Opens with `HOME_OPEN_STATE`, which the test player never has.
pub(crate) const TRIBE_CLOSED: u32 = 2;
pub(crate) const TRIBE_CITY: u32 = 6;
pub(crate) const TRIBE_EXP_ITEM: ItemId = ItemId(319);
/// Needs 20% of `AREA_2` and pays 50 tribe exp.
pub(crate) const TRIBE_EXPLORE_20: u32 = 201;
pub(crate) const TRIBE_PARENT_QUEST: u32 = 15000;
const TRIBE_EXPLORE_REWARD: RewardId = RewardId(8108);
/// `TRIBE_CITY`'s rewards for one and two tribes at max level, both paying `LEVEL_1_GEMS`.
pub(crate) const TOTAL_REWARD_ONE: u32 = 1;
pub(crate) const TOTAL_REWARD_TWO: u32 = 2;
/// A total reward of `CITY`, which has no tribes.
pub(crate) const TOTAL_REWARD_ELSEWHERE: u32 = 3;
/// `TRIBE_CITY`'s two bounty regions.
///
/// `TRIBE`'s hunter page needs tribe level 1.
pub(crate) const NATLAN_REGION: u32 = 101;
pub(crate) const NATLAN_REGION_2: u32 = 102;
pub(crate) const NATLAN_BUNDLE: u32 = 10001;
pub(crate) const NATLAN_BUNDLE_2: u32 = 10002;
pub(crate) const NATLAN_GROUP: GroupId = GroupId(133_503_164);
pub(crate) const NATLAN_GROUP_2: GroupId = GroupId(133_501_234);
pub(crate) const NATLAN_CENTER: Vec3 = Vec3::new(-2198.0, 250.0, 7735.0);
pub(crate) const NATLAN_MONSTER: MonsterId = MonsterId(21_020_801);
pub(crate) const NATLAN_BUNDLE_AFFIXES: [u32; 2] = [4072, 1115];
/// `NATLAN_BUNDLE`'s easy and hard rows.
///
/// It has no medium one.
pub(crate) const NATLAN_EASY: u32 = 1001;
pub(crate) const NATLAN_HARD: u32 = 1003;
pub(crate) const NATLAN_HARD_AFFIX: u32 = 1123;
pub(crate) const NATLAN_LIMIT_SECS: u32 = 600;
/// `NATLAN_HARD`'s level before its revise level, `BLOSSOM_REVISE_LEVEL` at world level 0.
pub(crate) const NATLAN_LEVEL: u32 = 1;
/// `TRIBE`'s hard bounty reward: tribe exp and gems.
pub(crate) const BOUNTY_HARD_EXP: u32 = 40;
pub(crate) const BOUNTY_HARD_GEMS: u32 = 3;
const BOUNTY_EASY_REWARD: RewardId = RewardId(8120);
const BOUNTY_MEDIUM_REWARD: RewardId = RewardId(8121);
const BOUNTY_HARD_REWARD: RewardId = RewardId(8122);
/// One win a week.
pub(crate) const BOUNTY_WEEKLY_CAP: u32 = 1;
/// `TRIBE_CITY`'s three donation rows, two drawn a week, each costing `DONATION_FRUIT`.
pub(crate) const DONATIONS: [u32; 3] = [1001, 1002, 1003];
pub(crate) const DONATIONS_PER_WEEK: u32 = 2;
/// A donation row of `CITY`, which has no tribes.
pub(crate) const DONATION_ELSEWHERE: u32 = 1101;
pub(crate) const DONATION_FRUIT: u32 = 5;
/// `TRIBE`'s donation reward: tribe exp and gems.
pub(crate) const DONATION_EXP: u32 = 60;
pub(crate) const DONATION_GEMS: u32 = 2;
const DONATION_REWARD: RewardId = RewardId(8123);

/// Locked behind `MONSTER_UNLOCK_QUEST`.
pub(crate) const MONSTER_LOCKED: u32 = 1;
pub(crate) const MONSTER_NEVER_MARKED: u32 = 2;
/// On the map from player level 20.
pub(crate) const MONSTER_LEVEL_20: u32 = 3;
pub(crate) const MONSTER_UNLOCK_QUEST: u32 = 392;

fn reward(reward_id: RewardId, lines: &[(ItemId, u32)]) -> RewardRow {
    let lines = lines.iter().map(|&(item, count)| ItemCount { item, count });
    RewardRow { reward_id, reward_item_list: lines.collect() }
}

/// Levels 1 to 3 draw two requests from group 1, and level 4 from group 2.
///
/// One may be accepted.
fn level(level: u32, next_level_exp: u32) -> ReputationLevelRow {
    ReputationLevelRow {
        city_id: CITY,
        level,
        next_level_exp,
        reward_id: LEVEL_REWARD,
        request_group_id: if level < 4 { 1 } else { 2 },
        request_num: 2,
        request_accept_num: 1,
    }
}

fn requests() -> Vec<ReputationRequestRow> {
    let request = |request_id, group_id, npc_id| ReputationRequestRow {
        request_id,
        group_id,
        npc_id,
        quest_id: request_quest(request_id),
        reward_id: REQUEST_REWARD,
        weight: 10,
    };
    let mut rows: Vec<_> = NPC_1_REQUESTS
        .iter()
        .map(|&id| request(id, 1, 1))
        .chain(NPC_2_REQUESTS.iter().map(|&id| request(id, 1, 2)))
        .collect();
    rows.push(request(REQUEST_NO_QUEST, 1, 3));
    rows.push(request(GROUP_2_REQUEST, 2, 4));

    rows
}

fn quest_tables() -> QuestTables {
    let sub = |request_id: u32| SubQuestRow {
        id: request_quest(request_id),
        main: MainQuestId(request_id),
        ..SubQuestRow::default()
    };
    let ids = NPC_1_REQUESTS.into_iter().chain(NPC_2_REQUESTS);
    let subs = ids.chain([GROUP_2_REQUEST]).map(sub).collect();

    QuestTables::new(
        Table::default(),
        Table::from_rows("subs", subs).unwrap(),
        Table::default(),
        Table::default(),
    )
}

fn entrance(
    entrance_id: ReputationEntrance,
    kind: EntranceCondType,
    param1: u32,
) -> ReputationEntranceRow {
    ReputationEntranceRow {
        city_id: CITY,
        entrance_id,
        cond_vec: vec![EntranceCond { kind, param1 }],
    }
}

fn chapter(id: u32, next: &[u32]) -> InvestigationRow {
    InvestigationRow {
        id,
        city_id: CITY,
        reward_id: CHAPTER_REWARD,
        next_investigation_id_list: next.to_vec(),
        ..InvestigationRow::default()
    }
}

/// A trigger no handler drives, so only `finish` moves it.
fn target(id: u32, investigation_id: u32) -> InvestigationTargetRow {
    InvestigationTargetRow {
        id,
        investigation_id,
        progress: 3,
        reward_id: TARGET_REWARD,
        trigger_config: TriggerConfig {
            trigger: TypeName::Known(
                WatcherTriggerType::ActivityChannellerSlabFinishAllOneoffDungeon,
            ),
            params: ["", "", "", "", ""].map(Box::from),
        },
        ..InvestigationTargetRow::default()
    }
}

fn city_target(id: u32, level: u32) -> InvestigationTargetRow {
    let level = level.to_string();
    InvestigationTargetRow {
        id,
        investigation_id: CHAPTER_HOME,
        progress: 1,
        reward_id: TARGET_REWARD,
        trigger_config: TriggerConfig {
            trigger: TypeName::Known(WatcherTriggerType::CityLevelUp),
            params: ["1", &level, "", "", ""].map(Box::from),
        },
        ..InvestigationTargetRow::default()
    }
}

fn city_level(level: u32, cost: u32, action_vec: Vec<CityLevelupAction>) -> CityLevelupRow {
    let consume_item = CityLevelupCost { item_id: OCULUS, item_num: cost };
    CityLevelupRow {
        city_id: CITY,
        level,
        scene_id: SceneId(CITY_SCENE),
        consume_item,
        action_vec,
        reward_id: CITY_LEVEL_REWARD,
    }
}

fn city_action(kind: WorldAreaAction, param1: u32) -> CityLevelupAction {
    CityLevelupAction {
        kind,
        param1_vec: vec![param1],
        param2_vec: Vec::new(),
    }
}

fn city_levels() -> Vec<CityLevelupRow> {
    let stamina = city_action(WorldAreaAction::ImproveStamina, LEVEL_2_STAMINA);
    let force = city_action(WorldAreaAction::UnlockForce, CITY_FORCE);
    let statue = CityLevelupAction {
        param2_vec: vec![70220011],
        ..city_action(WorldAreaAction::ActivateItem, STATUE_GADGET)
    };

    vec![
        city_level(1, 0, Vec::new()),
        city_level(2, 1, vec![stamina.clone(), force, statue]),
        city_level(3, 2, vec![stamina]),
        city_level(4, 4, Vec::new()),
    ]
}

fn offering_level(offering_id: u32, level: u32, cost: u32) -> OfferingLevelRow {
    let consume = ItemCount { item: FRUIT, count: cost };
    OfferingLevelRow {
        offering_id,
        level,
        consume_item_config_vec: (cost > 0).then_some(consume).into_iter().collect(),
        reward_id: OFFERING_REWARD,
        ..OfferingLevelRow::default()
    }
}

fn offering_open(offering_id: u32, open_state: &str) -> OfferingOpenStateRow {
    OfferingOpenStateRow {
        offering_id,
        open_state: open_state.into(),
        max_level_limit_type: OfferingMaxLevelLimit::Normal,
        ..OfferingOpenStateRow::default()
    }
}

fn offering_levels() -> Vec<OfferingLevelRow> {
    let notify = OfferingAction {
        action_type: OfferingActionType::NotifyGroup,
        param: OFFERING_GROUP.to_string(),
    };
    let chain = OfferingAction {
        action_type: OfferingActionType::SetGadgetChainLevel,
        param: format!("{OFFERING_CHAIN},2"),
    };
    let mut rows = vec![
        offering_level(OFFERING_STEP, 1, 0),
        OfferingLevelRow {
            action_vec: vec![notify, chain],
            ..offering_level(OFFERING_STEP, 2, 2)
        },
        offering_level(OFFERING_STEP, 3, 2),
        offering_level(OFFERING_STEP, 4, 2),
        offering_level(OFFERING_AUTO, 0, 0),
        OfferingLevelRow {
            is_auto_take_reward: true,
            ..offering_level(OFFERING_AUTO, 1, 1)
        },
    ];
    rows.extend((0..=2).map(|level| offering_level(OFFERING_CONTINUOUS, level, 1)));
    rows.push(OfferingLevelRow {
        explore_area_list: vec![AREA_1],
        explore_percent_list: vec![50],
        ..offering_level(OFFERING_CONTINUOUS, 3, 1)
    });
    rows.extend(shrine_levels());

    rows
}

fn offering_action(action_type: OfferingActionType, param: String) -> OfferingAction {
    OfferingAction { action_type, param }
}

fn shrine_levels() -> [OfferingLevelRow; 3] {
    let widget = || offering_action(OfferingActionType::GrantUniqueItem, WIDGET.0.to_string());
    let var = offering_action(
        OfferingActionType::SetQuestGlobalVar,
        format!("{SHRINE_VAR},1"),
    );
    let tps = offering_action(OfferingActionType::ImproveTpsStamina, "40".into());

    [
        offering_level(OFFERING_SHRINE, 0, 0),
        OfferingLevelRow {
            action_vec: vec![widget(), tps],
            ..offering_level(OFFERING_SHRINE, 1, 1)
        },
        OfferingLevelRow {
            action_vec: vec![var, widget()],
            ..offering_level(OFFERING_SHRINE, 2, 1)
        },
    ]
}

fn shrine_open() -> OfferingOpenStateRow {
    let action = offering_action;
    let actions = vec![
        action(
            OfferingActionType::SetOpenState,
            format!("{SHRINE_UI_STATE},1"),
        ),
        action(
            OfferingActionType::DelSceneTag,
            format!("{CITY_SCENE},{SHRINE_TAG_OLD}"),
        ),
        action(
            OfferingActionType::AddSceneTag,
            format!("{CITY_SCENE},{SHRINE_TAG_NEW}"),
        ),
        action(OfferingActionType::UnlockPoint, SHRINE_POINT.to_string()),
        action(
            OfferingActionType::RefreshGroupSuite,
            format!("{SHRINE_GROUP},2"),
        ),
        action(
            OfferingActionType::PlayCutscene,
            SHRINE_CUTSCENE.to_string(),
        ),
        action(
            OfferingActionType::UnlockPoint,
            format!("{ROOM_POINT},{ROOM_SCENE}"),
        ),
    ];

    OfferingOpenStateRow {
        scene_id: SceneId(CITY_SCENE),
        action_vec: actions,
        ..offering_open(OFFERING_SHRINE, "OPEN_STATE_NORDKALAI_OFFERING_01")
    }
}

fn offering_tables() -> (Vec<OfferingOpenStateRow>, Vec<OfferingVersionRow>) {
    let open_states = vec![
        OfferingOpenStateRow {
            item_limit: ItemLimitType::SNOW_MOUNTAIN_TREE_LEVEL,
            ..offering_open(OFFERING_STEP, "OPEN_STATE_SNOW_MOUNTAIN_ELDER_TREE")
        },
        OfferingOpenStateRow {
            is_continuous_level_up: true,
            ..offering_open(OFFERING_CONTINUOUS, "OPEN_STATE_ORAIONOKAMI")
        },
        OfferingOpenStateRow {
            is_allow_host_in_mp_mode: true,
            item_limit: ItemLimitType::LUMEN_STONE_LEVEL,
            ..offering_open(OFFERING_AUTO, "OPEN_STATE_LUMEN_STONE")
        },
        shrine_open(),
    ];
    let version =
        |id, level_limit| OfferingVersionRow { id, offering_id: OFFERING_STEP, level_limit };

    (open_states, vec![version(1, 2), version(2, 3)])
}

fn pari_rows() -> Vec<OfferingPariRow> {
    let step = OfferingPariRow {
        offering_id: OFFERING_STEP,
        finish_reward: OFFERING_REWARD,
        hint_gadget_id_list: vec![PARI_GADGET],
        hint_group_id_list: vec![PARI_GROUP, PARI_SECOND_GROUP],
        hint_position_offset: 50.0,
        hint_radius: 80.0,
        open_hint_gadget_limit: 1,
    };
    let auto = OfferingPariRow {
        offering_id: OFFERING_AUTO,
        finish_reward: RewardId(0),
        ..step.clone()
    };

    vec![step, auto]
}

fn scene_tables() -> SceneTables {
    let city = CityRow {
        city_id: CITY,
        area_id_vec: vec![AREA_1, AREA_2],
        ..CityRow::default()
    };
    let area = |id| WorldAreaRow {
        id,
        scene_id: SceneId(CITY_SCENE),
        area_type: WorldAreaType::Level1,
        area_id1: id,
        area_id2: 0,
        ..Default::default()
    };
    let weekly = RefreshPolicyRow {
        id: ROUTINE_REFRESH,
        refresh_type: RefreshType::Weekly,
        time: vec![14400],
    };
    let waypoints = |ids: &[u32]| {
        let config = |&id| {
            let point = ScenePoint {
                kind: ScenePointKind::SceneTransPoint,
                ..ScenePoint::default()
            };
            (PointId(id), point)
        };
        ScenePoints { points: ids.iter().map(config).collect() }
    };
    let points = HashMap::from([
        (
            SceneId(CITY_SCENE),
            waypoints(&[SHRINE_POINT, REWARD_POINT]),
        ),
        (SceneId(ROOM_SCENE), waypoints(&[ROOM_POINT])),
    ]);
    let waypoint_reward = TransPointRewardRow {
        scene_id: SceneId(CITY_SCENE),
        point_id: PointId(REWARD_POINT),
        reward_id: WAYPOINT_REWARD,
        group_id_vec: vec![WAYPOINT_GROUP],
        unlock_area_id_vec: vec![AREA_2],
    };

    SceneTables {
        cities: Table::from_rows("cities", vec![city]).unwrap(),
        trans_point_rewards: Table::from_rows("waypoint rewards", vec![waypoint_reward]).unwrap(),
        refresh_policies: Table::from_rows("refresh policies", vec![weekly]).unwrap(),
        world_areas: Table::from_rows("world areas", vec![area(AREA_1), area(AREA_2)]).unwrap(),
        points,
        ..SceneTables::default()
    }
}

fn monster(id: u32, create: MapMarkCreateType) -> InvestigationMonsterRow {
    InvestigationMonsterRow {
        id,
        city_id: CITY,
        map_mark_create_type: create,
        ..InvestigationMonsterRow::default()
    }
}

fn blossom_refresh(id: u32, refresh_type: BlossomRefreshType, level: u32) -> BlossomRefreshRow {
    let drop = |drop_id, preview_reward| BlossomDrop {
        drop_id: DropId(drop_id),
        preview_reward: RewardId(preview_reward),
    };
    BlossomRefreshRow {
        id,
        city_id: CITY,
        refresh_type,
        refresh_count: 1,
        refresh_time: 4 * 3600,
        refresh_cond_vec: vec![BlossomRefreshCond {
            kind: BlossomRefreshCondType::PlayerLevelEqualGreater,
            param: vec![level],
        }],
        revise_level: 1,
        blossom_chest_id: 1,
        camp_update_need_count: 1,
        drop_vec: vec![
            drop(9100, BLOSSOM_PREVIEW.0),
            drop(BLOSSOM_DROP_WL1.0, 9201),
        ],
        ..BlossomRefreshRow::default()
    }
}

fn blossom_camp(id: u32, section_id: u32, types: &[u32], group: GroupId) -> BlossomCampRow {
    BlossomCampRow {
        id,
        city_id: CITY,
        section_id,
        refresh_type_vec: types.to_vec(),
        new_group_vec: vec![group],
        finish_progress: CAMP_FINISH,
        limit_level: 1,
        ..BlossomCampRow::default()
    }
}

fn blossom_camps() -> Vec<BlossomCampRow> {
    vec![
        BlossomCampRow {
            decorate_group_vec: vec![CAMP_DECOR],
            next_camp_id_vec: vec![CAMP_NEXT],
            is_initial_refresh: true,
            is_safe: true,
            ..blossom_camp(CAMP_FIRST, 1, &[1, 3], CAMP_GROUP)
        },
        BlossomCampRow {
            next_camp_id_vec: vec![CAMP_FIRST],
            ..blossom_camp(CAMP_NEXT, 2, &[1, 3], NEXT_GROUP)
        },
        BlossomCampRow {
            is_initial_refresh: true,
            ..blossom_camp(CAMP_SECOND, 2, &[3], SECOND_GROUP)
        },
    ]
}

fn blossom_tables(tables: &mut ExplorationTables) {
    let refreshes = vec![
        blossom_refresh(BLOSSOM_WEALTH, BlossomRefreshType::Scoin, 1),
        blossom_refresh(
            BLOSSOM_LOCKED,
            BlossomRefreshType::Exp,
            BLOSSOM_LOCKED_LEVEL,
        ),
        BlossomRefreshRow {
            refresh_cond_vec: vec![BlossomRefreshCond {
                kind: BlossomRefreshCondType::ActivityCond,
                param: vec![EVENT_ACTIVITY, EVENT_COND],
            }],
            ..blossom_refresh(BLOSSOM_EVENT, BlossomRefreshType::Exp, 1)
        },
        BlossomRefreshRow {
            refresh_cond_vec: vec![BlossomRefreshCond {
                kind: BlossomRefreshCondType::UnlockAnyAreaInCity,
                param: vec![CITY],
            }],
            ..blossom_refresh(BLOSSOM_AREA, BlossomRefreshType::Exp, 1)
        },
    ];
    let open = BlossomOpenRow { city_id: CITY, open_level: 1 };
    let order = |id, order| BlossomSectionOrderRow { id, city_id: CITY, section_id: id, order };
    let chest = BlossomChestRow {
        id: 1,
        resin: BLOSSOM_RESIN,
        refresh_type: BlossomRefreshType::Scoin,
        ..BlossomChestRow::default()
    };
    let revise = ReviseLevelGrowRow { id: 1, grade: vec![BLOSSOM_REVISE_LEVEL, 6] };
    tables.blossom_refreshes = Table::from_rows("blossoms", refreshes).unwrap();
    tables.blossom_camps = Table::from_rows("camps", blossom_camps()).unwrap();
    tables.blossom_opens = Table::from_rows("blossom opens", vec![open]).unwrap();
    let orders = vec![order(1, 1), order(2, 2)];
    tables.blossom_section_orders = Table::from_rows("sections", orders).unwrap();
    tables.blossom_chests = Table::from_rows("chests", vec![chest]).unwrap();
    tables.revise_level_grows = Table::from_rows("revise", vec![revise]).unwrap();
}

fn test_reads() -> BlossomReads {
    BlossomReads {
        group_place: |_, _| Some((SceneId(CITY_SCENE), BLOSSOM_POS)),
        can_register: |_, _, _| true,
        show_level: |_, base, world_level| base + 10 * world_level,
        scene_tag: |_, _, _| false,
        activity_cond: |_, _, _, _| false,
    }
}

fn tribal_tables(tables: &mut ExplorationTables, entrances_closed: bool) {
    let tribe = |tribe_id, open_state: &str| TribeRow {
        tribe_id,
        city_id: TRIBE_CITY,
        open_state: open_state.into(),
        explore_area_vec: vec![AREA_2],
        virtual_item_id: if tribe_id == TRIBE {
            TRIBE_EXP_ITEM
        } else {
            ItemId(320)
        },
        bounty_reward_ids: vec![BOUNTY_EASY_REWARD, BOUNTY_MEDIUM_REWARD, BOUNTY_HARD_REWARD],
        donation_reward_id: DONATION_REWARD,
    };
    let level = |level, next_level_exp| TribeLevelRow {
        tribe_id: TRIBE,
        level,
        next_level_exp,
        reward_id: LEVEL_REWARD,
    };
    let explore = TribeExploreRow {
        explore_id: TRIBE_EXPLORE_20,
        tribe_id: TRIBE,
        explore_progress: 20,
        reward_id: TRIBE_EXPLORE_REWARD,
    };
    let quest = TribeQuestRow {
        tribe_id: TRIBE,
        parent_quest_id: MainQuestId(TRIBE_PARENT_QUEST),
        reward_id: QUEST_REWARD,
    };
    let tribes = vec![
        tribe(TRIBE, "OPEN_STATE_TRIBAL_REPUTATION_TEST"),
        tribe(TRIBE_CLOSED, "OPEN_STATE_HOME"),
    ];
    let levels = vec![level(0, 100), level(1, 100), level(2, 0)];
    tables.tribes = Table::from_rows("tribes", tribes).unwrap();
    tables.tribe_levels = Table::from_rows("tribe levels", levels).unwrap();
    tables.tribe_explores = Table::from_rows("tribe explores", vec![explore]).unwrap();
    tables.tribe_quests = Table::from_rows("tribe quests", vec![quest]).unwrap();

    let hunter = TribeEntranceRow {
        tribe_id: TRIBE,
        entrance: ReputationEntrance::Hunter,
        cond_vec: vec![EntranceCond {
            kind: EntranceCondType::TribalReputationLevel,
            param1: 1,
        }],
    };
    let region = |id, bundle, group_id| NatlanBountyRegionRow {
        id,
        city_id: TRIBE_CITY,
        bundle_ids: vec![bundle],
        group_id,
        center_pos_list: vec![NATLAN_CENTER.x, NATLAN_CENTER.y, NATLAN_CENTER.z],
    };
    let regions = vec![
        region(NATLAN_REGION, NATLAN_BUNDLE, NATLAN_GROUP),
        region(NATLAN_REGION_2, NATLAN_BUNDLE_2, NATLAN_GROUP_2),
    ];
    let monster = |id, difficulty, affix| NatlanBountyMonsterRow {
        id,
        bundle_id: NATLAN_BUNDLE,
        difficulty,
        level: NATLAN_LEVEL,
        limit_time: NATLAN_LIMIT_SECS,
        revise_level_id: 1,
        affixes: vec![affix],
    };
    let monsters = vec![
        monster(NATLAN_EASY, HuntingDifficulty::Easy, 1121),
        monster(NATLAN_HARD, HuntingDifficulty::Hard, NATLAN_HARD_AFFIX),
    ];
    let bundle = NatlanBountyBundleRow {
        id: NATLAN_BUNDLE,
        monster_id: NATLAN_MONSTER,
        affixes: NATLAN_BUNDLE_AFFIXES.to_vec(),
    };
    let donation = |id, city_id| DonationRow {
        id,
        city_id,
        cost_item_list: vec![ItemCount { item: FRUIT, count: DONATION_FRUIT }],
    };
    let mut donations: Vec<_> = DONATIONS.map(|id| donation(id, TRIBE_CITY)).into();
    donations.push(donation(DONATION_ELSEWHERE, CITY));
    let mut entrances = vec![hunter];
    if entrances_closed {
        for entrance in [ReputationEntrance::Explore, ReputationEntrance::Quest] {
            entrances.push(TribeEntranceRow {
                tribe_id: TRIBE,
                entrance,
                cond_vec: vec![EntranceCond {
                    kind: EntranceCondType::TribalReputationLevel,
                    param1: 99,
                }],
            });
        }
    }
    tables.tribe_entrances = Table::from_rows("tribe entrances", entrances).unwrap();
    tables.natlan_bounty_regions = Table::from_rows("natlan bounty regions", regions).unwrap();
    tables.natlan_bounty_monsters = Table::from_rows("natlan bounty monsters", monsters).unwrap();
    tables.natlan_bounty_bundles = Table::from_rows("natlan bounty bundles", vec![bundle]).unwrap();
    tables.donations = Table::from_rows("donations", donations).unwrap();

    let total = |id, city_id, finish_num| CityTotalRewardRow {
        id,
        city_id,
        finish_num,
        reward_id: LEVEL_REWARD,
    };
    let totals = vec![
        total(TOTAL_REWARD_ONE, TRIBE_CITY, 1),
        total(TOTAL_REWARD_TWO, TRIBE_CITY, 2),
        total(TOTAL_REWARD_ELSEWHERE, CITY, 0),
    ];
    tables.city_total_rewards = Table::from_rows("city total rewards", totals).unwrap();
}

fn intelligence_tables(tables: &mut ExplorationTables) {
    let npcs = INTEL_NPCS.map(|id| NpcIntelligenceRow { id, reward_id: OFFERING_REWARD });
    let paid = IntelligenceGoodsRow {
        id: INTEL_PAID,
        cost: INTEL_COST,
        conds: Vec::new(),
    };
    let cond = |kind, id| IntelligenceGoodsCond { kind, ids: vec![id] };
    let free = IntelligenceGoodsRow {
        id: INTEL_FREE,
        cost: 0,
        conds: vec![
            cond(IntelligenceCondType::HasBought, INTEL_PAID),
            cond(IntelligenceCondType::HasFormalAvatar, FISHER.0),
        ],
    };

    tables.npc_intelligence = Table::from_rows("npc intelligence", npcs.into()).unwrap();
    tables.intelligence_goods = Table::from_rows("intel goods", vec![paid, free]).unwrap();
    tables.intelligence_rules = IntelligenceRules {
        scans_per_week: INTEL_PER_WEEK,
        item: FRUIT,
        avatars: vec![FISHER],
    };
}

/// Draws `ROUTINE_SPECIAL_NUM` of the two tagged, then the normal one, then the backup.
pub(crate) const ROUTINE_SPECIAL: [u32; 2] = [10001, 10002];
pub(crate) const ROUTINE_NORMAL: u32 = 10003;
pub(crate) const ROUTINE_BACKUP: u32 = 10004;
pub(crate) const ROUTINE_REFRESH_NUM: u32 = 3;
/// The second finish of a week pays nothing.
pub(crate) const ROUTINE_REWARD_LIMIT: u32 = 1;
pub(crate) const ROUTINE_UNLOAD_SECS: u64 = 60;
pub(crate) const ROUTINE_GEMS: u32 = 6;
const ROUTINE_REWARD: RewardId = RewardId(8111);
/// Weekly at Monday 04:00.
const ROUTINE_REFRESH: u32 = 800001;

/// A routine's group: 133008 then its id's last three digits.
pub(crate) fn routine_group(routine_id: u32) -> GroupId {
    GroupId(133_008_000 + routine_id % 1000)
}

fn routine_tables(tables: &mut ExplorationTables) {
    let kind = RoutineTypeRow {
        routine_type: RoutineType::SnowMountain,
        refresh_num: ROUTINE_REFRESH_NUM,
        reward_limit_num: ROUTINE_REWARD_LIMIT,
        refresh_id: ROUTINE_REFRESH,
        delay_unload_time: ROUTINE_UNLOAD_SECS as u32,
    };
    let row = |routine_id, tag, finish_type, progress| RoutineDetailRow {
        routine_id,
        routine_type: RoutineType::SnowMountain,
        group_id: routine_group(routine_id),
        tag,
        reward_id: ROUTINE_REWARD,
        finish_content: RoutineFinishContent { finish_type, progress },
        ..RoutineDetailRow::default()
    };
    let [special_1, special_2] = ROUTINE_SPECIAL;
    let details = vec![
        row(special_1, 209, RoutineFinishType::KillMonster, 2),
        row(special_2, 209, RoutineFinishType::Gather, 1),
        row(ROUTINE_NORMAL, 0, RoutineFinishType::ChallengeFinish, 1),
        RoutineDetailRow {
            is_backup: true,
            ..row(ROUTINE_BACKUP, 0, RoutineFinishType::KillMonster, 1)
        },
    ];
    tables.routine_types = Table::from_rows("routine types", vec![kind]).unwrap();
    tables.routine_details = Table::from_rows("routines", details).unwrap();
}

/// Two catalog collections and one of type 0.
pub(crate) const ARANARA_1: u32 = 1;
pub(crate) const ARANARA_2: u32 = 2;
pub(crate) const ARANARA_UNTYPED: u32 = 3;

fn aranara_tables(tables: &mut ExplorationTables) {
    let row = |id, kind| AranaraCollectionRow { id, kind };
    let rows = vec![
        row(ARANARA_1, AranaraCollectionType::CatalogV1),
        row(ARANARA_2, AranaraCollectionType::CatalogV1),
        row(ARANARA_UNTYPED, AranaraCollectionType::None),
    ];
    tables.aranara_collections = Table::from_rows("aranara", rows).unwrap();
}

/// One paid bundle over two groups, and one unpaid that starts activated.
///
/// Made up after Vintage camps.
pub(crate) const LINK_BUNDLE: u32 = 20160112;
pub(crate) const UNPAID_BUNDLE: u32 = 20160113;
pub(crate) const LINK_GROUP: GroupId = GroupId(133001184);
pub(crate) const LINK_OTHER_GROUP: GroupId = GroupId(133001185);
pub(crate) const UNPAID_GROUP: GroupId = GroupId(133001187);
pub(crate) const LINK_GROUP_PLACE: (f32, f32, f32) = (2031.5, 229.5, -686.8);
pub(crate) const LINK_BUNDLE_GEMS: u32 = 40;
const LINK_REWARD: u32 = 200719;
const LINK_DROP: DropId = DropId(21600002);
pub(crate) const GROUP_LINK_ACTIVITY: u32 = 2016;
pub(crate) const GROUP_LINK_SCHEDULE: u32 = 2016001;
pub(crate) const LANTERN_RITE_ACTIVITY: u32 = 2004;
pub(crate) const LANTERN_RITE_SCHEDULE: u32 = 2004001;
/// `GROUP_LINK_ACTIVITY`'s type drops under it, which forbids `GEM` past twice its cap of 20.
pub(crate) const GROUP_LINK_DROP_LIMIT: ItemLimitType = ItemLimitType(2204);

fn group_link_tables(tables: &mut ExplorationTables) {
    let paid = GroupLinksBundleRow {
        id: LINK_BUNDLE,
        group_list: vec![LINK_GROUP, LINK_OTHER_GROUP],
        hint_group: LINK_GROUP,
        hint_radius: 50,
        revise_level: 27,
        reward_id: LINK_REWARD,
        reward_type: GroupLinkRewardType::Finish,
        is_default_show_mark: true,
        ..GroupLinksBundleRow::default()
    };
    let unpaid = GroupLinksBundleRow {
        id: UNPAID_BUNDLE,
        group_list: vec![UNPAID_GROUP],
        hint_group: UNPAID_GROUP,
        is_default_activate: true,
        ..GroupLinksBundleRow::default()
    };
    let reward = GroupLinksBundleRewardRow { reward_id: LINK_REWARD, drop_id: LINK_DROP };
    tables.group_link_bundles = Table::from_rows("bundles", vec![paid, unpaid]).unwrap();
    tables.group_link_rewards = Table::from_rows("bundle rewards", vec![reward]).unwrap();
}

fn group_link_activities() -> ActivityTables {
    let activity_type = TypeName::Known(NewActivityType::Dig);
    let activity = NewActivityRow {
        activity_id: GROUP_LINK_ACTIVITY,
        activity_type: activity_type.clone(),
        ..NewActivityRow::default()
    };
    let lantern_rite = NewActivityRow {
        activity_id: LANTERN_RITE_ACTIVITY,
        activity_type: TypeName::Known(NewActivityType::SeaLamp24),
        ..NewActivityRow::default()
    };
    let activities = vec![activity, lantern_rite];

    ActivityTables {
        activities: Table::from_rows("activities", activities).unwrap(),
        item_limits: ActivityItemLimits {
            drops: [(activity_type, GROUP_LINK_DROP_LIMIT)].into(),
            ..ActivityItemLimits::default()
        },
        ..ActivityTables::default()
    }
}

/// Gems capped under the group link drop type, and counted under the step and auto offerings'.
fn item_limits() -> ItemLimits {
    let gem = ItemLimitKey { item_type: ItemType::Material, index: GEM.0 };
    let link = OutputLimit {
        caps: [(gem, LINK_BUNDLE_GEMS / 2)].into(),
        forbiddable: [gem].into(),
        ..OutputLimit::default()
    };
    let counted = || OutputLimit {
        caps: [(gem, OFFERING_GEMS)].into(),
        ..OutputLimit::default()
    };

    ItemLimits(
        [
            (GROUP_LINK_DROP_LIMIT, link),
            (ItemLimitType::SNOW_MOUNTAIN_TREE_LEVEL, counted()),
            (ItemLimitType::LUMEN_STONE_LEVEL, counted()),
        ]
        .into(),
    )
}

/// Endora's play 1001 cut down: a first search open on an activity cond, a second after it.
pub(crate) const RS_PLAY: u32 = 1001;
/// A play whose search group has no searches.
pub(crate) const RS_EMPTY_PLAY: u32 = 1002;
pub(crate) const RS_ACTIVITY: u32 = 5020;
pub(crate) const RS_SCHEDULE: u32 = 5_020_001;
pub(crate) const RS_COND: u32 = 5_020_002;
pub(crate) const RS_FIRST: u32 = 10_010_101;
pub(crate) const RS_SECOND: u32 = 10_010_102;
pub(crate) const RS_FIRST_REGION: u32 = 3_102_001;
pub(crate) const RS_SECOND_REGION: u32 = 3_002_001;
pub(crate) const RS_ONEOFF: [GroupId; 2] = [GroupId(133_102_111), GroupId(133_102_113)];
pub(crate) const RS_SECOND_ONEOFF: GroupId = GroupId(133_002_483);
pub(crate) const RS_RECYCLE: [GroupId; 3] = [
    GroupId(133_102_107),
    GroupId(133_102_096),
    GroupId(133_102_110),
];
pub(crate) const RS_RECYCLE_PARAM: u32 = 8;
pub(crate) const RS_TOTAL: u32 = 15;
pub(crate) const RS_REWARD: RewardId = RewardId(3_010_101);
pub(crate) const RS_GEMS: u32 = 12;
/// Every recycle group stands here, for the draw's 40 m check.
///
/// It is also the first region's center.
pub(crate) const RS_RECYCLE_POS: Vec3 = Vec3::new(1756.8, 183.8, 21.8);
pub(crate) const RS_FIRST_RADIUS: f32 = 180.0;
pub(crate) const RS_SECOND_CENTER: Vec3 = Vec3::new(1268.3, 196.4, -120.7);
pub(crate) const RS_ABILITY: &str = "AbilityGroup_Activity_Endora";

fn region_search_tables(tables: &mut ExplorationTables) {
    let play = RegionSearchRow {
        id: RS_PLAY,
        search_group_id: 100_101,
        revise_level: 1,
        ability_group: RS_ABILITY.to_owned(),
    };
    let empty_play = RegionSearchRow {
        id: RS_EMPTY_PLAY,
        search_group_id: 100_102,
        revise_level: 1,
        ..RegionSearchRow::default()
    };
    let cond = |cond_type, param: &[u32]| RegionSearchCond { cond_type, param: param.to_vec() };
    let activity_cond = cond(RegionSearchCondType::ActivityCond, &[RS_ACTIVITY, RS_COND]);
    let first = RegionSearchCondRow {
        id: RS_FIRST,
        group_id: 100_101,
        region_list: vec![RS_FIRST_REGION],
        cond: vec![
            activity_cond.clone(),
            cond(RegionSearchCondType::None, &[0, 0]),
        ],
        reward_id: RS_REWARD,
        total_progress: RS_TOTAL,
        ..RegionSearchCondRow::default()
    };
    let second = RegionSearchCondRow {
        id: RS_SECOND,
        group_id: 100_101,
        region_list: vec![RS_SECOND_REGION],
        cond: vec![
            activity_cond,
            cond(RegionSearchCondType::FinishSearch, &[RS_FIRST, 0]),
        ],
        logic_type: LogicType::And,
        total_progress: RS_TOTAL,
        ..RegionSearchCondRow::default()
    };
    let first_region = RegionSearchRegionRow {
        id: RS_FIRST_REGION,
        oneoff_group_list: RS_ONEOFF.to_vec(),
        recycle_group_list: RS_RECYCLE.to_vec(),
        recycle_group_num: 2,
        recycle_type: RegionSearchRecycleType::Progress,
        recycle_param: RS_RECYCLE_PARAM,
        region_center: vec![RS_RECYCLE_POS.x, RS_RECYCLE_POS.y, RS_RECYCLE_POS.z],
        region_radius: RS_FIRST_RADIUS,
    };
    let second_region = RegionSearchRegionRow {
        id: RS_SECOND_REGION,
        oneoff_group_list: vec![RS_SECOND_ONEOFF],
        region_center: vec![RS_SECOND_CENTER.x, RS_SECOND_CENTER.y, RS_SECOND_CENTER.z],
        region_radius: 200.0,
        ..RegionSearchRegionRow::default()
    };
    tables.region_searches = Table::from_rows("plays", vec![play, empty_play]).unwrap();
    tables.region_search_conds = Table::from_rows("searches", vec![first, second]).unwrap();
    let regions = vec![first_region, second_region];
    tables.region_search_regions = Table::from_rows("regions", regions).unwrap();
}

/// Activity conds `RegionSearchReads` answers as met.
#[derive(Resource, Default)]
struct MetActivityConds(BTreeSet<(u32, u32)>);

fn region_search_reads() -> RegionSearchReads {
    RegionSearchReads {
        activity_cond: |world, _, activity, cond| {
            let met = world.get_resource::<MetActivityConds>();
            met.is_some_and(|met| met.0.contains(&(activity, cond)))
        },
        group_place: |_, group| {
            RS_RECYCLE
                .contains(&group)
                .then_some((SceneId(3), RS_RECYCLE_POS))
        },
        avatar_pos: |world, _| {
            world
                .get_resource::<TestAvatar>()
                .and_then(|avatar| avatar.0)
        },
        is_relogin: |_, _| false,
        water_sprite_pos: |world, _| {
            world
                .get_resource::<TestWaterSprite>()
                .and_then(|sprite| sprite.0)
        },
    }
}

/// Where every player holding the water sprite stands.
///
/// `None` for none holding it.
#[derive(Resource, Default)]
struct TestWaterSprite(Option<Vec3>);

/// An open level 3 zone over one group and a closed one over none, after 7.2's Sumeru zones.
pub(crate) const OPEN_ZONE: u32 = 330101;
pub(crate) const CLOSED_ZONE: u32 = 330111;
pub(crate) const ZONE_GROUP: GroupId = GroupId(133301142);

fn death_zone_tables(tables: &mut ExplorationTables) {
    let open = DeathZoneConfig {
        id: OPEN_ZONE,
        is_default_open: true,
        level: 3,
        group_list: vec![ZONE_GROUP],
        ..DeathZoneConfig::default()
    };
    let closed = DeathZoneConfig { id: CLOSED_ZONE, ..DeathZoneConfig::default() };
    tables.death_zones = Table::from_rows("death zones", vec![open, closed]).unwrap();

    let outside = DeathRegionLevelRow {
        death_zone_level: 0,
        base_erosion: 0.0,
        erosion_rate: -30.0,
    };
    let level_3 = DeathRegionLevelRow {
        death_zone_level: 3,
        base_erosion: 40.0,
        erosion_rate: 1.0,
    };
    let levels = vec![outside, level_3];
    tables.death_region_levels = Table::from_rows("death region levels", levels).unwrap();
}

pub(crate) const MICHIAE_SCENE: SceneId = SceneId(7);
pub(crate) const LIGHT_STONE_SCENE: SceneId = SceneId(6);
pub(crate) const MICHIAE_OFFERING: u32 = 4;
/// The 7.2 light stone energy: `LightStoneEnergy` 1 on gain.
pub(crate) const LIGHT_STONE_ENERGY_ITEM: ItemId = ItemId(101_713);
/// A made-up item taking 50 off Michiae's crystal on gain.
pub(crate) const CRYSTAL_DRAIN_ITEM: ItemId = ItemId(900_501);
/// Made-up items whose regional play var op names an unknown var, or lacks its amount.
pub(crate) const UNKNOWN_VAR_ITEM: ItemId = ItemId(900_502);
pub(crate) const NO_AMOUNT_ITEM: ItemId = ItemId(900_503);
pub(crate) const ICE_MATERIAL_ITEM: ItemId = ItemId(2036);
/// Its gain unlocks `ICE_CUBE_LOOK`.
pub(crate) const ICE_LOOK_ITEM: ItemId = ItemId(223301);
pub(crate) const ICE_CUBE: GadgetId = GadgetId(73094010);
pub(crate) const ICE_CUBE_LOOK: GadgetId = GadgetId(73190019);
pub(crate) const ICE_HEAT: GadgetId = GadgetId(73094020);
/// Holds two cubes.
pub(crate) const ICE_AREA: u32 = 55;
/// Its end unlocks `ICE_HEAT`.
pub(crate) const HEAT_QUEST: QuestId = QuestId(701118);
/// A made-up item adding 60 to 7.2's `MoonFatigueValue` on gain.
pub(crate) const MOON_FATIGUE_ITEM: ItemId = ItemId(900_504);
pub(crate) const DARK_PRESSURE_SGV: &str = "SGV_MichiaeMatsuri_DarkPressure";
pub(crate) const CRYSTAL_ENERGY_SGV: &str = "SGV_MichiaeMatsuri_CrystalEnergy";
pub(crate) const CRYSTAL_LEVEL_SGV: &str = "SGV_MichiaeMatsuri_CrystalLevel";
pub(crate) const LIGHT_STONE_ENERGY_SGV: &str = "SGV_Light_Stone_Energy";
pub(crate) const LIGHT_STONE_LEVEL_SGV: &str = "SGV_Light_Stone_Level";
/// No play in the game data names one.
///
/// The test death zone does, to see it set.
pub(crate) const PLAY_STATUS_SGV: &str = "SGV_Test_PlayStatus";

fn play(play_type: RegionalPlayType, scene: u32, group: &str) -> RegionalPlayConfig {
    RegionalPlayConfig {
        name: String::new(),
        play_type,
        bind_scene: SceneId(scene),
        ability_group_name_list: vec![group.into()],
        is_team: true,
        var_list: Vec::new(),
        offering_id: 0,
        sgvs: Default::default(),
    }
}

fn var(var_type: RegionalPlayVarType, init_value: f32) -> RegionalPlayVar {
    RegionalPlayVar {
        var_type,
        init_value,
        is_can_be_reset_after_respawn: false,
    }
}

/// The 3.4 plays and 7.2's two unbound ones.
///
/// The crystal limit is 300, 330 from 3.
fn regional_play_tables(tables: &mut ExplorationTables) {
    use RegionalPlayVarType::*;

    let michiae = RegionalPlayConfig {
        var_list: vec![
            var(MichiaeMatsuriDarkPressure, 0.0),
            var(MichiaeMatsuriCrystalEnergy, 300.0),
        ],
        offering_id: MICHIAE_OFFERING,
        sgvs: PlaySgvNames {
            dark_pressure: DARK_PRESSURE_SGV.into(),
            crystal_energy: CRYSTAL_ENERGY_SGV.into(),
            crystal_level: CRYSTAL_LEVEL_SGV.into(),
            ..PlaySgvNames::default()
        },
        ..play(
            RegionalPlayType::MichiaeMatsuri,
            7,
            "DynamicAbility_MichiaeMatsuri_Pressure",
        )
    };
    let light_stone = RegionalPlayConfig {
        var_list: vec![var(LightStoneEnergy, 0.0)],
        sgvs: PlaySgvNames {
            energy: LIGHT_STONE_ENERGY_SGV.into(),
            level: LIGHT_STONE_LEVEL_SGV.into(),
            ..PlaySgvNames::default()
        },
        ..play(
            RegionalPlayType::LightStone,
            6,
            "DynamicAbility_LightStone_TriggerLine",
        )
    };
    let death_zone = RegionalPlayConfig {
        var_list: vec![
            var(DeathZoneBaseErosion, 0.0),
            RegionalPlayVar {
                is_can_be_reset_after_respawn: true,
                ..var(DeathZoneExtraErosion, 0.0)
            },
        ],
        sgvs: PlaySgvNames {
            play_status: PLAY_STATUS_SGV.into(),
            ..PlaySgvNames::default()
        },
        ..play(RegionalPlayType::DeathZone, 0, "DeathZone_AbilityGroup")
    };
    let unbound = |play_type, var_type| RegionalPlayConfig {
        ability_group_name_list: Vec::new(),
        var_list: vec![var(var_type, 0.0)],
        ..play(play_type, 0, "")
    };
    let plays = [
        ("MichiaeMatsuri", michiae),
        ("LightStone", light_stone),
        ("DeathZone", death_zone),
        (
            "DirtyWater",
            unbound(RegionalPlayType::DirtyWater, DirtyWaterErosion),
        ),
        (
            "MoonFatigue",
            unbound(RegionalPlayType::MoonFatigue, MoonFatigueValue),
        ),
    ];
    let plays = plays.map(|(name, play)| (name.to_owned(), play)).into();
    tables.regional_plays = RegionalPlayConfigs::new("plays", plays).unwrap();

    let anti = |foundation_level, crystal_energy_max_limit| {
        let ward = foundation_level as f32 * 0.6;
        MichiaeAntiErosionRow {
            foundation_level,
            crystal_energy_max_limit,
            b1: ward * 10.0,
            b2: ward,
            b3: ward,
        }
    };
    let antis = vec![
        anti(0, 300.0),
        anti(1, 300.0),
        anti(2, 300.0),
        anti(3, 330.0),
    ];
    tables.michiae_anti_erosions = Table::from_rows("anti erosions", antis).unwrap();
    let area_1 = MichiaeErosionAreaRow { area_id: 1, a1: 15.0, a2: 1.5, a3: 1.5 };
    let areas = vec![MichiaeErosionAreaRow::default(), area_1];
    tables.michiae_erosion_areas = Table::from_rows("areas", areas).unwrap();
}

/// Activity id to the schedule `GroupLinkReads` answers as open.
#[derive(Resource, Default)]
struct OpenActivities(BTreeMap<u32, u32>);

fn group_link_reads() -> GroupLinkReads {
    GroupLinkReads {
        open_schedule: |world, _, activity_id| {
            let open = world.get_resource::<OpenActivities>()?;
            open.0.get(&activity_id).copied()
        },
        group_place: |_, group| {
            let (x, y, z) = LINK_GROUP_PLACE;
            (group == LINK_GROUP).then(|| (SceneId(3), Vec3::new(x, y, z)))
        },
        ..GroupLinkReads::default()
    }
}

/// Two monster clues, a final group and a safe group of each.
///
/// One clue comes before the final.
fn hunting_tables(tables: &mut ExplorationTables) {
    let difficulties = HuntingDifficulty::ALL;
    let refreshes = (1..)
        .zip(difficulties)
        .map(|(id, difficulty)| HuntingRefreshRow {
            id,
            city_id: CITY,
            region_id: 101,
            difficulty,
            finish_reward_id: HUNT_REWARD,
        });
    let monsters = (10001..).zip(difficulties).map(|(config_id, difficulty)| {
        let mut row = HuntingMonsterRow {
            config_id,
            city_list: vec![CITY],
            difficulty,
            limit_time: 600,
            search_point_num: 1,
            monster_id: MonsterId(22110301),
            level: 3,
            revise_level_id: 1,
            affix: vec![HUNT_BOUNTY_AFFIX],
            suite_id: HUNT_BOUNTY_SUITES.to_vec(),
            initial_pose: HUNT_BOUNTY_POSE,
            route_id: HUNT_BOUNTY_ROUTE,
            ability_group: HUNT_ABILITY.to_owned(),
            ..HuntingMonsterRow::default()
        };
        if config_id == HUNT_ALL_BOUNTY {
            row.hunting_finish_type = HuntingFinishType::All;
            row.associated_monster_group_id = HUNT_MONSTERS;
        }
        if config_id == HUNT_TIMED_BOUNTY {
            row.refresh_cond = vec![HuntingRefreshCond {
                cond_type: HuntingRefreshCondType::Time,
                param: HUNT_HOURS.to_vec(),
            }];
        }
        row
    });
    let region = HuntingRegionRow {
        id: 101,
        center_pos_list: vec![HUNT_CENTER.x, HUNT_CENTER.y, HUNT_CENTER.z],
        center_radius: 100,
        clue_group: HUNT_CLUE_GROUPS.to_vec(),
        destination_group: vec![HUNT_FINAL_GROUP],
        certain_final_monster_id: Vec::new(),
        safe_clue_group: vec![HUNT_SAFE_CLUE_GROUP],
        safe_destination_group: vec![HUNT_SAFE_FINAL_GROUP],
    };
    let group = |group_id, point_type, ref_index| HuntingGroupRow {
        group_id,
        region_id: 101,
        point_type,
        ref_index: vec![ref_index],
        ..HuntingGroupRow::default()
    };
    let groups = vec![
        group(
            HUNT_CLUE_GROUPS[0],
            HuntingPointType::Monster,
            HUNT_MONSTERS,
        ),
        group(
            HUNT_CLUE_GROUPS[1],
            HuntingPointType::Monster,
            HUNT_MONSTERS,
        ),
        group(HUNT_FINAL_GROUP, HuntingPointType::Final, HUNT_MONSTERS),
        group(
            HUNT_SAFE_CLUE_GROUP,
            HuntingPointType::Monster,
            HUNT_MONSTERS,
        ),
        group(
            HUNT_SAFE_FINAL_GROUP,
            HuntingPointType::Final,
            HUNT_MONSTERS,
        ),
        group(HUNT_GATHER_GROUP, HuntingPointType::Gather, HUNT_GATHERS),
        group(
            HUNT_INTERACT_GROUP,
            HuntingPointType::Interact,
            HUNT_MONSTERS,
        ),
    ];
    let clue_monster = |config_id, is_clue_monster| HuntingClueMonsterRow {
        config_id,
        monster_group_id: HUNT_MONSTERS,
        monster_id: MonsterId(21010201),
        level: if is_clue_monster { 1 } else { 2 },
        revise_level_id: 1,
        is_clue_monster,
    };
    let clue_monsters = vec![
        clue_monster(HUNT_CLUE_MONSTER, true),
        clue_monster(HUNT_OTHER_MONSTERS[0], false),
        clue_monster(HUNT_OTHER_MONSTERS[1], false),
    ];
    let clue_gather = HuntingClueGatherRow {
        config_id: HUNT_CLUE_GATHER,
        gather_group_id: HUNT_GATHERS,
        gather_id: HUNT_GATHER_ID,
        is_clue_gather: true,
    };
    tables.hunting_refreshes = Table::from_rows("refreshes", refreshes.collect()).unwrap();
    tables.hunting_monsters = Table::from_rows("monsters", monsters.collect()).unwrap();
    tables.hunting_regions = Table::from_rows("regions", vec![region]).unwrap();
    tables.hunting_groups = Table::from_rows("groups", groups).unwrap();
    tables.hunting_clue_monsters = Table::from_rows("clue monsters", clue_monsters).unwrap();
    tables.hunting_clue_gathers = Table::from_rows("clue gathers", vec![clue_gather]).unwrap();
}

/// Params as the 7.2 rows: city ids, chance per 10000, extra count.
fn fishing_talents() -> Vec<ProudSkillRow> {
    let talent = |proud_skill_id, params: [&str; 3]| ProudSkillRow {
        proud_skill_id,
        life_effect_type: "PROUD_EFFECT_FISHING_EXTRA_OUTPUT".into(),
        life_effect_params: params.map(String::from).to_vec(),
        ..ProudSkillRow::default()
    };
    let city = CITY.to_string();

    vec![
        talent(FISH_TALENT, [&city, "10000", "1"]),
        talent(FISH_TALENT_TWO, [&format!("{city},3"), "10000", "2"]),
        talent(FISH_TALENT_NEVER, [&city, "0", "5"]),
    ]
}

/// Where the test avatar stands.
///
/// `None` until a test moves it.
#[derive(Resource, Default)]
struct TestAvatar(Option<Vec3>);

#[derive(Resource, Default)]
struct TestGameHour(Option<u32>);

fn hunting_reads() -> HuntingReads {
    HuntingReads {
        avatar_pos: |world, _| {
            world
                .get_resource::<TestAvatar>()
                .and_then(|avatar| avatar.0)
        },
        group_pos: |_, group| {
            let ahead = match group {
                group if group == HUNT_CLUE_GROUPS[0] => 70.0,
                group if group == HUNT_CLUE_GROUPS[1] => -70.0,
                group if group == HUNT_FINAL_GROUP => 90.0,
                _ => return None,
            };
            Some(Vec3::new(
                HUNT_CENTER.x,
                HUNT_CENTER.y,
                HUNT_CENTER.z + ahead,
            ))
        },
        game_hour: |world, _| world.get_resource::<TestGameHour>().and_then(|hour| hour.0),
        weather: |_, _| None,
    }
}

fn exploration_tables(entrances_closed: bool) -> ExplorationTables {
    let totals = [(AREA_1, 100), (AREA_2, 25)].map(|(area_id, total_exp)| ExploreAreaTotalRow {
        area_id,
        total_exp,
        reputation_ratio: 0.0,
    });
    let city = ReputationCityRow {
        city_id: CITY,
        open_state: "OPEN_STATE_CITY_REPUATION_MENGDE".into(),
        explore_area_vec: vec![AREA_1, AREA_2],
        virtual_item_id: CITY_EXP_ITEM,
    };
    let explore = ReputationExploreRow {
        explore_id: EXPLORE_20,
        city_id: CITY,
        explore_progress: 20,
        reward_id: EXPLORE_REWARD,
    };
    let quest = ReputationQuestRow {
        city_id: CITY,
        parent_quest_id: MainQuestId(PARENT_QUEST),
        reward_id: QUEST_REWARD,
    };
    let mut entrances = vec![
        entrance(
            ReputationEntrance::Hunter,
            EntranceCondType::ReputationLevel,
            2,
        ),
        entrance(
            ReputationEntrance::Request,
            EntranceCondType::ReputationLevel,
            2,
        ),
    ];
    if entrances_closed {
        let explore = ReputationEntrance::Explore;
        entrances.push(entrance(explore, EntranceCondType::PlayerLevel, 99));
    }
    let chapters = vec![
        chapter(CHAPTER_1, &[CHAPTER_2]),
        chapter(CHAPTER_2, &[]),
        InvestigationRow { unlock_level: 20, ..chapter(CHAPTER_LEVEL, &[]) },
        InvestigationRow {
            unlock_open_state_type: "OPEN_STATE_HOME".into(),
            ..chapter(CHAPTER_HOME, &[])
        },
    ];
    let targets = vec![
        target(TARGET_1, CHAPTER_1),
        target(TARGET_2, CHAPTER_1),
        InvestigationTargetRow {
            is_disuse: true,
            ..target(TARGET_DISUSED, CHAPTER_1)
        },
        target(TARGET_LOCKED, CHAPTER_2),
        city_target(TARGET_CITY_2, 2),
        city_target(TARGET_CITY_3, 3),
        InvestigationTargetRow { progress: 0, ..target(TARGET_ZERO, CHAPTER_LEVEL) },
    ];
    let level_20 = MapMarkCreateCondition {
        condition_type: MapMarkConditionType::PlayerLevelAtLeast,
        condition_param: 20,
    };
    let monsters = vec![
        InvestigationMonsterRow {
            unlock_parent_quest_id: MainQuestId(MONSTER_UNLOCK_QUEST),
            ..monster(MONSTER_LOCKED, MapMarkCreateType::default())
        },
        monster(MONSTER_NEVER_MARKED, MapMarkCreateType::NeverCreate),
        InvestigationMonsterRow {
            map_mark_create_condition: level_20,
            ..monster(MONSTER_LEVEL_20, MapMarkCreateType::ExtraConditions)
        },
    ];

    let (offering_open_states, offering_versions) = offering_tables();

    let mut tables = ExplorationTables {
        city_levelups: Table::from_rows("city levels", city_levels()).unwrap(),
        offering_levels: Table::from_rows("offering levels", offering_levels()).unwrap(),
        offering_open_states: Table::from_rows("offering opens", offering_open_states).unwrap(),
        offering_versions: Table::from_rows("offering versions", offering_versions).unwrap(),
        offering_paris: Table::from_rows("offering paris", pari_rows()).unwrap(),
        explore_totals: Table::from_rows("totals", totals.to_vec()).unwrap(),
        reputation_cities: Table::from_rows("cities", vec![city]).unwrap(),
        reputation_levels: Table::from_rows(
            "levels",
            vec![level(1, 100), level(2, 100), level(3, 100), level(4, 0)],
        )
        .unwrap(),
        reputation_explores: Table::from_rows("explores", vec![explore]).unwrap(),
        reputation_quests: Table::from_rows("quests", vec![quest]).unwrap(),
        reputation_requests: Table::from_rows("requests", requests()).unwrap(),
        reputation_entrances: Table::from_rows("entrances", entrances).unwrap(),
        investigations: Table::from_rows("investigations", chapters).unwrap(),
        investigation_targets: Table::from_rows("targets", targets).unwrap(),
        investigation_monsters: Table::from_rows("monsters", monsters).unwrap(),
        ..ExplorationTables::default()
    };
    blossom_tables(&mut tables);
    tribal_tables(&mut tables, entrances_closed);
    hunting_tables(&mut tables);
    aranara_tables(&mut tables);
    routine_tables(&mut tables);
    group_link_tables(&mut tables);
    death_zone_tables(&mut tables);
    regional_play_tables(&mut tables);
    region_search_tables(&mut tables);
    intelligence_tables(&mut tables);

    tables
}

fn test_pack(entrances_closed: bool) -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(avatar_tables());

    let weapon = WeaponRow { id: FISHER_WEAPON, ..WeaponRow::default() };
    pack.set_weapon(WeaponTables {
        weapons: Table::from_rows("weapons", vec![weapon]).unwrap(),
        ..WeaponTables::default()
    });

    pack.set_item(item_tables());
    pack.set_activity(group_link_activities());
    pack.set_quest(quest_tables());
    pack.set_scene(scene_tables());
    pack.set_drops(drop_tables());
    pack.set_exploration(exploration_tables(entrances_closed));
    pack.set_gadget(gadget_tables());
    pack.set_watcher(WatcherTables::default());

    pack
}

fn avatar_tables() -> AvatarTables {
    let closed = |id| OpenStateRow { id, ..OpenStateRow::default() };
    let manual = OpenStateRow {
        id: MANUAL_OPEN_STATE,
        default_state: true,
        allow_client_open: true,
        ..OpenStateRow::default()
    };
    let mut open_states = vec![closed(CITY_OPEN_STATE), manual, closed(HOME_OPEN_STATE)];
    open_states.extend(OFFERING_OPEN_STATES.map(closed));
    open_states.extend([SHRINE_OPEN_STATE, SHRINE_UI_STATE].map(closed));
    let fisher = AvatarRow {
        id: FISHER,
        initial_weapon: FISHER_WEAPON,
        ..AvatarRow::default()
    };

    AvatarTables {
        avatars: Table::from_rows("avatars", vec![fisher]).unwrap(),
        proud_skills: Table::from_rows("proud skills", fishing_talents()).unwrap(),
        open_states: Table::from_rows("open states", open_states).unwrap(),
        ..AvatarTables::default()
    }
}

fn item_tables() -> ItemTables {
    let material = |id| MaterialRow {
        id,
        item_type: ItemType::Material,
        stack_limit: 99_999,
        ..MaterialRow::default()
    };
    let widget = MaterialRow { stack_limit: 1, ..material(WIDGET) };
    let var_item = |id, params: &[&str]| MaterialRow {
        use_on_gain: true,
        item_use: vec![ItemUse {
            use_op: ItemUseOp::AddRegionalPlayVar,
            use_param: params.iter().map(|param| param.to_string()).collect(),
        }],
        ..material(id)
    };
    let materials = vec![
        material(OCULUS),
        material(FRUIT),
        material(GEM),
        widget,
        var_item(LIGHT_STONE_ENERGY_ITEM, &["LightStoneEnergy", "1", ""]),
        var_item(CRYSTAL_DRAIN_ITEM, &["MichiaeMatsuriCrystalEnergy", "-50"]),
        var_item(UNKNOWN_VAR_ITEM, &["Unknown", "60"]),
        var_item(MOON_FATIGUE_ITEM, &["MoonFatigueValue", "60"]),
        var_item(NO_AMOUNT_ITEM, &["LightStoneEnergy"]),
        MaterialRow {
            use_on_gain: true,
            item_use: vec![ItemUse {
                use_op: ItemUseOp::AddIceCreatureMaterial,
                use_param: vec!["60".to_owned()],
            }],
            ..material(ICE_MATERIAL_ITEM)
        },
        MaterialRow {
            use_on_gain: true,
            item_use: vec![ItemUse {
                use_op: ItemUseOp::UnlockIceCreatureGadget,
                use_param: vec![ICE_CUBE_LOOK.0.to_string()],
            }],
            ..material(ICE_LOOK_ITEM)
        },
    ];
    let ice_limit = ConstValueRow {
        name: "CONST_VALUE_SNEZHNAYA_ICE_CREATURE_MATERIAL_LIMIT".into(),
        value: vec!["400".to_owned()],
    };
    let history = ConstValueRow {
        name: "CONST_VALUE_CITY_REPUTATION_PARAM".into(),
        value: ["2", "3", "", "4043", "", ""].map(String::from).to_vec(),
    };
    let revise = ConstValueRow {
        name: "CONST_VALUE_HUNTING_REVISE_LEVEL".into(),
        value: ["0", "0", "0", "", "", ""].map(String::from).to_vec(),
    };
    let routine = ConstValueRow {
        name: "CONST_VALUE_SNOW_MOUNTAIN_ROUTINE".into(),
        value: ["209", "1", "", "", "", ""].map(String::from).to_vec(),
    };
    let dark_pressure = ConstValueRow {
        name: DARK_PRESSURE_MAX.into(),
        value: ["100", "100", "", "", "", ""].map(String::from).to_vec(),
    };
    let michiae = ConstValueRow {
        name: michiae::PARAMS.into(),
        value: [
            "0.013117", "0.01875", "-0.00764", "0.0548", "-0.0243", "-0.0035",
        ]
        .map(String::from)
        .to_vec(),
    };
    let dirty_water = ConstValueRow {
        name: DIRTY_WATER_PARAM.into(),
        value: ["100", "821", "", "", "", ""].map(String::from).to_vec(),
    };
    let death_zone = ConstValueRow {
        name: death_zone::EROSION_LIMIT.into(),
        value: ["100", "10", "", "", "", ""].map(String::from).to_vec(),
    };
    let natlan = ConstValueRow {
        name: "CONST_VALUE_CITY_REPUTATION_PARAM_V2".into(),
        value: [DONATIONS_PER_WEEK, BOUNTY_WEEKLY_CAP]
            .map(|slot| slot.to_string())
            .to_vec(),
    };

    ItemTables {
        materials: Table::from_rows("materials", materials).unwrap(),
        const_values: ConstValues::from_rows(
            "consts",
            vec![
                history,
                revise,
                routine,
                dark_pressure,
                michiae,
                dirty_water,
                death_zone,
                natlan,
                ice_limit,
            ],
        )
        .unwrap(),
        item_limits: item_limits(),
        ..ItemTables::default()
    }
}

fn drop_tables() -> DropTables {
    let rewards = vec![
        reward(LEVEL_REWARD, &[(GEM, LEVEL_1_GEMS)]),
        reward(EXPLORE_REWARD, &[(CITY_EXP_ITEM, 150), (GEM, EXPLORE_GEMS)]),
        reward(QUEST_REWARD, &[(GEM, 30)]),
        reward(TARGET_REWARD, &[(GEM, TARGET_GEMS)]),
        reward(CHAPTER_REWARD, &[(GEM, CHAPTER_GEMS)]),
        reward(CITY_LEVEL_REWARD, &[(GEM, CITY_LEVEL_2_GEMS)]),
        reward(OFFERING_REWARD, &[(GEM, OFFERING_GEMS)]),
        reward(HUNT_REWARD, &[(GEM, HUNT_GEMS)]),
        reward(ROUTINE_REWARD, &[(GEM, ROUTINE_GEMS)]),
        reward(RS_REWARD, &[(GEM, RS_GEMS)]),
        reward(REQUEST_REWARD, &[(CITY_EXP_ITEM, REQUEST_EXP)]),
        reward(
            TRIBE_EXPLORE_REWARD,
            &[(TRIBE_EXP_ITEM, 50), (GEM, EXPLORE_GEMS)],
        ),
        reward(BOUNTY_EASY_REWARD, &[(TRIBE_EXP_ITEM, 10), (GEM, 1)]),
        reward(BOUNTY_MEDIUM_REWARD, &[(TRIBE_EXP_ITEM, 20), (GEM, 2)]),
        reward(
            BOUNTY_HARD_REWARD,
            &[(TRIBE_EXP_ITEM, BOUNTY_HARD_EXP), (GEM, BOUNTY_HARD_GEMS)],
        ),
        reward(
            DONATION_REWARD,
            &[(TRIBE_EXP_ITEM, DONATION_EXP), (GEM, DONATION_GEMS)],
        ),
        reward(WAYPOINT_REWARD, &[(GEM, WAYPOINT_GEMS)]),
    ];
    let link_drop = DropRow {
        id: LINK_DROP,
        random_type: 1,
        entries: vec![DropEntry {
            id: GEM.0,
            count: CountRange::Fixed(LINK_BUNDLE_GEMS),
            weight: 10_000,
        }],
        ..DropRow::default()
    };

    DropTables {
        rewards: Table::from_rows("rewards", rewards).unwrap(),
        drops: Table::from_rows("drops", vec![link_drop]).unwrap(),
        ..DropTables::default()
    }
}

fn gadget_tables() -> GadgetTables {
    let chain = GadgetChainRow {
        chain_id: OFFERING_CHAIN,
        max_level: 5,
        ..GadgetChainRow::default()
    };
    GadgetTables {
        chains: Table::from_rows("chains", vec![chain]).unwrap(),
        ice_creatures: ice_creatures(),
        ..GadgetTables::default()
    }
}

/// A cube with a second look an item unlocks, and a heat source a quest step unlocks.
fn ice_creatures() -> IceCreatureTables {
    let creature = |id, gadgets: &[GadgetId], energy, material| IceCreatureRow {
        id,
        gadget_id_list: gadgets.to_vec(),
        energy,
        material,
    };
    let look = |gadget_id| IceCreatureGadgetRow {
        gadget_id,
        is_default_unlocked: gadget_id == ICE_CUBE,
    };
    let limit =
        |creature_id, max_num| IceCreatureAreaRow { area_id: ICE_AREA, creature_id, max_num };
    let heat = IceCreatureUnlockRow { id: ICE_HEAT, quest_id: HEAT_QUEST };

    IceCreatureTables {
        creatures: Table::from_rows(
            "creatures",
            vec![
                creature(2, &[ICE_CUBE, ICE_CUBE_LOOK], 25, 20),
                creature(4, &[ICE_HEAT], 200, 25),
            ],
        )
        .unwrap(),
        gadgets: Table::from_rows(
            "looks",
            [ICE_CUBE, ICE_CUBE_LOOK, ICE_HEAT].map(look).into(),
        )
        .unwrap(),
        areas: vec![limit(2, 2), limit(4, 3)],
        misc: vec![IceCreatureMiscRow { scene_id_list: vec![SceneId(3)] }],
        unlocks: Table::from_rows("unlocks", vec![heat]).unwrap(),
        ..IceCreatureTables::default()
    }
}

/// Player-quest's two conds, answered from a set so tests need no quest tables.
#[derive(Resource, Default)]
struct FinishedQuests(BTreeSet<u32>);

fn quest_finished(world: &World, _: Entity, params: [u32; 2]) -> bool {
    world
        .get_resource::<FinishedQuests>()
        .is_some_and(|quests| quests.0.contains(&params[0]))
}

/// Every event and intent of type `T` this test saw, in order.
#[derive(Resource)]
pub(crate) struct Recorded<T>(Vec<T>);

fn record_event<T: Clone + Send + Sync + 'static>(world: &mut World, event: &T) {
    record_intent(world, event.clone());
}

fn record_intent<T: Send + Sync + 'static>(world: &mut World, signal: T) {
    match world.get_resource_mut::<Recorded<T>>() {
        Some(mut recorded) => recorded.0.push(signal),
        None => world.insert_resource(Recorded(vec![signal])),
    }
}

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-exploration-quests",
    api: 1,
    build: |registrar| {
        registrar.add(crate::PLUGIN);
        registrar.init_world(|world, _| {
            world.insert_resource(test_reads());
            world.insert_resource(hunting_reads());
            world.insert_resource(group_link_reads());
            world.insert_resource(region_search_reads());
            register_cond(world, CondKind::QuestFinished, quest_finished);
            register_cond(world, CondKind::MainQuestFinished, quest_finished);
        });
        registrar.on_event(record_event::<CityLevelChanged>);
        registrar.on_intent(record_intent::<CityActionRequested>);
        registrar.on_intent(record_intent::<NotifyOfferingGroup>);
        registrar.on_intent(record_intent::<NotifyTransPointGroup>);
        registrar.on_event(record_event::<OfferingLevelChanged>);
        registrar.on_intent(record_intent::<GroupRequest>);
        registrar.on_intent(record_intent::<SetSceneTag>);
        registrar.on_event(record_event::<BlossomProgressFinished>);
        registrar.on_intent(record_intent::<GrantBlossomBagReward>);
        registrar.on_event(record_event::<ReputationRequestFinished>);
        registrar.on_event(record_event::<AranaraStateChanged>);
        registrar.on_event(record_event::<IceMaterialChanged>);
        registrar.on_event(record_event::<IntelligenceChanged>);
        registrar.on_event(record_event::<RoutineFinished>);
        registrar.on_event(record_event::<HuntingSettled>);
        registrar.on_intent(record_intent::<HuntingAbilityGroup>);
        registrar.on_intent(record_intent::<NotifyHuntingFinal>);
        registrar.on_intent(record_intent::<NatlanBountyMonster>);
        registrar.on_event(record_event::<GroupBundleFinished>);
        registrar.on_event(record_event::<RegionSearchFinished>);
        registrar.on_intent(record_intent::<RegionSearchAbilityGroup>);
        registrar.on_intent(record_intent::<DropBundleReward>);
    },
};

pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A first login with an empty save, its notifies dropped.
    pub fn new() -> Self {
        let mut registrar = Registrar::new();
        registrar.add(TEST_PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(test_pack(false)),
            now: NOW,
        };

        let parts = registry.new_world(&init, &|_| {});
        let mut harness = Self {
            registry,
            world: parts.world,
            react: parts.react,
            player: Entity::PLACEHOLDER,
        };

        harness.player = harness
            .registry
            .restore_player(
                &mut harness.world,
                UID,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();

        let player = harness.player;
        harness
            .registry
            .run_player_hooks(&mut harness.world, PlayerPhase::Login, player);
        harness.settle();
        harness.sent();

        harness
    }

    pub fn ctx(&self) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: Default::default(),
            sent_ms: None,
        }
    }

    pub fn call<Q, R>(&mut self, handler: fn(&mut World, &HandlerCtx, Q) -> R, req: Q) -> R {
        let ctx = self.ctx();
        handler(&mut self.world, &ctx, req)
    }

    pub fn open_city(&mut self) {
        let id = OpenStateId(CITY_OPEN_STATE);
        open_state::set(&mut self.world, self.player, id, 1);
        self.settle();
    }

    /// Gives the explore entrance a player level 99 cond, `TRIBE`'s explore and quest a level 99.
    pub fn close_entrances(&mut self) {
        self.world.resource_mut::<GameData>().0 = Arc::new(test_pack(true));
    }

    pub fn finish_parent_quest(&mut self, main: u32) {
        let mut quests = self.world.get_resource_or_init::<FinishedQuests>();
        quests.0.insert(main);
    }

    pub fn level_up(&mut self, new: u32) {
        let old = self
            .world
            .get::<PlayerLevel>(self.player)
            .map_or(1, |level| level.0);
        self.world.entity_mut(self.player).insert(PlayerLevel(new));
        emit_player(
            &mut self.world,
            self.player,
            PlayerEventKind::LevelUp { old, new },
        );
        self.settle();
    }

    /// Moves the wall clock on and fires the timers then due.
    pub fn advance_to(&mut self, millis: u64) {
        self.world
            .resource_mut::<WallClock>()
            .set(UnixMillis(millis));
        fire_due(&mut self.world, &mut |_| {});
        self.settle();
    }

    /// Runs the login hooks again over the live records, as a reconnect does.
    pub fn relogin(&mut self) {
        let player = self.player;
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Login, player);
        self.settle();
        self.sent();
    }

    /// Obtains `FISHER` with the given proud skills.
    pub fn obtain_fisher(&mut self, skills: &[u32]) {
        let reason = ActionReasonType::GM;
        avatar::obtain(
            &mut self.world,
            self.player,
            FISHER,
            reason,
            AddNotify::Skip,
        );
        let fisher = avatar::by_id(&self.world, self.player, FISHER).unwrap();
        let mut depots = self.world.get_mut::<AvatarDepots>(fisher).unwrap();
        let current = depots.current;
        let state = depots.depots.entry(current).or_default();
        state
            .inherent_proud
            .extend(skills.iter().copied().map(ProudSkillId));
        self.settle();
        self.sent();
    }

    pub fn give(&mut self, item: ItemId, count: u32) {
        let line = ItemCount { item, count };
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut self.world, self.player, &[line], reason);
        self.settle();
        self.sent();
    }

    pub fn unlock_city_area(&mut self) {
        let scene = SceneId(CITY_SCENE);
        scene_progress::unlock_area(&mut self.world, self.player, scene, AREA_1);
        self.settle();
    }

    pub fn force_unlocked(&self, force: u32) -> bool {
        scene_progress::scene_points(&self.world, self.player, SceneId(CITY_SCENE))
            .is_some_and(|points| points.forces.contains(&force))
    }

    pub fn levelup_city(&mut self, item_num: u32) -> LevelupCityRsp {
        let req = LevelupCityReq {
            scene_id: CITY_SCENE,
            area_id: AREA_1,
            item_num,
            ..LevelupCityReq::default()
        };
        let rsp = self.call(city::on_levelup, req);
        self.settle();

        rsp
    }

    pub fn move_avatar(&mut self, at: Option<Vec3>) {
        self.world.insert_resource(TestAvatar(at));
    }

    pub fn hold_water_sprite(&mut self, at: Option<Vec3>) {
        self.world.insert_resource(TestWaterSprite(at));
    }

    pub fn set_game_hour(&mut self, hour: Option<u32>) {
        self.world.insert_resource(TestGameHour(hour));
    }

    pub fn set_offering_level(&mut self, player: Entity, offering_id: u32, level: u32) {
        let record = OfferingRecord { level, ..OfferingRecord::default() };
        let offerings = self.world.get::<Offerings>(player);
        let mut offerings = offerings.cloned().unwrap_or_default();
        offerings.0.insert(offering_id, record);
        self.world.entity_mut(player).insert(offerings);
    }

    /// A later pack without the region search region rows.
    pub fn drop_region_search_regions(&mut self) {
        let mut tables = exploration_tables(false);
        tables.region_search_regions = Table::default();
        let mut pack = test_pack(false);
        pack.set_exploration(tables);
        self.world.insert_resource(GameData(Arc::new(pack)));
    }

    /// A later pack without the death region level rows.
    pub fn drop_death_region_levels(&mut self) {
        let mut tables = exploration_tables(false);
        tables.death_region_levels = Table::default();
        let mut pack = test_pack(false);
        pack.set_exploration(tables);
        self.world.insert_resource(GameData(Arc::new(pack)));
    }

    /// A guest with an empty save in the owner's world.
    pub fn add_guest(&mut self, uid: Uid) -> Entity {
        let save = SaveEnvelope::default();
        self.registry
            .restore_player(&mut self.world, uid, &save, WorldRole::Guest)
            .unwrap()
    }

    pub fn set_open_state(&mut self, id: u32, value: u32) {
        open_state::set(&mut self.world, self.player, OpenStateId(id), value);
        self.settle();
    }

    pub fn open_offerings(&mut self) {
        for id in OFFERING_OPEN_STATES {
            open_state::set(&mut self.world, self.player, OpenStateId(id), 1);
        }
        self.settle();
    }

    pub fn offer(&mut self, offering_id: u32) -> PlayerOfferingRsp {
        let req = PlayerOfferingReq { offering_id, ..PlayerOfferingReq::default() };
        let rsp = self.call(offering::on_offering, req);
        self.settle();

        rsp
    }

    pub fn take_offering_reward(
        &mut self,
        offering_id: u32,
        level: u32,
    ) -> TakeOfferingLevelRewardRsp {
        let req = TakeOfferingLevelRewardReq {
            offering_id,
            level,
            ..TakeOfferingLevelRewardReq::default()
        };
        let rsp = self.call(offering::on_take_level_reward, req);
        self.settle();

        rsp
    }

    pub fn events_of<T: Clone + Send + Sync + 'static>(&self) -> Vec<T> {
        self.world
            .get_resource::<Recorded<T>>()
            .map(|recorded| recorded.0.clone())
            .unwrap_or_default()
    }

    pub fn intents_of<T: Clone + Send + Sync + 'static>(&self) -> Vec<T> {
        self.events_of()
    }

    /// Installs `RegionalPlayHooks` that only record what the plays report.
    pub fn hear_plays(&mut self) {
        self.world.init_resource::<HeardPlays>();
        self.world.insert_resource(RegionalPlayHooks {
            status: hear_status,
            team_value: hear_team_value,
        });
    }

    pub fn heard_statuses(&self) -> Vec<PlayStatus> {
        self.world.resource::<HeardPlays>().statuses.clone()
    }

    /// The team SGVs the plays set since the last call, by name.
    pub fn take_team_values(&mut self) -> Vec<(String, f32)> {
        let mut heard = self.world.resource_mut::<HeardPlays>();
        std::mem::take(&mut heard.team_values)
    }

    pub fn cond_holds(&self, kind: CondKind, params: [u32; 2]) -> bool {
        cond::eval(&self.world, self.player, CondKey { kind, params })
    }

    pub fn meet_activity_cond(&mut self, activity_id: u32, cond_id: u32) {
        let mut met = self
            .world
            .get_resource_or_insert_with(MetActivityConds::default);
        met.0.insert((activity_id, cond_id));
    }

    pub fn open_activity(&mut self, activity_id: u32, schedule_id: u32) {
        let mut open = self
            .world
            .get_resource_or_insert_with(OpenActivities::default);
        open.0.insert(activity_id, schedule_id);
    }

    pub fn count(&self, item_id: ItemId) -> u32 {
        item::count(&self.world, self.player, item_id)
    }

    pub fn take_level(&mut self, level: u32) -> TakeCityReputationLevelRewardRsp {
        let req = TakeCityReputationLevelRewardReq {
            city_id: CITY,
            level,
            ..TakeCityReputationLevelRewardReq::default()
        };
        let rsp = self.call(reputation::on_take_level_reward, req);
        self.settle();

        rsp
    }

    pub fn take_explore(&mut self, ids: &[u32]) -> TakeCityReputationExploreRewardRsp {
        let req = TakeCityReputationExploreRewardReq {
            city_id: CITY,
            explore_id_list: ids.to_vec(),
            ..TakeCityReputationExploreRewardReq::default()
        };
        let rsp = self.call(reputation::on_take_explore_reward, req);
        self.settle();

        rsp
    }

    pub fn take_quest(&mut self, ids: &[u32]) -> TakeCityReputationParentQuestRsp {
        let req = TakeCityReputationParentQuestReq {
            city_id: CITY,
            parent_quest_list: ids.to_vec(),
            ..TakeCityReputationParentQuestReq::default()
        };
        let rsp = self.call(reputation::on_take_parent_quest_reward, req);
        self.settle();

        rsp
    }

    pub fn finish_target(&mut self, target: u32) {
        let id = WatcherId::new(WatcherKind::Investigation, target);
        open_shen_player_watcher::finish(&mut self.world, self.player, id);
        self.settle();
    }

    pub fn take_target(&mut self, target: u32) -> i32 {
        let req = TakeInvestigationTargetRewardReq {
            quest_id: target,
            ..TakeInvestigationTargetRewardReq::default()
        };
        let rsp = self.call(investigation::on_take_target_reward, req);
        self.settle();

        rsp.retcode
    }

    pub fn take_chapter(&mut self, id: u32) -> i32 {
        let req = TakeInvestigationRewardReq { id, ..TakeInvestigationRewardReq::default() };
        let rsp = self.call(investigation::on_take_reward, req);
        self.settle();

        rsp.retcode
    }

    pub fn monster_row(&self, id: u32) -> InvestigationMonsterRow {
        let data = self.world.resource::<GameData>().0.clone();
        data.exploration()
            .investigation_monsters
            .get(id)
            .unwrap()
            .clone()
    }

    pub fn settle(&mut self) {
        let report = settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
        assert!(report.tripped.is_none());
    }

    pub fn sent(&mut self) -> Vec<Packet> {
        self.world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| outbound.packet)
            .collect()
    }

    /// Every sent message of type `M`, decoded, in send order.
    pub fn sent_of<M: TryFrom<Packet>>(&mut self) -> Vec<M> {
        self.sent()
            .into_iter()
            .filter_map(|packet| M::try_from(packet).ok())
            .collect()
    }
}

#[derive(Resource, Default)]
struct HeardPlays {
    statuses: Vec<PlayStatus>,
    team_values: Vec<(String, f32)>,
}

fn hear_status(world: &mut World, _: Entity, status: PlayStatus) {
    world.resource_mut::<HeardPlays>().statuses.push(status);
}

fn hear_team_value(world: &mut World, _: Entity, name: &str, value: f32) {
    let mut heard = world.resource_mut::<HeardPlays>();
    heard.team_values.push((name.to_owned(), value));
}
