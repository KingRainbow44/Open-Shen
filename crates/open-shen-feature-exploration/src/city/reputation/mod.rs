//! City reputation: level and exp, and the level, explore and quest claims.

pub mod request;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::CondKind;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::basic::open_state;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::ActionReason;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::game::{
    ActionReasonType, CityReputationDataNotify, CityReputationExploreInfo, CityReputationHuntInfo,
    CityReputationInfo, CityReputationLevelupNotify, CityReputationQuestInfo,
    CityReputationRequestInfo, CityReputationRewardInfo, CityReputationRewardType,
    CityReputationSimpleInfo, GetCityReputationInfoReq, GetCityReputationInfoRsp,
    GetCityReputationMapInfoReq, GetCityReputationMapInfoRsp, ItemParam,
    TakeCityReputationExploreRewardReq, TakeCityReputationExploreRewardRsp,
    TakeCityReputationLevelRewardReq, TakeCityReputationLevelRewardRsp,
    TakeCityReputationParentQuestReq, TakeCityReputationParentQuestRsp,
};
use open_shen_resources::{EntranceCondType, ExplorationTables, ReputationEntrance, ResourcePack};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, MainQuestId, QuestId, Retcode};

use crate::city::reputation::request::RequestSlot;
use crate::natlan::tribal::{self, TribeId};
use crate::reward::{self, RewardPlan};
use crate::{
    CityId,
    city::explore,
    conds::{self, open_state as names},
    daily,
    open_world::hunting,
    send_to, watchers,
};

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Reputation(pub BTreeMap<CityId, CityReputation>);

/// A city starts at level 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CityReputation {
    pub level: u32,
    pub exp: u32,
    pub level_rewards: BTreeSet<u32>,
    pub parent_quest_rewards: BTreeSet<MainQuestId>,
    pub explore_rewards: BTreeSet<u32>,
    /// Keyed by request id, in the order the client lists them.
    pub requests: BTreeMap<u32, RequestSlot>,
    /// Request ids of past weeks, oldest first, which the draw leaves out.
    pub history: VecDeque<u32>,
    pub last_request_refresh: u32,
    /// Set by a refresh, cleared by an accept in this city.
    pub new_request: bool,
}

impl Default for CityReputation {
    fn default() -> Self {
        Self {
            level: 1,
            exp: 0,
            level_rewards: BTreeSet::new(),
            parent_quest_rewards: BTreeSet::new(),
            explore_rewards: BTreeSet::new(),
            requests: BTreeMap::new(),
            history: VecDeque::new(),
            last_request_refresh: 0,
            new_request: false,
        }
    }
}

/// Gives every city with level rows a record, then draws its requests.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let cities: BTreeSet<CityId> = data
        .exploration()
        .reputation_levels
        .iter()
        .map(|row| CityId(row.city_id))
        .collect();

    let mut entity = world.entity_mut(player);
    let mut reputation = entity.entry::<Reputation>().or_default().into_mut();
    for city in cities {
        reputation.0.entry(city).or_default();
    }

    request::refresh_all(world, player);
}

/// Draws the weekly requests on the daily reset and pays a city's exp item as exp.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    match &event.kind {
        PlayerEventKind::DailyRefresh { .. } => request::refresh_all(world, event.player),
        PlayerEventKind::ItemsObtained { items, .. } => {
            let data = world.resource::<GameData>().0.clone();
            for item in items {
                if let Some(city) = city_of_exp_item(&data, item.item_id) {
                    add_exp(world, event.player, city, item.count);
                }
            }
        }
        _ => {}
    }
}

pub fn level(world: &World, player: Entity, city: CityId) -> Option<u32> {
    let reputation = world.get::<Reputation>(player)?;
    reputation.0.get(&city).map(|record| record.level)
}

/// The city whose `virtualItemId` is `item`: granting it pays that city's exp.
pub(crate) fn city_of_exp_item(data: &ResourcePack, item: ItemId) -> Option<CityId> {
    data.exploration()
        .reputation_cities
        .iter()
        .find(|row| row.virtual_item_id == item)
        .map(|row| CityId(row.city_id))
}

