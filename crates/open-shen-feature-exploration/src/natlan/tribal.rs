//! Natlan's tribal reputation, built from the 7.2 data on the city reputation rules.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::CondKind;
use open_shen_player_core::basic::is_open as is_state_open;
use open_shen_player_core::basic::open_state;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_proto::game::{
    ActionReasonType, GetCityTribalReputationInfoReq, GetCityTribalReputationInfoRsp,
    GetTribalReputationInfoReq, GetTribalReputationInfoRsp, TakeCityReputationTotalRewardReq,
    TakeCityReputationTotalRewardRsp, TakeTribalReputationExploreRewardReq,
    TakeTribalReputationExploreRewardRsp, TakeTribalReputationLevelRewardReq,
    TakeTribalReputationLevelRewardRsp, TakeTribalReputationParentQuestReq,
    TakeTribalReputationParentQuestRsp, TribalReputationDataNotify, TribalReputationExpNotify,
    TribalReputationExploreInfo, TribalReputationHuntInfo, TribalReputationInfo,
    TribalReputationQuestInfo, TribalReputationSimpleInfo,
};
use open_shen_resources::{EntranceCondType, ExplorationTables, ReputationEntrance, ResourcePack};
use open_shen_types::{ItemCount, ItemId, MainQuestId, Retcode};
use tracing::warn;

use crate::city::explore::{self, AreaExplore};
use crate::city::reputation::{self, RewardKind, in_own_world};
use crate::reward::{self, RewardPlan};
use crate::{
    CityId,
    conds::{self, open_state as names},
    send_to,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TribeId(pub u32);

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Tribes(pub BTreeMap<TribeId, TribeReputation>);

/// A tribe starts at level 0, the first `TribalReputationLevel` row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TribeReputation {
    pub level: u32,
    pub exp: u32,
    pub level_rewards: BTreeSet<u32>,
    pub explore_rewards: BTreeSet<u32>,
    pub parent_quest_rewards: BTreeSet<MainQuestId>,
}

/// `ReputationCityTotalReward` row ids taken, every city's together.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct TakenTotalRewards(pub BTreeSet<u32>);

/// One `warn!` per tribe open state the 7.2 data names but no known id backs.
pub(crate) fn warn_unresolved(world: &mut World) {
    let data = world.resource::<GameData>().0.clone();
    for row in data.exploration().tribes.iter() {
        if !row.open_state.is_empty() && names::by_name(&row.open_state).is_none() {
            warn!(
                "tribe {}: open state {} has no known id; the tribe counts as open",
                row.tribe_id, row.open_state
            );
        }
    }
}

pub(crate) fn on_login(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let mut entity = world.entity_mut(player);
    let mut tribes = entity.entry::<Tribes>().or_default().into_mut();
    for row in data.exploration().tribes.iter() {
        tribes.0.entry(TribeId(row.tribe_id)).or_default();
    }
}

/// The tribe whose `virtualItemId` is `item`: obtaining it pays that tribe's exp.
pub(crate) fn tribe_of_exp_item(data: &ResourcePack, item: ItemId) -> Option<TribeId> {
    data.exploration()
        .tribes
        .iter()
        .find(|row| row.virtual_item_id == item)
        .map(|row| TribeId(row.tribe_id))
}

/// The exp feed: every tribe exp item obtained, from any source.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemsObtained { items, .. } = &event.kind else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    for item in items {
        if let Some(tribe) = tribe_of_exp_item(&data, item.item_id) {
            add_exp(world, event.player, tribe, item.count);
        }
    }
}