/// Adds exp and levels the city up.
///
/// The last level keeps no exp past its row.
pub fn add_exp(world: &mut World, player: Entity, city: CityId, exp: u32) {
    let Some(mut record) = record(world, player, city) else {
        return;
    };

    if exp == 0 {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let old_level = record.level;
    record.exp = record.exp.saturating_add(exp);
    let levels = level_up(data.exploration(), city, &mut record);
    let open = check_open(world, player, city).is_ok();
    store(world, player, city, record);

    for level in levels {
        watchers::report_city_reputation_level(world, player, city, level);
        if !open {
            continue;
        }

        let notify = CityReputationLevelupNotify {
            city_id: city.0,
            level,
            ..CityReputationLevelupNotify::default()
        };
        send_to(world, player, notify);
    }

    let new_level = self::level(world, player, city).unwrap_or(old_level);
    if new_level > old_level {
        open_state::recheck(world, player, CondKind::CityReputationLevel);
    }
}

/// The levels reached, in order.
fn level_up(tables: &ExplorationTables, city: CityId, record: &mut CityReputation) -> Vec<u32> {
    let mut reached = Vec::new();
    let Some(mut row) = tables.reputation_levels.get((city.0, record.level)) else {
        return reached;
    };
    let max = max_level(tables, city);
    while record.exp >= row.next_level_exp && record.level < max {
        let Some(next) = tables.reputation_levels.get((city.0, record.level + 1)) else {
            break;
        };

        record.exp -= row.next_level_exp;
        record.level += 1;
        reached.push(record.level);
        row = next;
    }

    if record.level >= max && record.exp > row.next_level_exp {
        record.exp = row.next_level_exp;
    }

    reached
}

fn max_level(tables: &ExplorationTables, city: CityId) -> u32 {
    tables
        .reputation_levels
        .iter()
        .filter(|row| row.city_id == city.0)
        .map(|row| row.level)
        .max()
        .unwrap_or(0)
}

/// Fails unless the city's open state is on.
pub(crate) fn check_open(world: &World, player: Entity, city: CityId) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .exploration()
        .reputation_cities
        .get(city.0)
        .ok_or(Retcode::FAIL)?;
    if !names::is_open(world, player, &row.open_state) {
        return Err(Retcode::CITY_REPUTATION_NOT_OPEN);
    }

    Ok(())
}

/// Whether the entrance is open.
///
/// A city with no row for it has it open.
pub(crate) fn is_entrance_open(
    world: &World,
    player: Entity,
    city: CityId,
    entrance: ReputationEntrance,
) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data
        .exploration()
        .reputation_entrances
        .get((city.0, entrance))
    else {
        return true;
    };
    let city_level = level(world, player, city).unwrap_or(0);
    let player_level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);

    row.cond_vec.iter().all(|cond| match cond.kind {
        EntranceCondType::Quest => conds::quest_finished(world, player, QuestId(cond.param1)),
        EntranceCondType::ReputationLevel => city_level >= cond.param1,
        EntranceCondType::PlayerLevel => player_level >= cond.param1,
        EntranceCondType::TribalReputationLevel
        | EntranceCondType::None
        | EntranceCondType::Unknown => false,
    })
}

pub(crate) fn record(world: &World, player: Entity, city: CityId) -> Option<CityReputation> {
    world.get::<Reputation>(player)?.0.get(&city).cloned()
}

pub(crate) fn store(world: &mut World, player: Entity, city: CityId, record: CityReputation) {
    let mut entity = world.entity_mut(player);
    let mut reputation = entity.entry::<Reputation>().or_default().into_mut();
    reputation.0.insert(city, record);
}

fn city_parent_quests(tables: &ExplorationTables, city: CityId) -> Vec<MainQuestId> {
    tables
        .reputation_quests
        .iter()
        .filter(|row| row.city_id == city.0)
        .map(|row| row.parent_quest_id)
        .collect()
}

/// The four rewards a city can wait on.
///
/// 7.2's map reply lists each one apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum RewardKind {
    Level,
    Quest,
    Explore,
    Hunting,
}

impl RewardKind {
    const fn proto(self) -> CityReputationRewardType {
        match self {
            Self::Level => CityReputationRewardType::LEVEL,
            Self::Quest => CityReputationRewardType::QUEST,
            Self::Explore => CityReputationRewardType::EXPLORE,
            Self::Hunting => CityReputationRewardType::HUNTING,
        }
    }
}

/// The reached level, quest, explore or bounty rewards not yet taken.
fn waiting_rewards(
    world: &World,
    player: Entity,
    city: CityId,
    record: &CityReputation,
) -> BTreeSet<RewardKind> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let mut waiting = BTreeSet::new();

    if (1..=record.level).any(|level| !record.level_rewards.contains(&level)) {
        waiting.insert(RewardKind::Level);
    }

    let quests = city_parent_quests(tables, city);
    let quest_waiting = quests.iter().any(|main| {
        conds::parent_quest_finished(world, player, *main)
            && !record.parent_quest_rewards.contains(main)
    });
    if quest_waiting {
        waiting.insert(RewardKind::Quest);
    }

    let percent = explore::city_explore_percent(world, player, city);
    let explore_waiting = tables.reputation_explores.iter().any(|row| {
        row.city_id == city.0
            && percent >= row.explore_progress
            && !record.explore_rewards.contains(&row.explore_id)
    });
    if explore_waiting {
        waiting.insert(RewardKind::Explore);
    }

    if hunting::has_reward(world, player, city) {
        waiting.insert(RewardKind::Hunting);
    }

    waiting
}

/// One entry per kind some city or Natlan tribe waits on, each list in id order.
fn reward_info_list(
    cities: &BTreeMap<CityId, BTreeSet<RewardKind>>,
    tribes: &BTreeMap<TribeId, BTreeSet<RewardKind>>,
) -> Vec<CityReputationRewardInfo> {
    let mut entries = BTreeMap::new();
    for (city, kinds) in cities {
        for &kind in kinds {
            reward_entry(&mut entries, kind)
                .reward_city_list
                .push(city.0);
        }
    }
    for (tribe, kinds) in tribes {
        for &kind in kinds {
            reward_entry(&mut entries, kind)
                .reward_tribe_list
                .push(tribe.0);
        }
    }

    entries.into_values().collect()
}

fn reward_entry(
    entries: &mut BTreeMap<RewardKind, CityReputationRewardInfo>,
    kind: RewardKind,
) -> &mut CityReputationRewardInfo {
    entries
        .entry(kind)
        .or_insert_with(|| CityReputationRewardInfo {
            r#type: kind.proto(),
            ..CityReputationRewardInfo::default()
        })
}

pub(crate) fn in_own_world(world: &World, player: Entity) -> bool {
    WorldFacts::of(world, player).in_own_world
}

pub(crate) fn next_refresh_secs(world: &World) -> u32 {
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let next = daily::next_week_start(now, rules);

    u32::try_from(next.0 / 1000).unwrap_or(u32::MAX)
}

/// The client's view of one city.
fn info(world: &mut World, player: Entity, city: CityId) -> Result<CityReputationInfo, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    if is_tribe_city(data.exploration(), city) {
        return Ok(tribe_city_info());
    }

    check_open(world, player, city)?;
    let request_open = is_entrance_open(world, player, city, ReputationEntrance::Request);
    if request_open {
        request::try_refresh(world, player, city);
    }

    let record = record(world, player, city).ok_or(Retcode::FAIL)?;
    let quest_info = quest_info(world, player, city, &record, data.exploration());

    let mut next_refresh_time = 0;
    if request_open {
        next_refresh_time = next_refresh_secs(world);
    }
    let request_info = request::request_info(&record, request_open);

    let explore_info = explore_info(world, player, city, &record);

    let hunter_open = is_entrance_open(world, player, city, ReputationEntrance::Hunter);
    if hunter_open && next_refresh_time == 0 {
        next_refresh_time = next_refresh_secs(world);
    }
    let hunt_info = CityReputationHuntInfo {
        is_open: hunter_open,
        cur_week_finish_num: hunting::week_finished_num(world, player),
        has_reward: hunting::has_reward(world, player, city),
        ..CityReputationHuntInfo::default()
    };

    Ok(CityReputationInfo {
        level: record.level,
        exp: record.exp,
        taken_level_reward_list: record.level_rewards.iter().copied().collect(),
        quest_info: Some(quest_info),
        request_info: Some(request_info),
        explore_info: Some(explore_info),
        hunt_info: Some(hunt_info),
        next_refresh_time,
        total_accept_request_num: request::accepted_num(world, player),
        ..CityReputationInfo::default()
    })
}

fn quest_info(
    world: &World,
    player: Entity,
    city: CityId,
    record: &CityReputation,
    tables: &ExplorationTables,
) -> CityReputationQuestInfo {
    let quest_open = is_entrance_open(world, player, city, ReputationEntrance::Quest);
    let mut quest_info = CityReputationQuestInfo {
        is_open: quest_open,
        ..CityReputationQuestInfo::default()
    };
    if quest_open {
        quest_info.taken_parent_quest_reward_list = record
            .parent_quest_rewards
            .iter()
            .map(|main| main.0)
            .collect();
        quest_info.finished_parent_quest_list = city_parent_quests(tables, city)
            .into_iter()
            .filter(|main| conds::parent_quest_finished(world, player, *main))
            .map(|main| main.0)
            .collect();
    }

    quest_info
}

fn explore_info(
    world: &World,
    player: Entity,
    city: CityId,
    record: &CityReputation,
) -> CityReputationExploreInfo {
    let explore_open = is_entrance_open(world, player, city, ReputationEntrance::Explore);
    let mut explore_info = CityReputationExploreInfo {
        is_open: explore_open,
        ..CityReputationExploreInfo::default()
    };
    if explore_open {
        explore_info.taken_explore_reward_list = record.explore_rewards.iter().copied().collect();
        explore_info.explore_percent = explore::city_explore_percent(world, player, city);
    }

    explore_info
}