/// Adds exp and levels the tribe up.
///
/// A closed tribe stores the exp silently.
pub fn add_exp(world: &mut World, player: Entity, tribe: TribeId, exp: u32) {
    let Some(mut record) = record(world, player, tribe) else {
        return;
    };

    if exp == 0 {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let before = (record.level, record.exp);
    let was_last = is_last_level(tables, tribe, &record);

    record.exp = record.exp.saturating_add(exp);
    level_up(tables, tribe, &mut record);
    let is_last = is_last_level(tables, tribe, &record);

    let notify = TribalReputationExpNotify {
        tribe_id: tribe.0,
        level: record.level,
        exp: record.exp,
        old_level: before.0,
        ..TribalReputationExpNotify::default()
    };

    let changed = (record.level, record.exp) != before;
    let open = check_open(world, player, tribe).is_ok();
    store(world, player, tribe, record);

    if changed && open {
        send_to(world, player, notify);
    }

    if is_last && !was_last {
        open_state::recheck(world, player, CondKind::TribalReputationFinishNum);
    }
}

fn level_up(tables: &ExplorationTables, tribe: TribeId, record: &mut TribeReputation) {
    let Some(mut row) = tables.tribe_levels.get((tribe.0, record.level)) else {
        return;
    };

    let max = max_level(tables, tribe);
    while record.exp >= row.next_level_exp && record.level < max {
        let Some(next) = tables.tribe_levels.get((tribe.0, record.level + 1)) else {
            break;
        };

        record.exp -= row.next_level_exp;
        record.level += 1;
        row = next;
    }

    if record.level >= max && record.exp > row.next_level_exp {
        record.exp = row.next_level_exp;
    }
}

/// A tribe with no level rows never counts as finished.
fn is_last_level(tables: &ExplorationTables, tribe: TribeId, record: &TribeReputation) -> bool {
    let has_rows = tables.tribe_levels.contains((tribe.0, 0));
    has_rows && record.level >= max_level(tables, tribe)
}

fn max_level(tables: &ExplorationTables, tribe: TribeId) -> u32 {
    tables
        .tribe_levels
        .iter()
        .filter(|row| row.tribe_id == tribe.0)
        .map(|row| row.level)
        .max()
        .unwrap_or(0)
}

/// Tribes of `city` at their last level row.
pub fn finish_num(world: &World, player: Entity, city: CityId) -> u32 {
    let Some(tribes) = world.get::<Tribes>(player) else {
        return 0;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let finished = tables.tribes.iter().filter(|row| {
        let tribe = TribeId(row.tribe_id);
        row.city_id == city.0
            && tribes
                .0
                .get(&tribe)
                .is_some_and(|record| is_last_level(tables, tribe, record))
    });

    u32::try_from(finished.count()).unwrap_or(u32::MAX)
}

pub fn level(world: &World, player: Entity, tribe: TribeId) -> Option<u32> {
    let tribes = world.get::<Tribes>(player)?;
    tribes.0.get(&tribe).map(|record| record.level)
}

fn record(world: &World, player: Entity, tribe: TribeId) -> Option<TribeReputation> {
    world.get::<Tribes>(player)?.0.get(&tribe).cloned()
}

fn store(world: &mut World, player: Entity, tribe: TribeId, record: TribeReputation) {
    let mut entity = world.entity_mut(player);
    let mut tribes = entity.entry::<Tribes>().or_default().into_mut();
    tribes.0.insert(tribe, record);
}

/// An unknown open state name counts as open: the 7.2 client gates the tribe page itself.
pub(crate) fn check_open(world: &World, player: Entity, tribe: TribeId) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .exploration()
        .tribes
        .get(tribe.0)
        .ok_or(Retcode::FAIL)?;

    let open = match names::by_name(&row.open_state) {
        Some(id) => is_state_open(world, player, id),
        None => true,
    };

    if !open {
        return Err(Retcode::TRIBAL_REPUTATION_NOT_OPEN);
    }

    Ok(())
}

/// A tribe page with no entrance row is open, as a city's is.
pub(crate) fn is_entrance_open(
    world: &World,
    player: Entity,
    tribe: TribeId,
    entrance: ReputationEntrance,
) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.exploration().tribe_entrances.get((tribe.0, entrance)) else {
        return true;
    };

    let tribe_level = level(world, player, tribe).unwrap_or(0);

    row.cond_vec.iter().all(|cond| match cond.kind {
        EntranceCondType::TribalReputationLevel => tribe_level >= cond.param1,
        _ => false,
    })
}