/// Natlan: tribes and no city row. The 7.2 client asks its info anyway and reads every page.
fn is_tribe_city(tables: &ExplorationTables, city: CityId) -> bool {
    let has_tribes = tables.tribes.iter().any(|row| row.city_id == city.0);

    has_tribes && tables.reputation_cities.get(city.0).is_none()
}

fn tribe_city_info() -> CityReputationInfo {
    CityReputationInfo {
        quest_info: Some(CityReputationQuestInfo::default()),
        request_info: Some(CityReputationRequestInfo::default()),
        explore_info: Some(CityReputationExploreInfo::default()),
        hunt_info: Some(CityReputationHuntInfo::default()),
        ..CityReputationInfo::default()
    }
}

pub(crate) fn on_get_info(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetCityReputationInfoReq,
) -> GetCityReputationInfoRsp {
    let city = CityId(req.city_id);
    let result = if !in_own_world(world, ctx.player) {
        Err(Retcode::NOT_IN_SELF_SCENE)
    } else {
        info(world, ctx.player, city)
    };

    match result {
        Ok(info) => GetCityReputationInfoRsp {
            city_id: city.0,
            city_reputation_info: Some(info),
            ..GetCityReputationInfoRsp::default()
        },
        Err(retcode) => GetCityReputationInfoRsp {
            city_id: city.0,
            retcode: retcode.0,
            ..GetCityReputationInfoRsp::default()
        },
    }
}

/// Lists the cities waiting on a reward.
///
/// Requests are new only while every open board is.
pub(crate) fn on_get_map_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetCityReputationMapInfoReq,
) -> GetCityReputationMapInfoRsp {
    let mut rsp = GetCityReputationMapInfoRsp::default();
    if !in_own_world(world, ctx.player) {
        return rsp;
    }

    let player = ctx.player;
    let (mut open_boards, mut new_boards) = (0, 0);
    let mut waiting = BTreeMap::new();
    let records = world.get::<Reputation>(player).cloned().unwrap_or_default();
    for (&city, record) in &records.0 {
        if check_open(world, player, city).is_err() {
            continue;
        }

        let kinds = waiting_rewards(world, player, city, record);
        if !kinds.is_empty() {
            rsp.reward_city_list.push(city.0);
            waiting.insert(city, kinds);
        }

        request::try_refresh(world, player, city);
        if is_entrance_open(world, player, city, ReputationEntrance::Request) {
            open_boards += 1;
            if self::record(world, player, city).is_some_and(|record| record.new_request) {
                new_boards += 1;
            }
        }

        if is_entrance_open(world, player, city, ReputationEntrance::Hunter) {
            rsp.unlock_hunting_city_list.push(city.0);
        }
    }

    rsp.is_new_request = open_boards > 0 && new_boards == open_boards;
    rsp.is_new_hunting = !rsp.unlock_hunting_city_list.is_empty() && hunting::is_new(world, player);

    let tribes = tribal::waiting_by_tribe(world, player);
    rsp.reward_info_list = reward_info_list(&waiting, &tribes);

    rsp
}

/// Takes a level reward.
///
/// There is no entrance check.
fn take_level_reward(
    world: &mut World,
    player: Entity,
    city: CityId,
    level: u32,
) -> Result<RewardPlan, Retcode> {
    check_open(world, player, city)?;
    let mut record = record(world, player, city).ok_or(Retcode::FAIL)?;
    if record.level_rewards.contains(&level) {
        return Err(Retcode::CITY_REPUTATION_LEVEL_TAKEN);
    }
    if record.level < level {
        return Err(Retcode::CITY_REPUTATION_LEVEL_NOT_REACH);
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data
        .exploration()
        .reputation_levels
        .get((city.0, level))
        .ok_or(Retcode::FAIL)?;
    let reason = ActionReason::limited(
        ActionReasonType::CITY_REPUTATION_LEVEL,
        ItemLimitType::CITY_REPUTATION_LEVEL,
    );
    let plan = reward::check(world, player, row.reward_id, reason)?;

    record.level_rewards.insert(level);
    store(world, player, city, record);
    reward::pay(world, player, &plan);

    Ok(plan)
}

pub(crate) fn on_take_level_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeCityReputationLevelRewardReq,
) -> TakeCityReputationLevelRewardRsp {
    let mut rsp = TakeCityReputationLevelRewardRsp {
        city_id: req.city_id,
        level: req.level,
        ..TakeCityReputationLevelRewardRsp::default()
    };

    let result = if in_own_world(world, ctx.player) {
        take_level_reward(world, ctx.player, CityId(req.city_id), req.level)
    } else {
        Err(Retcode::NOT_IN_SELF_SCENE)
    };

    match result {
        Ok(plan) => rsp.item_list = plan.item_list(),
        Err(retcode) => rsp.retcode = retcode.0,
    }

    rsp
}

/// Takes an explore reward once its progress is reached.
fn take_explore_reward(
    world: &mut World,
    player: Entity,
    city: CityId,
    explore_id: u32,
) -> Result<RewardPlan, Retcode> {
    check_open(world, player, city)?;
    if !is_entrance_open(world, player, city, ReputationEntrance::Explore) {
        return Err(Retcode::CITY_REPUTATION_ENTRANCE_NOT_OPEN);
    }

    let mut record = record(world, player, city).ok_or(Retcode::FAIL)?;
    if record.explore_rewards.contains(&explore_id) {
        return Err(Retcode::CITY_REPUTATION_TAKEN_EXPLORE_REWARD);
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data
        .exploration()
        .reputation_explores
        .get(explore_id)
        .filter(|row| row.city_id == city.0)
        .ok_or(Retcode::FAIL)?;
    if explore::city_explore_percent(world, player, city) < row.explore_progress {
        return Err(Retcode::CITY_REPUTATION_EXPLORE_NOT_REACH);
    }

    let reason = ActionReason::limited(
        ActionReasonType::CITY_REPUTATION_EXPLORE,
        ItemLimitType::CITY_REPUTATION_EXPLORE,
    );
    let plan = reward::check(world, player, row.reward_id, reason)?;

    record.explore_rewards.insert(explore_id);
    store(world, player, city, record);
    reward::pay(world, player, &plan);

    Ok(plan)
}

pub(crate) fn on_take_explore_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeCityReputationExploreRewardReq,
) -> TakeCityReputationExploreRewardRsp {
    let city = CityId(req.city_id);
    let (taken, items, retcode) =
        take_each(world, ctx.player, &req.explore_id_list, |world, id| {
            take_explore_reward(world, ctx.player, city, id)
        });

    TakeCityReputationExploreRewardRsp {
        city_id: req.city_id,
        explore_id_list: taken,
        item_list: items,
        retcode: retcode.0,
        ..TakeCityReputationExploreRewardRsp::default()
    }
}

/// Takes a parent quest reward once the quest is finished.
fn take_parent_quest_reward(
    world: &mut World,
    player: Entity,
    city: CityId,
    main: MainQuestId,
) -> Result<RewardPlan, Retcode> {
    check_open(world, player, city)?;
    if !is_entrance_open(world, player, city, ReputationEntrance::Quest) {
        return Err(Retcode::CITY_REPUTATION_ENTRANCE_NOT_OPEN);
    }

    let mut record = record(world, player, city).ok_or(Retcode::FAIL)?;
    if record.parent_quest_rewards.contains(&main) {
        return Err(Retcode::CITY_REPUTATION_PARENT_QUEST_TAKEN);
    }
    if !conds::parent_quest_finished(world, player, main) {
        return Err(Retcode::CITY_REPUTATION_PARENT_QUEST_UNFINISH);
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data
        .exploration()
        .reputation_quests
        .get(main)
        .filter(|row| row.city_id == city.0)
        .ok_or(Retcode::FAIL)?;
    let reason = ActionReason::limited(
        ActionReasonType::CITY_REPUTATION_QUEST,
        ItemLimitType::CITY_REPUTATION_QUEST,
    );
    let plan = reward::check(world, player, row.reward_id, reason)?;

    record.parent_quest_rewards.insert(main);
    store(world, player, city, record);
    reward::pay(world, player, &plan);

    Ok(plan)
}

pub(crate) fn on_take_parent_quest_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeCityReputationParentQuestReq,
) -> TakeCityReputationParentQuestRsp {
    let city = CityId(req.city_id);
    let (taken, items, retcode) =
        take_each(world, ctx.player, &req.parent_quest_list, |world, id| {
            take_parent_quest_reward(world, ctx.player, city, MainQuestId(id))
        });

    TakeCityReputationParentQuestRsp {
        city_id: req.city_id,
        parent_quest_list: taken,
        item_list: items,
        retcode: retcode.0,
        ..TakeCityReputationParentQuestRsp::default()
    }
}

type Taken = (Vec<u32>, Vec<ItemParam>, Retcode);