/// Takes a level reward.
///
/// `on_take_level_reward` calls it for the 7.2 request.
pub fn take_level_reward(
    world: &mut World,
    player: Entity,
    tribe: TribeId,
    level: u32,
) -> Result<Vec<ItemCount>, Retcode> {
    check_open(world, player, tribe)?;
    let mut record = record(world, player, tribe).ok_or(Retcode::FAIL)?;
    if record.level_rewards.contains(&level) {
        return Err(Retcode::TRIBAL_REPUTATION_LEVEL_TAKEN);
    }

    if record.level < level {
        return Err(Retcode::TRIBAL_REPUTATION_LEVEL_NOT_REACH);
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data
        .exploration()
        .tribe_levels
        .get((tribe.0, level))
        .ok_or(Retcode::FAIL)?;
    let reason = ActionReasonType::CITY_REPUTATION_LEVEL;
    let plan = reward::check(world, player, row.reward_id, reason)?;

    record.level_rewards.insert(level);

    Ok(claim(world, player, tribe, record, plan))
}

/// Takes an explore reward, over the tribe's own areas.
pub fn take_explore_reward(
    world: &mut World,
    player: Entity,
    tribe: TribeId,
    explore_id: u32,
) -> Result<Vec<ItemCount>, Retcode> {
    check_open(world, player, tribe)?;
    if !is_entrance_open(world, player, tribe, ReputationEntrance::Explore) {
        return Err(Retcode::CITY_REPUTATION_ENTRANCE_NOT_OPEN);
    }

    let mut record = record(world, player, tribe).ok_or(Retcode::FAIL)?;
    if record.explore_rewards.contains(&explore_id) {
        return Err(Retcode::TRIBAL_REPUTATION_TAKEN_EXPLORE_REWARD);
    }

    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let row = tables
        .tribe_explores
        .get(explore_id)
        .filter(|row| row.tribe_id == tribe.0)
        .ok_or(Retcode::FAIL)?;
    let areas = tables.tribes.get(tribe.0).ok_or(Retcode::FAIL)?;
    let empty = AreaExplore::default();
    let explored = world.get::<AreaExplore>(player).unwrap_or(&empty);
    if explore::percent(tables, explored, &areas.explore_area_vec) < row.explore_progress {
        return Err(Retcode::TRIBAL_REPUTATION_EXPLORE_NOT_REACH);
    }

    let reason = ActionReasonType::CITY_REPUTATION_EXPLORE;
    let plan = reward::check(world, player, row.reward_id, reason)?;

    record.explore_rewards.insert(explore_id);

    Ok(claim(world, player, tribe, record, plan))
}

/// Takes a parent quest reward.
pub fn take_parent_quest_reward(
    world: &mut World,
    player: Entity,
    tribe: TribeId,
    main: MainQuestId,
) -> Result<Vec<ItemCount>, Retcode> {
    check_open(world, player, tribe)?;
    if !is_entrance_open(world, player, tribe, ReputationEntrance::Quest) {
        return Err(Retcode::CITY_REPUTATION_ENTRANCE_NOT_OPEN);
    }

    let mut record = record(world, player, tribe).ok_or(Retcode::FAIL)?;
    if record.parent_quest_rewards.contains(&main) {
        return Err(Retcode::TRIBAL_REPUTATION_PARENT_QUEST_TAKEN);
    }

    if !conds::parent_quest_finished(world, player, main) {
        return Err(Retcode::TRIBAL_REPUTATION_PARENT_QUEST_UNFINISH);
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data
        .exploration()
        .tribe_quests
        .get(main)
        .filter(|row| row.tribe_id == tribe.0)
        .ok_or(Retcode::FAIL)?;
    let reason = ActionReasonType::CITY_REPUTATION_QUEST;
    let plan = reward::check(world, player, row.reward_id, reason)?;

    record.parent_quest_rewards.insert(main);

    Ok(claim(world, player, tribe, record, plan))
}

/// Stores the claim before paying, so a reward paying this tribe's exp lands on the new record.
fn claim(
    world: &mut World,
    player: Entity,
    tribe: TribeId,
    record: TribeReputation,
    plan: RewardPlan,
) -> Vec<ItemCount> {
    store(world, player, tribe, record);
    reward::pay(world, player, &plan);

    plan.shown
}

/// The level, quest and explore rewards the tribe has waiting.
///
/// It has no bounty reward.
fn waiting_rewards(
    world: &World,
    player: Entity,
    tribe: TribeId,
    record: &TribeReputation,
) -> BTreeSet<RewardKind> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let mut waiting = BTreeSet::new();

    if (1..=record.level).any(|level| !record.level_rewards.contains(&level)) {
        waiting.insert(RewardKind::Level);
    }

    let quest_waiting = tribe_parent_quests(tables, tribe).iter().any(|main| {
        conds::parent_quest_finished(world, player, *main)
            && !record.parent_quest_rewards.contains(main)
    });
    if quest_waiting {
        waiting.insert(RewardKind::Quest);
    }

    let percent = explore_percent(world, player, tables, tribe);
    let explore_waiting = tables.tribe_explores.iter().any(|row| {
        row.tribe_id == tribe.0
            && percent >= row.explore_progress
            && !record.explore_rewards.contains(&row.explore_id)
    });
    if explore_waiting {
        waiting.insert(RewardKind::Explore);
    }

    waiting
}

fn explore_percent(
    world: &World,
    player: Entity,
    tables: &ExplorationTables,
    tribe: TribeId,
) -> u32 {
    let Some(row) = tables.tribes.get(tribe.0) else {
        return 0;
    };
    let empty = AreaExplore::default();
    let explored = world.get::<AreaExplore>(player).unwrap_or(&empty);

    explore::percent(tables, explored, &row.explore_area_vec)
}

/// Each open tribe with a reward waiting.
///
/// 3.4 has no tribes.
pub(crate) fn waiting_by_tribe(
    world: &World,
    player: Entity,
) -> BTreeMap<TribeId, BTreeSet<RewardKind>> {
    let Some(tribes) = world.get::<Tribes>(player) else {
        return BTreeMap::new();
    };
    tribes
        .0
        .iter()
        .filter(|(tribe, _)| check_open(world, player, **tribe).is_ok())
        .map(|(&tribe, record)| (tribe, waiting_rewards(world, player, tribe, record)))
        .filter(|(_, kinds)| !kinds.is_empty())
        .collect()
}

pub(crate) fn on_get_info(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetTribalReputationInfoReq,
) -> GetTribalReputationInfoRsp {
    let result = if in_own_world(world, ctx.player) {
        info(world, ctx.player, TribeId(req.tribe_id))
    } else {
        Err(Retcode::NOT_IN_SELF_SCENE)
    };

    match result {
        Ok(info) => GetTribalReputationInfoRsp {
            tribal_reputation_info: Some(info),
            ..GetTribalReputationInfoRsp::default()
        },
        Err(retcode) => GetTribalReputationInfoRsp {
            retcode: retcode.0,
            ..GetTribalReputationInfoRsp::default()
        },
    }
}

fn tribe_parent_quests(tables: &ExplorationTables, tribe: TribeId) -> Vec<MainQuestId> {
    let rows = tables.tribe_quests.iter();
    rows.filter(|row| row.tribe_id == tribe.0)
        .map(|row| row.parent_quest_id)
        .collect()
}

/// The tribe's info page, shaped as a city's.
fn info(world: &World, player: Entity, tribe: TribeId) -> Result<TribalReputationInfo, Retcode> {
    check_open(world, player, tribe)?;
    let record = record(world, player, tribe).ok_or(Retcode::FAIL)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();

    let explore_info = explore_page(world, player, tribe, tables, &record)?;
    let quest_info = quest_page(world, player, tribe, tables, &record);

    let hunter_open = is_entrance_open(world, player, tribe, ReputationEntrance::Hunter);
    let mut next_refresh_time = 0;
    if hunter_open {
        next_refresh_time = reputation::next_refresh_secs(world);
    }

    Ok(TribalReputationInfo {
        tribe_id: tribe.0,
        level: record.level,
        exp: record.exp,
        max_level: max_level(tables, tribe),
        taken_level_reward_list: record.level_rewards.iter().copied().collect(),
        explore_info: Some(explore_info),
        quest_info: Some(quest_info),
        hunt_info: Some(TribalReputationHuntInfo {
            is_open: hunter_open,
            ..TribalReputationHuntInfo::default()
        }),
        next_refresh_time,
        ..TribalReputationInfo::default()
    })
}

fn explore_page(
    world: &World,
    player: Entity,
    tribe: TribeId,
    tables: &ExplorationTables,
    record: &TribeReputation,
) -> Result<TribalReputationExploreInfo, Retcode> {
    let explore_open = is_entrance_open(world, player, tribe, ReputationEntrance::Explore);
    let mut explore_info = TribalReputationExploreInfo {
        is_open: explore_open,
        ..TribalReputationExploreInfo::default()
    };
    if explore_open {
        let areas = tables.tribes.get(tribe.0).ok_or(Retcode::FAIL)?;
        let empty = AreaExplore::default();
        let explored = world.get::<AreaExplore>(player).unwrap_or(&empty);
        explore_info.taken_explore_reward_list = record.explore_rewards.iter().copied().collect();
        explore_info.explore_percent = explore::percent(tables, explored, &areas.explore_area_vec);
    }

    Ok(explore_info)
}

fn quest_page(
    world: &World,
    player: Entity,
    tribe: TribeId,
    tables: &ExplorationTables,
    record: &TribeReputation,
) -> TribalReputationQuestInfo {
    let quest_open = is_entrance_open(world, player, tribe, ReputationEntrance::Quest);
    let mut quest_info = TribalReputationQuestInfo {
        is_open: quest_open,
        ..TribalReputationQuestInfo::default()
    };
    if quest_open {
        let taken = record.parent_quest_rewards.iter().map(|main| main.0);
        quest_info.taken_parent_quest_reward_list = taken.collect();
        quest_info.finished_parent_quest_list = tribe_parent_quests(tables, tribe)
            .into_iter()
            .filter(|main| conds::parent_quest_finished(world, player, *main))
            .map(|main| main.0)
            .collect();
    }

    quest_info
}

pub(crate) fn on_take_level_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeTribalReputationLevelRewardReq,
) -> TakeTribalReputationLevelRewardRsp {
    let result = if in_own_world(world, ctx.player) {
        take_level_reward(world, ctx.player, TribeId(req.tribe_id), req.level)
    } else {
        Err(Retcode::NOT_IN_SELF_SCENE)
    };

    TakeTribalReputationLevelRewardRsp {
        tribe_id: req.tribe_id,
        level: req.level,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..TakeTribalReputationLevelRewardRsp::default()
    }
}