/// The claim loop: success if any id paid, else the last refusal.
pub(crate) fn take_each(
    world: &mut World,
    player: Entity,
    ids: &[u32],
    mut take: impl FnMut(&mut World, u32) -> Result<RewardPlan, Retcode>,
) -> Taken {
    if ids.is_empty() {
        return (Vec::new(), Vec::new(), Retcode::FAIL);
    }

    if !in_own_world(world, player) {
        return (Vec::new(), Vec::new(), Retcode::NOT_IN_SELF_SCENE);
    }

    let mut taken = Vec::new();
    let mut merged: BTreeMap<ItemId, u32> = BTreeMap::new();
    let mut last_refusal = Retcode::FAIL;
    for &id in ids {
        match take(world, id) {
            Ok(plan) => {
                taken.push(id);
                for line in plan.shown {
                    let count = merged.entry(line.item).or_default();
                    *count = count.saturating_add(line.count);
                }
            }
            Err(retcode) => last_refusal = retcode,
        }
    }

    let retcode = if taken.is_empty() {
        last_refusal
    } else {
        Retcode::SUCC
    };
    let shown = RewardPlan {
        shown: merged
            .into_iter()
            .map(|(item, count)| ItemCount { item, count })
            .collect(),
        ..RewardPlan::default()
    };

    (taken, shown.item_list(), retcode)
}