fn shown_plan(items: Vec<ItemCount>) -> RewardPlan {
    RewardPlan { shown: items, ..RewardPlan::default() }
}

pub(crate) fn on_take_explore_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeTribalReputationExploreRewardReq,
) -> TakeTribalReputationExploreRewardRsp {
    let tribe = TribeId(req.tribe_id);
    let (taken, items, retcode) =
        reputation::take_each(world, ctx.player, &req.explore_id_list, |world, id| {
            take_explore_reward(world, ctx.player, tribe, id).map(shown_plan)
        });

    TakeTribalReputationExploreRewardRsp {
        tribe_id: req.tribe_id,
        explore_id_list: taken,
        item_list: items,
        retcode: retcode.0,
        ..TakeTribalReputationExploreRewardRsp::default()
    }
}

pub(crate) fn on_take_parent_quest_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeTribalReputationParentQuestReq,
) -> TakeTribalReputationParentQuestRsp {
    let tribe = TribeId(req.tribe_id);
    let (taken, items, retcode) =
        reputation::take_each(world, ctx.player, &req.parent_quest_list, |world, id| {
            take_parent_quest_reward(world, ctx.player, tribe, MainQuestId(id)).map(shown_plan)
        });

    TakeTribalReputationParentQuestRsp {
        tribe_id: req.tribe_id,
        parent_quest_list: taken,
        item_list: items,
        retcode: retcode.0,
        ..TakeTribalReputationParentQuestRsp::default()
    }
}

/// A city reward for `finish_num` of its tribes at their max level.
///
/// 3.4 has no total reward.
pub fn take_total_reward(
    world: &mut World,
    player: Entity,
    city: CityId,
    config_id: u32,
) -> Result<Vec<ItemCount>, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .exploration()
        .city_total_rewards
        .get(config_id)
        .filter(|row| row.city_id == city.0)
        .ok_or(Retcode::FAIL)?;

    let mut taken = world
        .get::<TakenTotalRewards>(player)
        .cloned()
        .unwrap_or_default();
    if taken.0.contains(&config_id) {
        return Err(Retcode::CITY_REPUTATION_TOTAL_REWARD_TAKEN);
    }

    if finish_num(world, player, city) < row.finish_num {
        return Err(Retcode::CITY_REPUTATION_TOTAL_REWARD_NOT_REACH);
    }

    let reason = ActionReasonType::CITY_REPUTATION_LEVEL;
    let plan = reward::check(world, player, row.reward_id, reason)?;

    taken.0.insert(config_id);
    world.entity_mut(player).insert(taken);
    reward::pay(world, player, &plan);

    Ok(plan.shown)
}

fn city_info(
    world: &World,
    player: Entity,
    city: CityId,
) -> Result<GetCityTribalReputationInfoRsp, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let tribe_info_list: Vec<_> = tables
        .tribes
        .iter()
        .filter(|row| row.city_id == city.0)
        .map(|row| {
            let tribe = TribeId(row.tribe_id);
            let tribe_level = level(world, player, tribe).unwrap_or(0);
            brief(world, player, tables, tribe, tribe_level)
        })
        .collect();
    if tribe_info_list.is_empty() {
        return Err(Retcode::FAIL);
    }

    let taken = world
        .get::<TakenTotalRewards>(player)
        .cloned()
        .unwrap_or_default();
    let in_city = |id: &u32| {
        let row = tables.city_total_rewards.get(*id);
        row.is_some_and(|row| row.city_id == city.0)
    };
    let taken_total_reward_list = taken.0.into_iter().filter(in_city).collect();

    Ok(GetCityTribalReputationInfoRsp {
        tribe_info_list,
        taken_total_reward_list,
        city_id: city.0,
        ..GetCityTribalReputationInfoRsp::default()
    })
}

pub(crate) fn on_get_city_info(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetCityTribalReputationInfoReq,
) -> GetCityTribalReputationInfoRsp {
    let result = if in_own_world(world, ctx.player) {
        city_info(world, ctx.player, CityId(req.city_id))
    } else {
        Err(Retcode::NOT_IN_SELF_SCENE)
    };

    result.unwrap_or_else(|retcode| GetCityTribalReputationInfoRsp {
        city_id: req.city_id,
        retcode: retcode.0,
        ..GetCityTribalReputationInfoRsp::default()
    })
}

pub(crate) fn on_take_total_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeCityReputationTotalRewardReq,
) -> TakeCityReputationTotalRewardRsp {
    let result = if in_own_world(world, ctx.player) {
        take_total_reward(world, ctx.player, CityId(req.city_id), req.config_id)
    } else {
        Err(Retcode::NOT_IN_SELF_SCENE)
    };

    TakeCityReputationTotalRewardRsp {
        city_id: req.city_id,
        config_id: req.config_id,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..TakeCityReputationTotalRewardRsp::default()
    }
}

fn brief(
    world: &World,
    player: Entity,
    tables: &ExplorationTables,
    tribe: TribeId,
    level: u32,
) -> TribalReputationSimpleInfo {
    TribalReputationSimpleInfo {
        tribe_id: tribe.0,
        level,
        max_level: max_level(tables, tribe),
        is_open: check_open(world, player, tribe).is_ok(),
        ..TribalReputationSimpleInfo::default()
    }
}