/// Sends every city's level, open or not.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let records = world.get::<Reputation>(player).cloned().unwrap_or_default();
    let simple_info_list = records
        .0
        .iter()
        .map(|(city, record)| CityReputationSimpleInfo {
            city_id: city.0,
            level: record.level,
            ..CityReputationSimpleInfo::default()
        })
        .collect();
    let notify = CityReputationDataNotify {
        simple_info_list,
        ..CityReputationDataNotify::default()
    };

    send_to(world, player, notify);
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{self, ActionReason};

    use super::*;
    use crate::testing::*;

    fn city() -> CityId {
        CityId(CITY)
    }

    #[test]
    fn login_gives_every_city_with_levels_a_level_1_record() {
        let harness = Harness::new();
        let reputation = harness.world.get::<Reputation>(harness.player).unwrap();
        assert_eq!(reputation.0.keys().copied().collect::<Vec<_>>(), [city()]);
        assert_eq!(reputation.0[&city()], CityReputation::default());
    }

    #[test]
    fn exp_levels_up_through_next_level_exp_and_notifies_an_open_city() {
        let mut harness = Harness::new();
        harness.open_city();

        add_exp(&mut harness.world, harness.player, city(), 250);

        let record = &harness.world.get::<Reputation>(harness.player).unwrap().0[&city()];
        assert_eq!((record.level, record.exp), (3, 50));
        let levels: Vec<u32> = harness
            .sent_of::<CityReputationLevelupNotify>()
            .iter()
            .map(|notify| notify.level)
            .collect();
        assert_eq!(levels, [2, 3]);
    }

    #[test]
    fn exp_past_the_last_level_is_clamped_to_its_row() {
        let mut harness = Harness::new();

        add_exp(&mut harness.world, harness.player, city(), 10_000);

        let record = &harness.world.get::<Reputation>(harness.player).unwrap().0[&city()];
        assert_eq!((record.level, record.exp), (4, 0));
        assert!(harness.sent_of::<CityReputationLevelupNotify>().is_empty());
    }

    #[test]
    fn the_city_reputation_level_cond_reads_the_city_level() {
        let mut harness = Harness::new();
        add_exp(&mut harness.world, harness.player, city(), 100);

        assert!(harness.cond_holds(CondKind::CityReputationLevel, [CITY, 2]));
        assert!(!harness.cond_holds(CondKind::CityReputationLevel, [CITY, 3]));
        assert!(!harness.cond_holds(CondKind::CityReputationLevel, [99, 1]));
    }

    #[test]
    fn a_closed_city_refuses_its_level_reward() {
        let mut harness = Harness::new();
        let rsp = harness.take_level(1);

        assert_eq!(rsp.retcode, Retcode::CITY_REPUTATION_NOT_OPEN.0);
    }

    #[test]
    fn a_level_reward_needs_the_level_and_pays_once() {
        let mut harness = Harness::new();
        harness.open_city();

        let early = harness.take_level(2);
        let first = harness.take_level(1);
        let again = harness.take_level(1);

        assert_eq!(early.retcode, Retcode::CITY_REPUTATION_LEVEL_NOT_REACH.0);
        assert_eq!(first.retcode, 0);
        assert_eq!(first.item_list.len(), 1);
        assert_eq!(harness.count(GEM), LEVEL_1_GEMS);
        assert_eq!(again.retcode, Retcode::CITY_REPUTATION_LEVEL_TAKEN.0);
        assert_eq!(harness.count(GEM), LEVEL_1_GEMS);
    }

    #[test]
    fn explore_reward_needs_the_exploration_percent() {
        let mut harness = Harness::new();
        harness.open_city();

        let early = harness.take_explore(&[EXPLORE_20]);
        explore::add_points(&mut harness.world, harness.player, AREA_1, 25);
        let reached = harness.take_explore(&[EXPLORE_20]);
        let again = harness.take_explore(&[EXPLORE_20]);

        assert_eq!(early.retcode, Retcode::CITY_REPUTATION_EXPLORE_NOT_REACH.0);
        assert_eq!(reached.retcode, 0);
        assert_eq!(reached.explore_id_list, [EXPLORE_20]);
        assert_eq!(
            again.retcode,
            Retcode::CITY_REPUTATION_TAKEN_EXPLORE_REWARD.0
        );
    }

    #[test]
    fn a_reward_paying_city_exp_raises_the_city_instead_of_the_bag() {
        let mut harness = Harness::new();
        harness.open_city();
        explore::add_points(&mut harness.world, harness.player, AREA_1, 25);

        let rsp = harness.take_explore(&[EXPLORE_20]);

        let record = &harness.world.get::<Reputation>(harness.player).unwrap().0[&city()];
        assert_eq!((record.level, record.exp), (2, 50));
        assert_eq!(harness.count(GEM), EXPLORE_GEMS);
        let shown: Vec<_> = rsp.item_list.iter().map(|line| line.item_id).collect();
        assert_eq!(shown, [CITY_EXP_ITEM.0, GEM.0]);
    }

    #[test]
    fn granting_a_city_s_virtual_item_adds_that_city_s_exp() {
        let mut harness = Harness::new();
        let exp = [ItemCount { item: CITY_EXP_ITEM, count: 150 }];
        let reason = ActionReason::new(ActionReasonType::GM);

        assert_eq!(
            item::check_grant(&mut harness.world, harness.player, &exp, reason),
            Ok(())
        );
        item::grant(&mut harness.world, harness.player, &exp, reason);
        harness.settle();

        let record = &harness.world.get::<Reputation>(harness.player).unwrap().0[&city()];
        assert_eq!((record.level, record.exp), (2, 50));
    }

    #[test]
    fn a_parent_quest_reward_needs_its_quest_finished() {
        let mut harness = Harness::new();
        harness.open_city();

        let unfinished = harness.take_quest(&[PARENT_QUEST]);
        harness.finish_parent_quest(PARENT_QUEST);
        let finished = harness.take_quest(&[PARENT_QUEST]);
        let again = harness.take_quest(&[PARENT_QUEST]);

        assert_eq!(
            unfinished.retcode,
            Retcode::CITY_REPUTATION_PARENT_QUEST_UNFINISH.0
        );
        assert_eq!(finished.retcode, 0);
        assert_eq!(finished.parent_quest_list, [PARENT_QUEST]);
        assert_eq!(again.retcode, Retcode::CITY_REPUTATION_PARENT_QUEST_TAKEN.0);
    }

    #[test]
    fn a_closed_entrance_refuses_its_claims() {
        let mut harness = Harness::new();
        harness.open_city();
        harness.close_entrances();
        explore::add_points(&mut harness.world, harness.player, AREA_1, 25);

        let rsp = harness.take_explore(&[EXPLORE_20]);

        assert_eq!(rsp.retcode, Retcode::CITY_REPUTATION_ENTRANCE_NOT_OPEN.0);
    }

    #[test]
    fn the_info_shows_level_exp_claims_and_the_explore_percent() {
        let mut harness = Harness::new();
        harness.open_city();
        add_exp(&mut harness.world, harness.player, city(), 30);
        explore::add_points(&mut harness.world, harness.player, AREA_1, 25);
        harness.take_level(1);

        let req = GetCityReputationInfoReq {
            city_id: CITY,
            ..GetCityReputationInfoReq::default()
        };
        let rsp = harness.call(on_get_info, req);

        let info = rsp.city_reputation_info.unwrap();
        assert_eq!((rsp.retcode, rsp.city_id), (0, CITY));
        assert_eq!((info.level, info.exp), (1, 30));
        assert_eq!(info.taken_level_reward_list, [1]);
        let explore = info.explore_info.unwrap();
        assert!(explore.is_open);
        assert_eq!(explore.explore_percent, 20);
        assert!(info.quest_info.unwrap().is_open);
        assert!(!info.request_info.unwrap().is_open);
        assert_eq!(info.next_refresh_time, 0);
    }

    #[test]
    fn a_tribe_city_answers_its_info_with_every_page_closed() {
        let mut harness = Harness::new();
        let req =
            |city_id| GetCityReputationInfoReq { city_id, ..GetCityReputationInfoReq::default() };

        let tribal = harness.call(on_get_info, req(TRIBE_CITY));
        let unknown = harness.call(on_get_info, req(99));

        assert_eq!((tribal.retcode, tribal.city_id), (0, TRIBE_CITY));
        let info = tribal.city_reputation_info.unwrap();
        assert!(!info.explore_info.unwrap().is_open);
        assert!(!info.quest_info.unwrap().is_open);
        assert!(!info.request_info.unwrap().is_open);
        assert!(!info.hunt_info.unwrap().is_open);
        assert_eq!(unknown.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn the_map_info_lists_a_city_with_an_unclaimed_level_reward() {
        let mut harness = Harness::new();
        let closed = harness.call(on_get_map_info, Default::default());
        harness.open_city();

        let open = harness.call(on_get_map_info, Default::default());
        harness.take_level(1);
        let claimed = harness.call(on_get_map_info, Default::default());

        assert!(closed.reward_city_list.is_empty());
        assert_eq!(open.reward_city_list, [CITY]);
        assert!(claimed.reward_city_list.is_empty());
    }

    #[test]
    fn waiting_rewards_names_each_kind_of_reward_apart() {
        let mut harness = Harness::new();
        harness.open_city();
        let waiting = |harness: &Harness| {
            let record = record(&harness.world, harness.player, city()).unwrap();
            waiting_rewards(&harness.world, harness.player, city(), &record)
        };

        let level_only = waiting(&harness);
        harness.take_level(1);
        explore::add_points(&mut harness.world, harness.player, AREA_1, 25);
        let explore_only = waiting(&harness);

        assert_eq!(level_only, BTreeSet::from([RewardKind::Level]));
        assert_eq!(explore_only, BTreeSet::from([RewardKind::Explore]));
    }

    #[test]
    fn reward_info_list_gives_each_waiting_kind_its_cities() {
        let waiting = BTreeMap::from([
            (CityId(2), BTreeSet::from([RewardKind::Explore])),
            (
                CityId(1),
                BTreeSet::from([RewardKind::Hunting, RewardKind::Level, RewardKind::Explore]),
            ),
        ]);
        let entries: Vec<_> = reward_info_list(&waiting, &BTreeMap::new())
            .into_iter()
            .map(|entry| {
                (
                    entry.r#type,
                    entry.reward_city_list,
                    entry.reward_tribe_list,
                )
            })
            .collect();

        assert_eq!(
            entries,
            [
                (CityReputationRewardType::LEVEL, vec![1], vec![]),
                (CityReputationRewardType::EXPLORE, vec![1, 2], vec![]),
                (CityReputationRewardType::HUNTING, vec![1], vec![]),
            ]
        );
    }

    #[test]
    fn reward_info_list_lists_tribes_beside_cities_under_each_kind() {
        let cities = BTreeMap::from([(CityId(1), BTreeSet::from([RewardKind::Level]))]);
        let tribes = BTreeMap::from([
            (
                TribeId(3),
                BTreeSet::from([RewardKind::Quest, RewardKind::Level]),
            ),
            (TribeId(1), BTreeSet::from([RewardKind::Level])),
        ]);
        let entries: Vec<_> = reward_info_list(&cities, &tribes)
            .into_iter()
            .map(|entry| {
                (
                    entry.r#type,
                    entry.reward_city_list,
                    entry.reward_tribe_list,
                )
            })
            .collect();

        assert_eq!(
            entries,
            [
                (CityReputationRewardType::LEVEL, vec![1], vec![1, 3]),
                (CityReputationRewardType::QUEST, vec![], vec![3]),
            ]
        );
    }

    #[test]
    fn reward_info_list_is_empty_when_no_city_or_tribe_waits() {
        assert!(reward_info_list(&BTreeMap::new(), &BTreeMap::new()).is_empty());
    }

    #[test]
    fn the_map_info_lists_an_unclaimed_level_reward_under_the_level_entry() {
        let mut harness = Harness::new();
        harness.open_city();

        let rsp = harness.call(on_get_map_info, Default::default());

        assert_eq!(rsp.reward_info_list.len(), 1);
        let entry = &rsp.reward_info_list[0];
        assert_eq!(entry.r#type, CityReputationRewardType::LEVEL);
        assert_eq!(entry.reward_city_list, [CITY]);
    }

    #[test]
    fn the_map_info_lists_a_tribe_s_unclaimed_level_reward_in_the_tribe_list() {
        let mut harness = Harness::new();
        tribal::add_exp(&mut harness.world, harness.player, TribeId(TRIBE), 100);

        let rsp = harness.call(on_get_map_info, Default::default());

        assert_eq!(rsp.reward_info_list.len(), 1);
        let entry = &rsp.reward_info_list[0];
        assert_eq!(entry.r#type, CityReputationRewardType::LEVEL);
        assert!(entry.reward_city_list.is_empty());
        assert_eq!(entry.reward_tribe_list, [TRIBE]);
    }

    #[test]
    fn the_login_notify_lists_every_city_level() {
        let mut harness = Harness::new();

        notify_all(&mut harness.world, harness.player);

        let notify = harness.sent_of::<CityReputationDataNotify>();
        assert_eq!(notify.len(), 1);
        assert_eq!(notify[0].simple_info_list[0].city_id, CITY);
        assert_eq!(notify[0].simple_info_list[0].level, 1);
    }
}