/// Every tribe's brief.
///
/// The 7.2 client opens a tribe page's level conds from it.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let tribes = world.get::<Tribes>(player).cloned().unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let brief_info_list = tribes
        .0
        .iter()
        .map(|(&tribe, record)| brief(world, player, tables, tribe, record.level))
        .collect();

    let notify = TribalReputationDataNotify {
        brief_info_list,
        ..TribalReputationDataNotify::default()
    };

    send_to(world, player, notify);
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::event::emit_player;
    use open_shen_player_core::item::ObtainedItem;
    use open_shen_player_core::team::facts::WorldFacts;
    use open_shen_proto::game::TribalReputationExpNotify;

    use super::*;
    use crate::testing::*;

    fn tribe() -> TribeId {
        TribeId(TRIBE)
    }

    fn record(harness: &Harness) -> TribeReputation {
        harness.world.get::<Tribes>(harness.player).unwrap().0[&tribe()].clone()
    }

    fn obtain(harness: &mut Harness, item: ItemId, count: u32) {
        let obtained = ObtainedItem {
            item_id: item,
            count,
            guid: None,
            new: false,
            by_overflow_transform: false,
        };
        let kind = PlayerEventKind::ItemsObtained {
            items: vec![obtained],
            reason: ActionReasonType::QUEST_REWARD,
        };
        emit_player(&mut harness.world, harness.player, kind);
        harness.settle();
    }

    #[test]
    fn login_gives_every_tribe_a_level_0_record() {
        let harness = Harness::new();

        let tribes = harness.world.get::<Tribes>(harness.player).unwrap();
        let ids: Vec<_> = tribes.0.keys().copied().collect();
        assert_eq!(ids, [tribe(), TribeId(TRIBE_CLOSED)]);
        assert_eq!(record(&harness), TribeReputation::default());
    }

    #[test]
    fn a_tribe_exp_item_adds_exp_to_its_tribe() {
        let mut harness = Harness::new();
        obtain(&mut harness, TRIBE_EXP_ITEM, 30);
        obtain(&mut harness, GEM, 30);

        assert_eq!((record(&harness).level, record(&harness).exp), (0, 30));
    }

    #[test]
    fn exp_levels_up_through_next_level_exp() {
        let mut harness = Harness::new();
        add_exp(&mut harness.world, harness.player, tribe(), 150);

        assert_eq!((record(&harness).level, record(&harness).exp), (1, 50));
    }

    #[test]
    fn exp_past_the_last_level_is_clamped_and_the_level_stays() {
        let mut harness = Harness::new();
        add_exp(&mut harness.world, harness.player, tribe(), 10_000);
        add_exp(&mut harness.world, harness.player, tribe(), 10);

        assert_eq!((record(&harness).level, record(&harness).exp), (2, 0));
    }

    #[test]
    fn a_level_reward_needs_the_level_and_pays_once() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        let early = take_level_reward(world, player, tribe(), 1);
        add_exp(world, player, tribe(), 100);
        let first = take_level_reward(world, player, tribe(), 1);
        let again = take_level_reward(world, player, tribe(), 1);

        assert_eq!(early, Err(Retcode::TRIBAL_REPUTATION_LEVEL_NOT_REACH));
        assert_eq!(first.map(|items| items.len()), Ok(1));
        assert_eq!(again, Err(Retcode::TRIBAL_REPUTATION_LEVEL_TAKEN));
        assert_eq!(harness.count(GEM), LEVEL_1_GEMS);
    }

    #[test]
    fn an_explore_reward_needs_the_percent_of_the_tribe_areas() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        let early = take_explore_reward(world, player, tribe(), TRIBE_EXPLORE_20);
        explore::add_points(world, player, AREA_1, 100);
        let elsewhere = take_explore_reward(world, player, tribe(), TRIBE_EXPLORE_20);
        explore::add_points(world, player, AREA_2, 5);
        let reached = take_explore_reward(world, player, tribe(), TRIBE_EXPLORE_20);
        let again = take_explore_reward(world, player, tribe(), TRIBE_EXPLORE_20);

        assert_eq!(early, Err(Retcode::TRIBAL_REPUTATION_EXPLORE_NOT_REACH));
        assert_eq!(elsewhere, early);
        assert!(reached.is_ok());
        assert_eq!(again, Err(Retcode::TRIBAL_REPUTATION_TAKEN_EXPLORE_REWARD));
        assert_eq!((record(&harness).level, record(&harness).exp), (0, 50));
    }

    #[test]
    fn a_parent_quest_reward_needs_its_quest_finished() {
        let mut harness = Harness::new();
        let main = MainQuestId(TRIBE_PARENT_QUEST);

        let unfinished =
            take_parent_quest_reward(&mut harness.world, harness.player, tribe(), main);
        harness.finish_parent_quest(TRIBE_PARENT_QUEST);
        let (world, player) = (&mut harness.world, harness.player);
        let finished = take_parent_quest_reward(world, player, tribe(), main);
        let again = take_parent_quest_reward(world, player, tribe(), main);

        assert_eq!(
            unfinished,
            Err(Retcode::TRIBAL_REPUTATION_PARENT_QUEST_UNFINISH)
        );
        assert!(finished.is_ok());
        assert_eq!(again, Err(Retcode::TRIBAL_REPUTATION_PARENT_QUEST_TAKEN));
    }

    #[test]
    fn a_closed_tribe_is_refused_as_not_open() {
        let mut harness = Harness::new();
        let closed = TribeId(TRIBE_CLOSED);
        let rsp = take_level_reward(&mut harness.world, harness.player, closed, 0);

        assert_eq!(rsp, Err(Retcode::TRIBAL_REPUTATION_NOT_OPEN));
    }

    #[test]
    fn the_finish_num_cond_counts_tribes_at_their_last_level() {
        let mut harness = Harness::new();
        let before = harness.cond_holds(CondKind::TribalReputationFinishNum, [TRIBE_CITY, 1]);

        add_exp(&mut harness.world, harness.player, tribe(), 200);

        assert!(!before);
        assert_eq!(
            finish_num(&harness.world, harness.player, CityId(TRIBE_CITY)),
            1
        );
        assert!(harness.cond_holds(CondKind::TribalReputationFinishNum, [TRIBE_CITY, 1]));
        assert!(!harness.cond_holds(CondKind::TribalReputationFinishNum, [TRIBE_CITY, 2]));
    }

    #[test]
    fn waiting_rewards_names_each_kind_a_tribe_has_waiting() {
        let mut harness = Harness::new();
        let waiting = |harness: &Harness| {
            let record = record(harness);
            waiting_rewards(&harness.world, harness.player, tribe(), &record)
        };

        let at_level_0 = waiting(&harness);
        add_exp(&mut harness.world, harness.player, tribe(), 100);
        let level = waiting(&harness);
        take_level_reward(&mut harness.world, harness.player, tribe(), 1).unwrap();
        explore::add_points(&mut harness.world, harness.player, AREA_2, 5);
        let explore = waiting(&harness);
        take_explore_reward(
            &mut harness.world,
            harness.player,
            tribe(),
            TRIBE_EXPLORE_20,
        )
        .unwrap();
        harness.finish_parent_quest(TRIBE_PARENT_QUEST);
        let quest = waiting(&harness);

        assert!(at_level_0.is_empty());
        assert_eq!(level, BTreeSet::from([RewardKind::Level]));
        assert_eq!(explore, BTreeSet::from([RewardKind::Explore]));
        assert_eq!(quest, BTreeSet::from([RewardKind::Quest]));
    }

    #[test]
    fn waiting_by_tribe_leaves_out_closed_tribes_and_tribes_with_nothing_waiting() {
        let mut harness = Harness::new();
        let reached = TribeReputation { level: 1, ..TribeReputation::default() };
        store(
            &mut harness.world,
            harness.player,
            TribeId(TRIBE_CLOSED),
            reached,
        );

        let nothing = waiting_by_tribe(&harness.world, harness.player);
        add_exp(&mut harness.world, harness.player, tribe(), 100);
        let waiting = waiting_by_tribe(&harness.world, harness.player);

        assert!(nothing.is_empty());
        let level = BTreeSet::from([RewardKind::Level]);
        assert_eq!(waiting, BTreeMap::from([(tribe(), level)]));
    }

    fn info_req(tribe: u32) -> GetTribalReputationInfoReq {
        GetTribalReputationInfoReq {
            tribe_id: tribe,
            ..GetTribalReputationInfoReq::default()
        }
    }

    #[test]
    fn the_info_shows_level_exp_claims_and_the_open_pages() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        add_exp(world, player, tribe(), 130);
        explore::add_points(world, player, AREA_2, 5);
        take_level_reward(world, player, tribe(), 1).unwrap();
        harness.finish_parent_quest(TRIBE_PARENT_QUEST);

        let rsp = harness.call(on_get_info, info_req(TRIBE));

        assert_eq!(rsp.retcode, 0);
        let info = rsp.tribal_reputation_info.unwrap();
        assert_eq!(
            (info.tribe_id, info.level, info.exp, info.max_level),
            (TRIBE, 1, 30, 2)
        );
        assert_eq!(info.taken_level_reward_list, [1]);
        let explore = info.explore_info.unwrap();
        assert!(explore.is_open);
        assert_eq!(explore.explore_percent, 20);
        assert!(explore.taken_explore_reward_list.is_empty());
        let quest = info.quest_info.unwrap();
        assert!(quest.is_open);
        assert_eq!(quest.finished_parent_quest_list, [TRIBE_PARENT_QUEST]);
        assert!(quest.taken_parent_quest_reward_list.is_empty());
        assert!(info.hunt_info.unwrap().is_open);
        assert!(info.next_refresh_time > 0);
    }

    #[test]
    fn a_tribe_below_its_hunter_level_shows_the_hunter_page_closed() {
        let mut harness = Harness::new();

        let rsp = harness.call(on_get_info, info_req(TRIBE));

        let info = rsp.tribal_reputation_info.unwrap();
        assert!(!info.hunt_info.unwrap().is_open);
        assert_eq!(info.next_refresh_time, 0);
    }

    #[test]
    fn a_closed_tribe_or_another_world_refuses_the_info() {
        let mut harness = Harness::new();

        let closed = harness.call(on_get_info, info_req(TRIBE_CLOSED));
        let guest = WorldFacts { in_own_world: false, ..WorldFacts::default() };
        harness.world.entity_mut(harness.player).insert(guest);
        let away = harness.call(on_get_info, info_req(TRIBE));

        assert_eq!(closed.retcode, Retcode::TRIBAL_REPUTATION_NOT_OPEN.0);
        assert!(closed.tribal_reputation_info.is_none());
        assert_eq!(away.retcode, Retcode::NOT_IN_SELF_SCENE.0);
    }

    #[test]
    fn the_login_notify_lists_every_tribe_with_its_cap_and_open_flag() {
        let mut harness = Harness::new();
        add_exp(&mut harness.world, harness.player, tribe(), 100);
        harness.sent();

        notify_all(&mut harness.world, harness.player);

        let notify = harness.sent_of::<TribalReputationDataNotify>();
        assert_eq!(notify.len(), 1);
        let briefs: Vec<_> = notify[0]
            .brief_info_list
            .iter()
            .map(|brief| (brief.tribe_id, brief.level, brief.max_level, brief.is_open))
            .collect();
        assert_eq!(briefs, [(TRIBE, 1, 2, true), (TRIBE_CLOSED, 0, 0, false)]);
    }

    #[test]
    fn every_exp_change_notifies_the_level_exp_and_the_level_before() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        add_exp(world, player, tribe(), 150);
        add_exp(world, player, tribe(), 0);
        add_exp(world, player, tribe(), 20);
        add_exp(world, player, tribe(), 10_000);
        add_exp(world, player, tribe(), 10);

        let notifies: Vec<_> = harness
            .sent_of::<TribalReputationExpNotify>()
            .iter()
            .map(|notify| (notify.tribe_id, notify.old_level, notify.level, notify.exp))
            .collect();
        assert_eq!(
            notifies,
            [(TRIBE, 0, 1, 50), (TRIBE, 1, 1, 70), (TRIBE, 1, 2, 0)]
        );
    }

    #[test]
    fn a_closed_tribe_keeps_its_exp_but_sends_no_exp_notify() {
        let mut harness = Harness::new();
        let closed = TribeId(TRIBE_CLOSED);

        add_exp(&mut harness.world, harness.player, closed, 30);

        let tribes = harness.world.get::<Tribes>(harness.player).unwrap();
        assert_eq!(tribes.0[&closed].exp, 30);
        assert!(harness.sent_of::<TribalReputationExpNotify>().is_empty());
    }

    #[test]
    fn the_level_claim_echoes_its_tribe_and_level() {
        let mut harness = Harness::new();
        add_exp(&mut harness.world, harness.player, tribe(), 100);
        let req = TakeTribalReputationLevelRewardReq {
            tribe_id: TRIBE,
            level: 1,
            ..TakeTribalReputationLevelRewardReq::default()
        };

        let first = harness.call(on_take_level_reward, req.clone());
        let again = harness.call(on_take_level_reward, req);

        assert_eq!((first.tribe_id, first.level, first.retcode), (TRIBE, 1, 0));
        assert_eq!(again.retcode, Retcode::TRIBAL_REPUTATION_LEVEL_TAKEN.0);
        assert_eq!(harness.count(GEM), LEVEL_1_GEMS);
    }

    #[test]
    fn the_explore_and_parent_quest_claims_answer_the_ids_paid_and_their_items() {
        let mut harness = Harness::new();
        explore::add_points(&mut harness.world, harness.player, AREA_2, 5);
        harness.finish_parent_quest(TRIBE_PARENT_QUEST);
        let explore_req = TakeTribalReputationExploreRewardReq {
            explore_id_list: vec![TRIBE_EXPLORE_20, 999],
            tribe_id: TRIBE,
            ..TakeTribalReputationExploreRewardReq::default()
        };
        let quest_req = TakeTribalReputationParentQuestReq {
            parent_quest_list: vec![TRIBE_PARENT_QUEST],
            tribe_id: TRIBE,
            ..TakeTribalReputationParentQuestReq::default()
        };

        let explored = harness.call(on_take_explore_reward, explore_req);
        let quest = harness.call(on_take_parent_quest_reward, quest_req.clone());
        let again = harness.call(on_take_parent_quest_reward, quest_req);

        assert_eq!((explored.retcode, explored.tribe_id), (0, TRIBE));
        assert_eq!(explored.explore_id_list, [TRIBE_EXPLORE_20]);
        let items: Vec<_> = explored
            .item_list
            .iter()
            .map(|item| (item.item_id, item.count))
            .collect();
        assert!(items.contains(&(TRIBE_EXP_ITEM.0, 50)));
        assert!(items.contains(&(GEM.0, EXPLORE_GEMS)));
        assert_eq!((quest.retcode, quest.tribe_id), (0, TRIBE));
        assert_eq!(quest.parent_quest_list, [TRIBE_PARENT_QUEST]);
        assert_eq!(quest.item_list.len(), 1);
        assert_eq!(
            again.retcode,
            Retcode::TRIBAL_REPUTATION_PARENT_QUEST_TAKEN.0
        );
    }

    #[test]
    fn a_closed_entrance_refuses_the_explore_and_parent_quest_claims() {
        let mut harness = Harness::new();
        harness.close_entrances();
        explore::add_points(&mut harness.world, harness.player, AREA_2, 5);
        harness.finish_parent_quest(TRIBE_PARENT_QUEST);
        let (world, player) = (&mut harness.world, harness.player);
        let main = MainQuestId(TRIBE_PARENT_QUEST);

        let explored = take_explore_reward(world, player, tribe(), TRIBE_EXPLORE_20);
        let quest = take_parent_quest_reward(world, player, tribe(), main);

        let refused = Err(Retcode::CITY_REPUTATION_ENTRANCE_NOT_OPEN);
        assert_eq!(explored, refused);
        assert_eq!(quest, refused);
    }

    #[test]
    fn a_total_reward_needs_its_count_of_tribes_at_max_level_and_pays_once() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        let city = CityId(TRIBE_CITY);

        let early = take_total_reward(world, player, city, TOTAL_REWARD_ONE);
        add_exp(world, player, tribe(), 200);
        let first = take_total_reward(world, player, city, TOTAL_REWARD_ONE);
        let again = take_total_reward(world, player, city, TOTAL_REWARD_ONE);
        let two = take_total_reward(world, player, city, TOTAL_REWARD_TWO);

        let not_reached = Err(Retcode::CITY_REPUTATION_TOTAL_REWARD_NOT_REACH);
        assert_eq!(early, not_reached);
        assert_eq!(first.map(|items| items.len()), Ok(1));
        assert_eq!(again, Err(Retcode::CITY_REPUTATION_TOTAL_REWARD_TAKEN));
        assert_eq!(two, not_reached);
        assert_eq!(harness.count(GEM), LEVEL_1_GEMS);
    }

    #[test]
    fn an_unknown_total_reward_or_one_of_another_city_is_refused() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        add_exp(world, player, tribe(), 200);

        let unknown = take_total_reward(world, player, CityId(TRIBE_CITY), 999);
        let elsewhere =
            take_total_reward(world, player, CityId(TRIBE_CITY), TOTAL_REWARD_ELSEWHERE);
        let wrong_city = take_total_reward(world, player, CityId(CITY), TOTAL_REWARD_ONE);

        assert_eq!(unknown, Err(Retcode::FAIL));
        assert_eq!(elsewhere, unknown);
        assert_eq!(wrong_city, unknown);
        assert_eq!(harness.count(GEM), 0);
    }

    fn city_info_req(city: u32) -> GetCityTribalReputationInfoReq {
        GetCityTribalReputationInfoReq {
            city_id: city,
            ..GetCityTribalReputationInfoReq::default()
        }
    }

    #[test]
    fn the_city_info_lists_its_tribes_and_only_its_taken_total_rewards() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        add_exp(world, player, tribe(), 200);
        take_total_reward(world, player, CityId(TRIBE_CITY), TOTAL_REWARD_ONE).unwrap();
        take_total_reward(world, player, CityId(CITY), TOTAL_REWARD_ELSEWHERE).unwrap();

        let rsp = harness.call(on_get_city_info, city_info_req(TRIBE_CITY));
        let no_tribes = harness.call(on_get_city_info, city_info_req(CITY));

        assert_eq!((rsp.retcode, rsp.city_id), (0, TRIBE_CITY));
        let briefs: Vec<_> = rsp
            .tribe_info_list
            .iter()
            .map(|brief| (brief.tribe_id, brief.level, brief.max_level, brief.is_open))
            .collect();
        assert_eq!(briefs, [(TRIBE, 2, 2, true), (TRIBE_CLOSED, 0, 0, false)]);
        assert_eq!(rsp.taken_total_reward_list, [TOTAL_REWARD_ONE]);
        assert_eq!(
            (no_tribes.retcode, no_tribes.city_id),
            (Retcode::FAIL.0, CITY)
        );
        assert!(no_tribes.tribe_info_list.is_empty());
    }

    #[test]
    fn the_total_reward_claim_echoes_its_city_and_id_and_needs_the_own_world() {
        let mut harness = Harness::new();
        add_exp(&mut harness.world, harness.player, tribe(), 200);
        let req = TakeCityReputationTotalRewardReq {
            city_id: TRIBE_CITY,
            config_id: TOTAL_REWARD_ONE,
            ..TakeCityReputationTotalRewardReq::default()
        };
        let guest = WorldFacts { in_own_world: false, ..WorldFacts::default() };

        let first = harness.call(on_take_total_reward, req.clone());
        let again = harness.call(on_take_total_reward, req.clone());
        harness.world.entity_mut(harness.player).insert(guest);
        let away = harness.call(on_take_total_reward, req);
        let info = harness.call(on_get_city_info, city_info_req(TRIBE_CITY));

        let echoed = (first.city_id, first.config_id, first.retcode);
        assert_eq!(echoed, (TRIBE_CITY, TOTAL_REWARD_ONE, 0));
        assert_eq!(again.retcode, Retcode::CITY_REPUTATION_TOTAL_REWARD_TAKEN.0);
        assert_eq!(away.retcode, Retcode::NOT_IN_SELF_SCENE.0);
        let refused = (info.retcode, info.city_id);
        assert_eq!(refused, (Retcode::NOT_IN_SELF_SCENE.0, TRIBE_CITY));
        assert_eq!(harness.count(GEM), LEVEL_1_GEMS);
    }
}
