//! Official `TreasureMapActivity`: the drawn spots, regions, tokens, bonus spots and detector.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_core::basic::{self};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{self, ActionReason, AppliedVirtual};
use open_shen_player_quest::api::is_quest_finished;
use open_shen_player_quest::intent::GroupUnload;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ActionReasonType, TreasureMapActivityDetailInfo, TreasureMapBonusChallengeInfo,
    TreasureMapDetectorData, TreasureMapDetectorDataNotify, TreasureMapRegionInfo,
};
use open_shen_resources::formula::drop;
use open_shen_resources::{
    ActivityCondItem, NewActivityCondType, NewActivityType, TreasureMapBonusRegionRow,
    TreasureMapRegionRow, TreasureMapRow, TreasureMapTables, TypeName, WatcherTriggerType,
};
use open_shen_types::{DropId, GadgetId, GroupId, ItemLimitType, Retcode, UnixMillis, Vec3};
use tracing::{debug, warn};

use crate::calendar::ActivityCalendar;
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{TreasureMapBonusBin, TreasureMapDetailBin, TreasureMapRegionBin};
use crate::record::{Activities, read_detail, write_detail};
use crate::vintage::{register, register_revised, unregister};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,
    on_login,
    on_daily_refresh,
    on_conds_rechecked: unlock_bonuses_notified,
    on_general_reward_taken: take_reward,
    cond,
    detail,
    ..ActivityKind::base(NewActivityType::TreasureMap)
};

/// The misc drop roll is out of this, official `RandomUtils::rand(1, 10000)`.
const MISC_DROP_ROLL: u32 = 10_000;

/// What official `queryGeneralRewardAddTokens` pays a spot group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpotReward {
    pub tokens: u32,
    pub misc_drop: Option<u32>,
}

/// The scene side a detector and the spot notifies read, installed by the game seam.
#[derive(Resource, Clone, Copy, Debug)]
pub struct TreasureReads {
    /// The group's first gadget of this gadget id by config id, loaded or not.
    pub worktop_pos: fn(&mut World, GroupId, GadgetId) -> Option<Vec3>,
}

impl Default for TreasureReads {
    fn default() -> Self {
        Self {
            worktop_pos: |_, _, _| None,
        }
    }
}

/// The detector widget's `radiusSucc` and `detectRange`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    pub radius: u32,
    pub range: u32,
}

/// Official `getBeginTimeByOpenDay` from the record's begin, and now, in seconds.
#[derive(Clone, Copy, Debug)]
struct Days {
    begin: UnixMillis,
    rules: DailyRules,
    now_secs: u32,
}

impl Days {
    fn begin_of(&self, open_day: u32) -> u32 {
        begin_secs_by_open_day(open_day, self.begin, self.rules)
    }

    fn treasure_ended(&self, map: &TreasureMapRow) -> bool {
        self.now_secs >= self.begin_of(map.treasure_days.saturating_add(1))
    }
}

/// Official `findOpenningActivity<TreasureMapActivity>`.
pub fn opening_treasure_map(world: &World, player: Entity) -> Option<ActivityId> {
    opening_of_type(world, player, NewActivityType::TreasureMap).map(|(activity, _)| activity)
}

/// Official `getBonusTreasureMapSolution`: `None` for a group no solution was drawn for.
pub fn bonus_solution(
    world: &World,
    player: Entity,
    activity: ActivityId,
    group: GroupId,
) -> Option<Vec<u32>> {
    let detail = read_detail::<TreasureMapDetailBin>(world, player, activity)?;
    let solution_id = detail.bonus_solutions.get(&group.0)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .activity()
        .treasure_map
        .bonus_solutions
        .get(*solution_id)?;

    Some(row.solution.clone())
}

/// `None` for a group the start gave no tokens; the misc drop is rolled on each call, as official.
pub fn spot_reward(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    group: GroupId,
) -> Option<SpotReward> {
    let detail = read_detail::<TreasureMapDetailBin>(world, player, activity)?;
    let tokens = *detail.spot_tokens.get(&group.0)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    let region = tables
        .regions
        .iter()
        .find(|row| row.group_list.contains(&group));
    let roll = world.resource_mut::<WorldRng>().below(MISC_DROP_ROLL) + 1;

    Some(SpotReward {
        tokens,
        misc_drop: region.and_then(|region| misc_drop(region, tokens, roll)),
    })
}

/// Official `addVirtualItem`'s item 114: tokens obtained while a treasure map is open.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemsObtained { items, .. } = &event.kind else {
        return;
    };
    let token = AppliedVirtual::TreasureMapToken.item_id();
    let count = items
        .iter()
        .filter(|item| item.item_id == token)
        .fold(0, |sum: u32, item| sum.saturating_add(item.count));
    if count > 0 {
        add_tokens(world, event.player, count);
    }
}

/// Official `addToken`: the currency gains what the active region took, or all once it is full.
pub fn add_tokens(world: &mut World, player: Entity, count: u32) {
    let Some(activity) = opening_treasure_map(world, player) else {
        debug!("{count} treasure map tokens lost: no treasure map is open");
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    let Some(map) = tables.maps.get(activity.0) else {
        return;
    };
    let Some((mut detail, days)) = load(world, player, activity) else {
        return;
    };

    let Some((index, region)) = active_region(tables, map, &detail, &days) else {
        debug!("{count} treasure map tokens lost: no region is active");
        return;
    };
    let added = take_tokens(&mut detail.regions[index], region.token_num, count);
    detail.currency_num = detail.currency_num.saturating_add(added);

    write_detail(world, player, activity, &detail);
}

/// Official `detectTreasureSpot`, after the widget's own refusals.
pub fn detect(
    world: &mut World,
    player: Entity,
    from: Vec3,
    probe: Probe,
) -> Result<TreasureMapDetectorData, Retcode> {
    let activity = opening_treasure_map(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    let map = tables
        .maps
        .get(activity.0)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let (mut detail, days) = load(world, player, activity).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let worktop = map.reward_worktop_gadget_id;
    let range = probe.range as f32;
    if let Some(found) = bonus_in_range(world, tables, &detail, worktop, from, range) {
        return Ok(found);
    }

    let found = active_region(tables, map, &detail, &days);
    let (index, region) = found.ok_or(Retcode::WIDGET_TREASURE_FINISHED_TODAY)?;
    let center = region.center();
    let reach = region.region_radius.saturating_add(probe.radius) as f32;
    if from.xz().distance(center.xz()) > reach {
        return Err(Retcode::WIDGET_TREASURE_SPOT_FAR_AWAY);
    }
    if from.distance(center) > reach {
        return Err(Retcode::WIDGET_TREASURE_SPOT_NOT_FOUND);
    }

    let spots = spot_positions(world, worktop, &undone_spots(&detail, index, region));
    if !spots.iter().any(|spot| spot.distance(from) <= range) {
        return Err(Retcode::WIDGET_TREASURE_SPOT_NOT_FOUND);
    }
    detail.regions[index].is_region_detected = true;
    write_detail(world, player, activity, &detail);

    Ok(TreasureMapDetectorData {
        center_pos: Some(to_vector(center)),
        spot_list: spots.into_iter().map(to_vector).collect(),
        region_id: region.id,
        radius: region.region_radius,
        is_region_detected: true,
        ..TreasureMapDetectorData::default()
    })
}

/// Official `onChallengeFinishEvent`'s bonus branch; the mp branch has no 7.2 group.
pub fn on_challenge_finished(
    world: &mut World,
    player: Entity,
    group: GroupId,
    challenge_index: u32,
    success: bool,
) {
    if !success {
        return;
    }
    let Some(activity) = opening_treasure_map(world, player) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    let Some(map) = tables.maps.get(activity.0) else {
        return;
    };
    if challenge_index != map.bonus_challenge_index {
        return;
    }
    let Some(bonus) = tables
        .bonus_regions
        .iter()
        .find(|row| row.group_id == group)
    else {
        return;
    };

    let Some(mut detail) = read_detail::<TreasureMapDetailBin>(world, player, activity) else {
        return;
    };
    let Some(bin) = detail
        .bonuses
        .iter_mut()
        .find(|bin| bin.config_id == bonus.id)
    else {
        return;
    };
    if bin.is_done {
        return;
    }
    bin.is_done = true;
    write_detail(world, player, activity, &detail);

    grant_drop(world, player, bonus.reward_id);
    unregister(world, player, vec![group], GroupUnload::WhenOutOfRange);
    // Official's `TreasureMapBonusChallengeNotify` has no 7.2 command.
    send_info(world, player, activity);
}

/// Official `onStart`: `compatibleInit`, the draws, then the groups and bonuses.
fn on_start(world: &mut World, player: Entity, activity: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    let detail = {
        let mut rng = world.resource_mut::<WorldRng>();
        let mut below = |bound: u32| rng.below(bound);
        let spot_tokens = draw_spot_tokens(tables, &mut below);
        let shares = fragment_shares(tables, &mut below);
        let bonus_solutions = draw_bonus_solutions(tables, &mut below);
        let (regions, bonuses) = fresh_bins(tables, &shares);
        TreasureMapDetailBin {
            spot_tokens,
            bonus_solutions,
            regions,
            bonuses,
            ..TreasureMapDetailBin::default()
        }
    };
    write_detail(world, player, activity, &detail);

    register_active_region(world, player, activity);
    unlock_bonuses(world, player, activity, Notify::Quiet);
}

fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    register_active_region(world, player, activity);
    unlock_bonuses(world, player, activity, Notify::Quiet);
}

/// Official `doRefresh(true)`: once the treasure is over its groups go.
fn on_daily_refresh(world: &mut World, player: Entity, activity: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    let Some(map) = tables.maps.get(activity.0) else {
        return;
    };
    let Some((detail, days)) = load(world, player, activity) else {
        return;
    };

    if days.treasure_ended(map) {
        unregister(
            world,
            player,
            live_groups(tables, &detail),
            GroupUnload::Now,
        );
    } else {
        register_active_region(world, player, activity);
    }
}

fn unlock_bonuses_notified(world: &mut World, player: Entity, activity: ActivityId) {
    unlock_bonuses(world, player, activity, Notify::Send);
}

/// Official `onTakeGeneralRewardEvent`, after the grant that added the spot's tokens.
fn take_reward(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    group: GroupId,
    _gadget: GadgetId,
) {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    if let Some(bonus) = tables
        .bonus_regions
        .iter()
        .find(|row| row.group_id == group)
    {
        open_bonus(world, player, activity, bonus.id, tables.regions.len());
        return;
    }
    let Some(taken_region) = tables
        .regions
        .iter()
        .find(|row| row.group_list.contains(&group))
    else {
        return;
    };
    let Some(map) = tables.maps.get(activity.0) else {
        return;
    };
    let Some((mut detail, days)) = load(world, player, activity) else {
        return;
    };
    let Some((index, region)) = active_region(tables, map, &detail, &days) else {
        return;
    };
    if region.id != taken_region.id {
        return;
    }

    unregister(world, player, vec![group], GroupUnload::WhenOutOfRange);
    let bin = &mut detail.regions[index];
    if !bin.done_groups.contains(&group.0) {
        bin.done_groups.push(group.0);
    }
    let finished = bin.current_progress >= region.token_num;
    write_detail(world, player, activity, &detail);

    if finished {
        finish_region(world, player, activity, region);
    }
    broadcast_region(world, player, activity, Search::Open);
}

/// Official `checkCondIsMeet`'s `TREASURE_MAP_BONUS_SPOT_GOT_ANY_FRAGMENT`.
fn cond(
    world: &World,
    player: Entity,
    activity: ActivityId,
    item: &ActivityCondItem,
) -> Option<bool> {
    let wanted = TypeName::Known(NewActivityCondType::TreasureMapBonusSpotGotAnyFragment);
    if item.cond_type != wanted {
        return None;
    }
    let bonus_id = item.param(0).and_then(|param| u32::try_from(param).ok());
    let detail = read_detail::<TreasureMapDetailBin>(world, player, activity);

    let got = detail.zip(bonus_id).is_some_and(|(detail, bonus_id)| {
        let mut bonuses = detail.bonuses.iter();
        bonuses.any(|bin| bin.config_id == bonus_id && !bin.fragments.is_empty())
    });
    Some(got)
}

/// Official `toClient`; the mp spot fields stay unset, as 7.2 rows have no mp groups.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    let map = tables.maps.get(activity.0)?;
    let (detail, days) = load(world, player, activity)?;

    let mut region_info_list = Vec::new();
    let mut active_region_index = 0;
    for (index, bin) in detail.regions.iter().enumerate() {
        let Some(row) = tables.regions.get(bin.region_id) else {
            continue;
        };
        region_info_list.push(TreasureMapRegionInfo {
            region_center_pos: Some(to_vector(row.center())),
            region_radius: row.region_radius,
            current_progress: bin.current_progress,
            goal_points: row.token_num,
            start_time: days.begin_of(row.unlock_day),
            region_id: row.id,
            ..TreasureMapRegionInfo::default()
        });
        if index < detail.active_region_index as usize {
            active_region_index += 1;
        }
    }
    let bonuses = detail.bonuses.iter();
    let bonus_challenge_list = bonuses
        .map(|bin| bonus_info(tables, &detail, bin))
        .collect();

    Some(Detail::TreasureMapInfo(TreasureMapActivityDetailInfo {
        region_info_list,
        bonus_challenge_list,
        currency_num: detail.currency_num,
        active_region_index,
        treasure_close_time: days.begin_of(map.treasure_days.saturating_add(1)),
        preview_reward_id: map.preview_reward_id,
        min_open_player_level: min_open_level(world, player, activity),
        ..TreasureMapActivityDetailInfo::default()
    }))
}

/// Official `randomSelectRegionBonusFragments`: each bonus's fragments over its regions.
fn fragment_shares(
    tables: &TreasureMapTables,
    below: &mut dyn FnMut(u32) -> u32,
) -> BTreeMap<u32, u32> {
    let mut shares = BTreeMap::new();
    for bonus in tables.bonus_regions.iter() {
        let named = tables
            .regions
            .iter()
            .filter(|row| row.fragment_bonus_id == bonus.id);
        let regions: Vec<u32> = named.map(|row| row.id).collect();
        let Ok(count @ 1..) = u32::try_from(regions.len()) else {
            continue;
        };

        for &region in &regions {
            shares.insert(region, bonus.fragment_num / count);
        }
        for region in draw_distinct(&regions, bonus.fragment_num % count, below) {
            *shares.entry(region).or_default() += 1;
        }
    }

    shares
}

/// Official `compatibleInit`: a bin per region row and per bonus row, by id.
fn fresh_bins(
    tables: &TreasureMapTables,
    shares: &BTreeMap<u32, u32>,
) -> (Vec<TreasureMapRegionBin>, Vec<TreasureMapBonusBin>) {
    let regions = tables.regions.iter().map(|row| TreasureMapRegionBin {
        region_id: row.id,
        fragment_share: shares.get(&row.id).copied().unwrap_or(0),
        ..TreasureMapRegionBin::default()
    });
    let bonuses = tables.bonus_regions.iter().map(|row| TreasureMapBonusBin {
        config_id: row.id,
        ..TreasureMapBonusBin::default()
    });

    (regions.collect(), bonuses.collect())
}

/// Official `getActiveRegion`: the indexed region, from its unlock day until the treasure ends.
fn active_region<'a>(
    tables: &'a TreasureMapTables,
    map: &TreasureMapRow,
    detail: &TreasureMapDetailBin,
    days: &Days,
) -> Option<(usize, &'a TreasureMapRegionRow)> {
    let index = detail.active_region_index as usize;
    let row = tables.regions.get(detail.regions.get(index)?.region_id)?;
    let unlocked = days.now_secs >= days.begin_of(row.unlock_day);

    (unlocked && !days.treasure_ended(map)).then_some((index, row))
}

/// What `add_tokens` adds: at most the region's goal is left, the rest only once it is full.
fn take_tokens(region: &mut TreasureMapRegionBin, token_num: u32, count: u32) -> u32 {
    let left = token_num.saturating_sub(region.current_progress);
    if left == 0 {
        return count;
    }
    let added = count.min(left);
    region.current_progress += added;

    added
}

/// Official `tryUnlockBonusRegions`' gate; official `isRegionDone` counts the active region.
fn bonus_unlockable(
    row: &TreasureMapBonusRegionRow,
    detail: &TreasureMapDetailBin,
    guide_done: bool,
) -> bool {
    let unlock = row.unlock_region_id;
    if unlock == 0 {
        return guide_done;
    }
    let mut regions = detail.regions.iter();
    let index = regions.position(|region| region.region_id == unlock);

    index.is_some_and(|index| detail.active_region_index as usize >= index)
}

/// Whether an unlock resends the detail; official's `TreasureMapBonusChallengeNotify` has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notify {
    Send,
    Quiet,
}

/// Official `notifyDetectorData`'s `is_finish_region`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Search {
    Open,
    Finished,
}

/// Official `TreasureMapDoneRegionWatcher`'s params, in order.
struct DoneRegion {
    activity: u32,
    schedule: u32,
    region: u32,
}

fn load(
    world: &World,
    player: Entity,
    activity: ActivityId,
) -> Option<(TreasureMapDetailBin, Days)> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let now = world.resource::<WallClock>().now();
    let days = Days {
        begin: record.begin,
        rules: *world.resource::<DailyRules>(),
        now_secs: u32::try_from(now.0 / 1000).unwrap_or(u32::MAX),
    };
    let detail = read_detail(world, player, activity)?;

    Some((detail, days))
}

/// Official `tryRegisterActiveRegionGroups`: the active region's undone spots, revised.
fn register_active_region(world: &mut World, player: Entity, activity: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    let Some(map) = tables.maps.get(activity.0) else {
        return;
    };
    let Some((detail, days)) = load(world, player, activity) else {
        return;
    };
    let Some((index, region)) = active_region(tables, map, &detail, &days) else {
        return;
    };

    for group in undone_spots(&detail, index, region) {
        register_revised(world, player, group, region.revise_level);
    }
}

/// Official `tryUnlockBonusRegions`, registering each newly active bonus group at level 0.
fn unlock_bonuses(world: &mut World, player: Entity, activity: ActivityId, notify: Notify) {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    let Some(map) = tables.maps.get(activity.0) else {
        return;
    };
    let Some(mut detail) = read_detail::<TreasureMapDetailBin>(world, player, activity) else {
        return;
    };
    let guide = map.guide_child_quest_id;
    let guide_done = guide.0 != 0 && is_quest_finished(world, player, guide);

    let mut unlocked = Vec::new();
    for row in tables.bonus_regions.iter() {
        if !bonus_unlockable(row, &detail, guide_done) {
            continue;
        }
        let Some(bin) = detail
            .bonuses
            .iter_mut()
            .find(|bin| bin.config_id == row.id)
        else {
            continue;
        };
        if bin.is_active || bin.is_done {
            continue;
        }
        bin.is_active = true;
        unlocked.push(row.group_id);
    }
    if unlocked.is_empty() {
        return;
    }
    write_detail(world, player, activity, &detail);

    for group in unlocked {
        register(world, player, group);
    }
    if notify == Notify::Send {
        send_info(world, player, activity);
    }
}

/// A bonus group's reward take opens its challenge; it pays no tokens.
fn open_bonus(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    bonus_id: u32,
    region_count: usize,
) {
    let Some(mut detail) = read_detail::<TreasureMapDetailBin>(world, player, activity) else {
        return;
    };
    let Some(bin) = detail
        .bonuses
        .iter_mut()
        .find(|bin| bin.config_id == bonus_id)
    else {
        return;
    };
    bin.is_challenge_open = true;
    write_detail(world, player, activity, &detail);

    let opened = TreasureMapDetectorData {
        region_id: bonus_region_id(region_count, bonus_id),
        ..TreasureMapDetectorData::default()
    };
    broadcast(world, opened);
}

/// Official `onTakeGeneralRewardEvent`'s region done branch, then the fragments.
fn finish_region(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    region: &TreasureMapRegionRow,
) {
    let Some(mut detail) = read_detail::<TreasureMapDetailBin>(world, player, activity) else {
        return;
    };
    unregister(
        world,
        player,
        drawn_spots(&detail, region),
        GroupUnload::Now,
    );
    broadcast_region(world, player, activity, Search::Finished);

    if (detail.active_region_index as usize) < detail.regions.len() {
        detail.active_region_index += 1;
    }
    write_detail(world, player, activity, &detail);

    report_done(world, player, activity, region.id);
    unlock_bonuses(world, player, activity, Notify::Send);
    register_active_region(world, player, activity);
    grant_fragments(world, player, activity, region);
}

/// Official `tryGrantRandomFragments` with no tokens left: the rest of the region's share.
fn grant_fragments(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    region: &TreasureMapRegionRow,
) {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    let Some(bonus) = tables.bonus_regions.get(region.fragment_bonus_id) else {
        return;
    };
    let Some(mut detail) = read_detail::<TreasureMapDetailBin>(world, player, activity) else {
        return;
    };
    let regions = detail.regions.iter();
    let share = regions
        .filter(|bin| bin.region_id == region.id)
        .map(|bin| bin.fragment_share)
        .sum::<u32>();
    let Some(bin) = detail
        .bonuses
        .iter_mut()
        .find(|bin| bin.config_id == bonus.id)
    else {
        return;
    };

    let given = bin
        .fragments
        .values()
        .filter(|&&from| from == region.id)
        .count();
    let needed = share.saturating_sub(u32::try_from(given).unwrap_or(u32::MAX));
    let free: Vec<u32> = (0..bonus.fragment_num)
        .filter(|index| !bin.fragments.contains_key(index))
        .collect();
    let picked = {
        let mut rng = world.resource_mut::<WorldRng>();
        draw_distinct(&free, needed, &mut |bound| rng.below(bound))
    };
    if picked.is_empty() {
        return;
    }

    for index in picked {
        bin.fragments.insert(index, region.id);
    }
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

fn report_done(world: &mut World, player: Entity, activity: ActivityId, region: u32) {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let Some(schedule) = record.map(|record| record.schedule_id) else {
        return;
    };
    let done = DoneRegion {
        activity: activity.0,
        schedule: schedule.0,
        region,
    };
    let kind = WatcherTriggerType::TreasureMapDoneRegion;
    watcher::report_with(world, player, kind, &done, done_region_step);
}

/// Official `tryCorrectProgress(1)` on a full match of the three params.
fn done_region_step(config: &WatcherConfig, done: &DoneRegion) -> Option<Step> {
    let params = [config.param(0), config.param(1), config.param(2)];
    let wanted = [Some(done.activity), Some(done.schedule), Some(done.region)];

    (params == wanted).then_some(Step::Max(1))
}

/// Official `notifyDetectorData`: the active region, its undone spots unless it just finished.
fn broadcast_region(world: &mut World, player: Entity, activity: ActivityId, search: Search) {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    let Some(map) = tables.maps.get(activity.0) else {
        return;
    };
    let Some((detail, days)) = load(world, player, activity) else {
        return;
    };
    let Some((index, region)) = active_region(tables, map, &detail, &days) else {
        return;
    };

    let detected = detail.regions[index].is_region_detected;
    let mut found = TreasureMapDetectorData {
        center_pos: Some(to_vector(region.center())),
        region_id: region.id,
        radius: region.region_radius,
        is_region_detected: detected && search == Search::Open,
        ..TreasureMapDetectorData::default()
    };
    if search == Search::Open {
        let groups = undone_spots(&detail, index, region);
        let spots = spot_positions(world, map.reward_worktop_gadget_id, &groups);
        found.spot_list = spots.into_iter().map(to_vector).collect();
    }

    broadcast(world, found);
}

/// Official `worldBroadcastProto`.
fn broadcast(world: &mut World, data: TreasureMapDetectorData) {
    let notify = TreasureMapDetectorDataNotify {
        data: Some(data),
        ..TreasureMapDetectorDataNotify::default()
    };
    send(world, Recipient::World { except: None }, notify);
}

/// The first active bonus spot in range that is neither done nor opened.
fn bonus_in_range(
    world: &mut World,
    tables: &TreasureMapTables,
    detail: &TreasureMapDetailBin,
    worktop: GadgetId,
    from: Vec3,
    range: f32,
) -> Option<TreasureMapDetectorData> {
    let reads = *world.resource::<TreasureReads>();
    for bin in &detail.bonuses {
        if !bin.is_active || bin.is_done || bin.is_challenge_open {
            continue;
        }
        let Some(row) = tables.bonus_regions.get(bin.config_id) else {
            continue;
        };
        let Some(spot) = (reads.worktop_pos)(world, row.group_id, worktop) else {
            continue;
        };
        if spot.distance(from) <= range {
            return Some(TreasureMapDetectorData {
                center_pos: Some(to_vector(spot)),
                spot_list: vec![to_vector(spot)],
                region_id: bonus_region_id(tables.regions.len(), bin.config_id),
                ..TreasureMapDetectorData::default()
            });
        }
    }

    None
}

/// Official numbers bonus spots after the regions in the detector's region ids.
fn bonus_region_id(region_count: usize, bonus_id: u32) -> u32 {
    let regions = u32::try_from(region_count).unwrap_or(u32::MAX);
    regions.saturating_add(bonus_id)
}

fn spot_positions(world: &mut World, worktop: GadgetId, groups: &[GroupId]) -> Vec<Vec3> {
    let reads = *world.resource::<TreasureReads>();
    let mut spots = Vec::new();
    for &group in groups {
        spots.extend((reads.worktop_pos)(world, group, worktop));
    }
    spots
}

/// The region's drawn spot groups, official `region_to_group_coins_map_`.
fn drawn_spots(detail: &TreasureMapDetailBin, region: &TreasureMapRegionRow) -> Vec<GroupId> {
    let groups = region.group_list.iter().copied();
    groups
        .filter(|group| detail.spot_tokens.contains_key(&group.0))
        .collect()
}

fn undone_spots(
    detail: &TreasureMapDetailBin,
    index: usize,
    region: &TreasureMapRegionRow,
) -> Vec<GroupId> {
    let done = detail
        .regions
        .get(index)
        .map(|bin| bin.done_groups.as_slice());
    let done = done.unwrap_or_default();
    let mut spots = drawn_spots(detail, region);
    spots.retain(|group| !done.contains(&group.0));
    spots
}

/// Official `doRefresh`'s end: every undone spot and every active bonus still standing.
fn live_groups(tables: &TreasureMapTables, detail: &TreasureMapDetailBin) -> Vec<GroupId> {
    let mut groups = Vec::new();
    for (index, bin) in detail.regions.iter().enumerate() {
        if let Some(region) = tables.regions.get(bin.region_id) {
            groups.extend(undone_spots(detail, index, region));
        }
    }
    for bin in &detail.bonuses {
        let row = tables.bonus_regions.get(bin.config_id);
        if let Some(row) = row.filter(|_| bin.is_active && !bin.is_done) {
            groups.push(row.group_id);
        }
    }
    groups
}

fn bonus_info(
    tables: &TreasureMapTables,
    detail: &TreasureMapDetailBin,
    bin: &TreasureMapBonusBin,
) -> TreasureMapBonusChallengeInfo {
    let group = tables
        .bonus_regions
        .get(bin.config_id)
        .map(|row| row.group_id.0);
    let solution = group.and_then(|group| detail.bonus_solutions.get(&group));

    TreasureMapBonusChallengeInfo {
        fragment_map: bin.fragments.keys().map(|&index| (index, true)).collect(),
        solution_id: solution.copied().unwrap_or(0),
        config_id: bin.config_id,
        is_active: bin.is_active,
        is_done: bin.is_done,
        ..TreasureMapBonusChallengeInfo::default()
    }
}

/// Official reads the schedule's `PLAYER_LEVEL_GREATER`; the entry's open conds stand in.
fn min_open_level(world: &World, player: Entity, activity: ActivityId) -> u32 {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let calendar = world.resource::<ActivityCalendar>();
    let Some(entry) = record.and_then(|record| calendar.schedule(record.schedule_id)) else {
        return 0;
    };
    let greater = TypeName::Known(NewActivityCondType::PlayerLevelGreater);
    let level = entry
        .open_conds
        .iter()
        .find(|item| item.cond_type == greater);
    let level = level.and_then(|item| item.param(0));

    level
        .and_then(|level| u32::try_from(level).ok())
        .map_or(0, |level| level.saturating_add(1))
}

fn grant_drop(world: &mut World, player: Entity, drop_id: u32) {
    let data = world.resource::<GameData>().0.clone();
    let level = basic::level(world, player);
    let rolled = {
        let mut rng = world.resource_mut::<WorldRng>();
        drop::roll(&data, DropId(drop_id), 1, level, &mut |bound| {
            rng.below(bound)
        })
    };
    match rolled {
        Ok(items) => {
            let reason = ActionReason::limited(
                ActionReasonType::TREASURE_MAP_BONUS_LEVEL_REWARD,
                ItemLimitType::ACTIVITY_TREASURE_MAP_REWARD,
            );
            item::grant(world, player, &items, reason);
        }
        Err(error) => warn!("treasure bonus reward {drop_id} not rolled: {error}"),
    }
}

/// Each region's `sum(spot_num_list)` distinct groups in drawn order, tier by tier.
pub(crate) fn draw_spot_tokens(
    tables: &TreasureMapTables,
    below: &mut dyn FnMut(u32) -> u32,
) -> BTreeMap<u32, u32> {
    let mut tokens = BTreeMap::new();
    for region in tables.regions.iter() {
        let needed: u32 = region.spot_num_list.iter().sum();
        let drawn = draw_distinct(&region.group_list, needed, below);
        let mut drawn = drawn.into_iter();
        let tiers = region.spot_num_list.iter().zip(&region.token_num_list);
        for (&spots, &token_num) in tiers {
            for group in drawn.by_ref().take(spots as usize) {
                tokens.insert(group.0, token_num);
            }
        }
    }
    tokens
}

/// One distinct solution per bonus spot, by bonus id; spots past the solutions get none.
pub(crate) fn draw_bonus_solutions(
    tables: &TreasureMapTables,
    below: &mut dyn FnMut(u32) -> u32,
) -> BTreeMap<u32, u32> {
    let ids: Vec<u32> = tables.bonus_solutions.iter().map(|row| row.id).collect();
    let wanted = u32::try_from(tables.bonus_regions.len()).unwrap_or(u32::MAX);
    let drawn = draw_distinct(&ids, wanted, below);

    let spots = tables.bonus_regions.iter();
    spots
        .zip(drawn)
        .map(|(spot, id)| (spot.group_id.0, id))
        .collect()
}

/// The tier whose token count is `tokens` drops its misc drop when `roll` is at most its chance.
fn misc_drop(region: &TreasureMapRegionRow, tokens: u32, roll: u32) -> Option<u32> {
    let mut tiers = region
        .token_num_list
        .iter()
        .zip(&region.misc_drop_prob_list);
    let (_, &chance) = tiers.find(|(tier, _)| **tier == tokens)?;

    (roll <= chance).then_some(region.misc_drop_id)
}

/// Up to `count` items of `items`, distinct, in drawn order.
fn draw_distinct<T: Copy>(items: &[T], count: u32, below: &mut dyn FnMut(u32) -> u32) -> Vec<T> {
    let mut left = items.to_vec();
    let mut drawn = Vec::new();
    while !left.is_empty() && drawn.len() < count as usize {
        let bound = u32::try_from(left.len()).unwrap_or(u32::MAX);
        let index = below(bound) as usize;
        drawn.push(left.swap_remove(index));
    }
    drawn
}

#[cfg(test)]
mod tests {
    use open_shen_player_quest::intent::{RegisterDynamicGroup, UnregisterDynamicGroup};
    use open_shen_proto::game::{ActivityInfoNotify, TreasureMapDetectorDataNotify};
    use open_shen_resources::{
        BonusTreasureSolutionRow, NewActivityCondType, Table, TreasureMapBonusRegionRow, TypeName,
    };

    use super::*;
    use crate::lifecycle::on_general_reward_taken;
    use crate::testing::*;

    const SPOT_AT: Vec3 = Vec3::new(120.0, 0.0, 100.0);
    const BONUS_AT: Vec3 = Vec3::new(300.0, 0.0, 300.0);
    const PROBE: Probe = Probe {
        radius: 20,
        range: 90,
    };

    fn saved(harness: &Harness) -> TreasureMapDetailBin {
        let activity = ActivityId(TREASURE_MAP);
        read_detail(&harness.world, harness.player, activity).unwrap()
    }

    fn registered(harness: &Harness) -> Vec<(GroupId, u32)> {
        let registered = harness.caught().registered.iter();
        registered
            .map(|intent: &RegisterDynamicGroup| (intent.group_id, intent.revise_level))
            .collect()
    }

    fn unregistered(harness: &Harness) -> Vec<(GroupId, GroupUnload)> {
        let mut groups = Vec::new();
        for intent in &harness.caught().unregistered {
            let intent: &UnregisterDynamicGroup = intent;
            groups.extend(intent.groups.iter().map(|group| (*group, intent.unload)));
        }
        groups
    }

    fn worktops(_: &mut World, group: GroupId, gadget: GadgetId) -> Option<Vec3> {
        if gadget != TREASURE_WORKTOP {
            return None;
        }
        match group {
            TREASURE_SPOT_GROUP => Some(SPOT_AT),
            TREASURE_BONUS_GROUP => Some(BONUS_AT),
            _ => None,
        }
    }

    fn opened() -> Harness {
        let mut harness = Harness::open(TREASURE_MAP);
        let reads = TreasureReads {
            worktop_pos: worktops,
        };
        harness.world.insert_resource(reads);
        harness
    }

    fn take(harness: &mut Harness, group: GroupId) {
        on_general_reward_taken(&mut harness.world, UID, group, TREASURE_WORKTOP);
        harness.settle();
    }

    fn finish_region_one(harness: &mut Harness) {
        add_tokens(&mut harness.world, harness.player, TREASURE_SPOT_TOKENS);
        take(harness, TREASURE_SPOT_GROUP);
    }

    fn fragment_cond(bonus: u32) -> ActivityCondItem {
        ActivityCondItem {
            cond_type: TypeName::Known(NewActivityCondType::TreasureMapBonusSpotGotAnyFragment),
            params: vec![bonus.to_string().into()],
        }
    }

    #[test]
    fn regions_and_bonuses_get_their_bins_and_fragment_shares_at_start() {
        let harness = opened();

        let detail = saved(&harness);
        let regions: Vec<(u32, u32)> = detail
            .regions
            .iter()
            .map(|region| (region.region_id, region.fragment_share))
            .collect();
        assert_eq!(regions, [(1, TREASURE_FRAGMENTS), (2, 0)]);
        let bonuses: Vec<u32> = detail.bonuses.iter().map(|bonus| bonus.config_id).collect();
        assert_eq!(bonuses, [1]);
        assert_eq!(detail.active_region_index, 0);
    }

    #[test]
    fn fragments_split_evenly_with_the_remainder_drawn() {
        let region = |id, fragment_bonus_id| TreasureMapRegionRow {
            id,
            fragment_bonus_id,
            ..TreasureMapRegionRow::default()
        };
        let bonus = TreasureMapBonusRegionRow {
            id: 1,
            fragment_num: 8,
            ..TreasureMapBonusRegionRow::default()
        };
        let regions = vec![region(1, 1), region(2, 1), region(3, 1), region(4, 0)];
        let tables = TreasureMapTables {
            regions: Table::from_rows("regions", regions).unwrap(),
            bonus_regions: Table::from_rows("bonus", vec![bonus]).unwrap(),
            ..TreasureMapTables::default()
        };
        let mut first = |_: u32| 0;

        let shares = fragment_shares(&tables, &mut first);

        assert_eq!(shares, BTreeMap::from([(1, 3), (2, 2), (3, 3)]));
    }

    #[test]
    fn the_active_region_is_the_indexed_one_inside_its_days() {
        let data = test_pack();
        let tables = &data.activity().treasure_map;
        let map = tables.maps.get(TREASURE_MAP).unwrap();
        let (regions, _) = fresh_bins(tables, &BTreeMap::new());
        let mut detail = TreasureMapDetailBin {
            regions,
            ..TreasureMapDetailBin::default()
        };
        let days = |at: UnixMillis| Days {
            begin: BEGIN,
            rules: DailyRules::default(),
            now_secs: u32::try_from(at.0 / 1000).unwrap(),
        };
        let day_two = days(UnixMillis(BEGIN.0 + DAY_MS + 3_600_000));
        let active = |detail: &TreasureMapDetailBin, days: Days| {
            active_region(tables, map, detail, &days).map(|(index, row)| (index, row.id))
        };

        assert_eq!(active(&detail, days(NOW)), Some((0, 1)));
        detail.active_region_index = 1;
        assert_eq!(active(&detail, days(NOW)), None);
        assert_eq!(active(&detail, day_two), Some((1, 2)));
        assert_eq!(
            active(&detail, days(UnixMillis(BEGIN.0 + 11 * DAY_MS))),
            None
        );
        detail.active_region_index = 2;
        assert_eq!(active(&detail, day_two), None);
    }

    #[test]
    fn the_start_registers_the_active_regions_undone_groups_at_its_revise_level() {
        let harness = opened();

        assert_eq!(
            registered(&harness),
            [(TREASURE_SPOT_GROUP, TREASURE_REVISE_LEVEL)]
        );
    }

    #[test]
    fn tokens_fill_the_active_region_and_the_currency() {
        let mut region = TreasureMapRegionBin::default();

        assert_eq!(take_tokens(&mut region, 20, 15), 15);
        assert_eq!(take_tokens(&mut region, 20, 10), 5);
        assert_eq!(region.current_progress, 20);

        let mut harness = opened();
        add_tokens(&mut harness.world, harness.player, 15);
        add_tokens(&mut harness.world, harness.player, 10);
        let detail = saved(&harness);
        assert_eq!(detail.regions[0].current_progress, 20);
        assert_eq!(detail.currency_num, 20);
    }

    #[test]
    fn a_full_region_keeps_its_tokens_as_currency_only() {
        let mut region = TreasureMapRegionBin {
            current_progress: 20,
            ..TreasureMapRegionBin::default()
        };

        assert_eq!(take_tokens(&mut region, 20, 7), 7);
        assert_eq!(region.current_progress, 20);
    }

    #[test]
    fn obtained_token_items_are_added() {
        let mut harness = opened();
        let player = harness.player;
        let token = AppliedVirtual::TreasureMapToken.item_id();
        let kind = PlayerEventKind::ItemsObtained {
            items: vec![open_shen_player_core::item::ObtainedItem {
                item_id: token,
                count: 8,
                guid: None,
                new: false,
                by_overflow_transform: false,
            }],
            reason: open_shen_proto::game::ActionReasonType::TREASURE_MAP_SPOT_TOKEN,
        };
        let uid = UID;

        on_player_event(&mut harness.world, &PlayerEvent { uid, player, kind });

        assert_eq!(saved(&harness).currency_num, 8);
    }

    #[test]
    fn taking_a_spot_records_it_done_and_unregisters_it() {
        let mut harness = opened();
        add_tokens(&mut harness.world, harness.player, 5);

        take(&mut harness, TREASURE_SPOT_GROUP);

        let detail = saved(&harness);
        assert_eq!(detail.regions[0].done_groups, [TREASURE_SPOT_GROUP.0]);
        assert_eq!(detail.active_region_index, 0);
        assert_eq!(
            unregistered(&harness),
            [(TREASURE_SPOT_GROUP, GroupUnload::WhenOutOfRange)]
        );
        let notifies = harness.sent_of::<TreasureMapDetectorDataNotify>();
        let data = notifies
            .last()
            .and_then(|notify| notify.data.clone())
            .unwrap();
        assert_eq!((data.region_id, data.radius), (1, TREASURE_REGION_RADIUS));
    }

    #[test]
    fn the_last_spot_finishes_the_region_grants_its_fragments_and_registers_the_next() {
        let mut harness = opened();

        finish_region_one(&mut harness);

        let detail = saved(&harness);
        assert_eq!(detail.active_region_index, 1);
        let fragments: Vec<(u32, u32)> = detail.bonuses[0]
            .fragments
            .iter()
            .map(|(&index, &region)| (index, region))
            .collect();
        assert_eq!(fragments, [(0, 1), (1, 1), (2, 1)]);
        assert!(unregistered(&harness).contains(&(TREASURE_SPOT_GROUP, GroupUnload::Now)));
        assert!(
            !registered(&harness)
                .iter()
                .any(|(group, _)| *group == TREASURE_NEXT_GROUP)
        );

        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS + 3_600_000));
        assert!(registered(&harness).contains(&(TREASURE_NEXT_GROUP, TREASURE_REVISE_LEVEL)));
    }

    #[test]
    fn a_bonus_unlocks_once_its_region_is_reached() {
        let mut harness = opened();
        assert!(!saved(&harness).bonuses[0].is_active);

        finish_region_one(&mut harness);

        assert!(saved(&harness).bonuses[0].is_active);
        assert!(registered(&harness).contains(&(TREASURE_BONUS_GROUP, 0)));
    }

    #[test]
    fn the_bonus_gate_needs_the_guide_quest_or_its_region() {
        let at = |index| TreasureMapDetailBin {
            regions: vec![region_bin(1), region_bin(2)],
            active_region_index: index,
            ..TreasureMapDetailBin::default()
        };
        let bonus = |unlock_region_id| TreasureMapBonusRegionRow {
            unlock_region_id,
            ..TreasureMapBonusRegionRow::default()
        };

        assert!(!bonus_unlockable(&bonus(0), &at(0), false));
        assert!(bonus_unlockable(&bonus(0), &at(0), true));
        assert!(!bonus_unlockable(&bonus(2), &at(0), true));
        assert!(bonus_unlockable(&bonus(2), &at(1), false));
        assert!(!bonus_unlockable(&bonus(3), &at(1), true));
    }

    fn region_bin(region_id: u32) -> TreasureMapRegionBin {
        TreasureMapRegionBin {
            region_id,
            ..TreasureMapRegionBin::default()
        }
    }

    #[test]
    fn taking_a_bonus_reward_opens_its_challenge() {
        let mut harness = opened();
        finish_region_one(&mut harness);
        harness.sent();

        take(&mut harness, TREASURE_BONUS_GROUP);

        assert!(saved(&harness).bonuses[0].is_challenge_open);
        let notifies = harness.sent_of::<TreasureMapDetectorDataNotify>();
        let data = notifies[0].data.clone().unwrap();
        assert_eq!(data.region_id, 2 + 1);
    }

    #[test]
    fn a_won_bonus_challenge_pays_once_and_unregisters_its_group() {
        let mut harness = opened();
        finish_region_one(&mut harness);
        let player = harness.player;
        harness.sent();

        on_challenge_finished(&mut harness.world, player, TREASURE_BONUS_GROUP, 1, true);
        on_challenge_finished(&mut harness.world, player, TREASURE_BONUS_GROUP, 233, false);
        assert!(!saved(&harness).bonuses[0].is_done);
        on_challenge_finished(&mut harness.world, player, TREASURE_BONUS_GROUP, 233, true);
        on_challenge_finished(&mut harness.world, player, TREASURE_BONUS_GROUP, 233, true);
        harness.settle();

        assert!(saved(&harness).bonuses[0].is_done);
        let bonus_unloads = unregistered(&harness)
            .into_iter()
            .filter(|(group, _)| *group == TREASURE_BONUS_GROUP)
            .count();
        assert_eq!(bonus_unloads, 1);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
    }

    #[test]
    fn the_detector_finds_a_spot_in_range_and_marks_the_region() {
        let mut harness = opened();
        let player = harness.player;

        let found = detect(
            &mut harness.world,
            player,
            Vec3::new(110.0, 0.0, 100.0),
            PROBE,
        );

        let data = found.unwrap();
        assert_eq!(data.region_id, 1);
        assert!(data.is_region_detected);
        assert_eq!(data.spot_list, [to_vector(SPOT_AT)]);
        assert!(saved(&harness).regions[0].is_region_detected);
    }

    #[test]
    fn the_detector_answers_far_away_not_found_and_finished_today() {
        let mut harness = opened();
        let player = harness.player;
        let probe = |harness: &mut Harness, from: Vec3, probe: Probe| {
            detect(&mut harness.world, player, from, probe).map(|data| data.region_id)
        };
        let short = Probe {
            radius: 20,
            range: 10,
        };

        let far = probe(&mut harness, Vec3::new(300.0, 0.0, 100.0), PROBE);
        let above = probe(&mut harness, Vec3::new(100.0, 150.0, 100.0), PROBE);
        let out_of_range = probe(&mut harness, Vec3::new(100.0, 0.0, 100.0), short);
        finish_region_one(&mut harness);
        let finished = probe(&mut harness, Vec3::new(100.0, 0.0, 100.0), PROBE);
        let bonus = probe(&mut harness, Vec3::new(290.0, 0.0, 300.0), PROBE);

        assert_eq!(far, Err(Retcode::WIDGET_TREASURE_SPOT_FAR_AWAY));
        assert_eq!(above, Err(Retcode::WIDGET_TREASURE_SPOT_NOT_FOUND));
        assert_eq!(out_of_range, Err(Retcode::WIDGET_TREASURE_SPOT_NOT_FOUND));
        assert_eq!(finished, Err(Retcode::WIDGET_TREASURE_FINISHED_TODAY));
        assert_eq!(bonus, Ok(2 + 1));
    }

    #[test]
    fn the_detail_lists_regions_bonuses_and_the_close_time() {
        let harness = opened();
        let activity = ActivityId(TREASURE_MAP);

        let Some(Detail::TreasureMapInfo(info)) = detail(&harness.world, harness.player, activity)
        else {
            panic!("no treasure map detail");
        };

        let day_begin = |day| begin_secs_by_open_day(day, BEGIN, DailyRules::default());
        let regions: Vec<(u32, u32)> = info
            .region_info_list
            .iter()
            .map(|region| (region.region_id, region.start_time))
            .collect();
        assert_eq!(regions, [(1, day_begin(1)), (2, day_begin(2))]);
        assert_eq!(
            info.region_info_list[0].region_radius,
            TREASURE_REGION_RADIUS
        );
        assert_eq!(info.bonus_challenge_list[0].solution_id, 1);
        assert_eq!(info.treasure_close_time, day_begin(11));
    }

    #[test]
    fn the_detail_reports_the_currency_and_the_active_region() {
        let mut harness = opened();
        let activity = ActivityId(TREASURE_MAP);
        finish_region_one(&mut harness);

        let Some(Detail::TreasureMapInfo(info)) = detail(&harness.world, harness.player, activity)
        else {
            panic!("no treasure map detail");
        };

        let saved = saved(&harness);
        assert_eq!(info.active_region_index, 1);
        assert_ne!(saved.currency_num, 0);
        assert_eq!(info.currency_num, saved.currency_num);
    }

    #[test]
    fn the_detail_reports_region_progress_apart_from_its_goal() {
        let mut harness = opened();
        let activity = ActivityId(TREASURE_MAP);
        add_tokens(&mut harness.world, harness.player, 5);

        let Some(Detail::TreasureMapInfo(info)) = detail(&harness.world, harness.player, activity)
        else {
            panic!("no treasure map detail");
        };

        let first = &info.region_info_list[0];
        assert_eq!(first.current_progress, 5);
        assert_eq!(first.goal_points, TREASURE_SPOT_TOKENS);
    }

    #[test]
    fn the_active_index_counts_only_the_regions_sent() {
        let mut harness = opened();
        let activity = ActivityId(TREASURE_MAP);
        let mut stored = saved(&harness);
        stored.regions.insert(0, region_bin(99));
        stored.active_region_index = 2;
        write_detail(&mut harness.world, harness.player, activity, &stored);

        let Some(Detail::TreasureMapInfo(info)) = detail(&harness.world, harness.player, activity)
        else {
            panic!("no treasure map detail");
        };

        let sent: Vec<u32> = info.region_info_list.iter().map(|r| r.region_id).collect();
        assert_eq!(sent, [1, 2]);
        assert_eq!(info.active_region_index, 1);
    }

    #[test]
    fn the_fragment_cond_reads_the_bonus_fragments() {
        let mut harness = opened();
        let activity = ActivityId(TREASURE_MAP);
        let met = |harness: &Harness, bonus| {
            cond(
                &harness.world,
                harness.player,
                activity,
                &fragment_cond(bonus),
            )
        };
        assert_eq!(met(&harness, 1), Some(false));

        finish_region_one(&mut harness);

        assert_eq!(met(&harness, 1), Some(true));
        assert_eq!(met(&harness, 9), Some(false));
    }

    fn region(groups: &[u32]) -> TreasureMapRegionRow {
        TreasureMapRegionRow {
            id: 1,
            group_list: groups.iter().copied().map(GroupId).collect(),
            spot_num_list: vec![1, 2],
            token_num_list: vec![20, 8],
            misc_drop_id: 200_020_004,
            misc_drop_prob_list: vec![250, 2500],
            ..TreasureMapRegionRow::default()
        }
    }

    #[test]
    fn spot_tokens_split_by_tier_over_distinct_groups() {
        let tables = TreasureMapTables {
            regions: Table::from_rows("regions", vec![region(&[1, 2, 3, 4])]).unwrap(),
            ..TreasureMapTables::default()
        };
        let mut first = |_: u32| 0;

        let tokens = draw_spot_tokens(&tables, &mut first);

        // Index 0 then swap_remove's tail each time: 1, 4, 3.
        assert_eq!(tokens, BTreeMap::from([(1, 20), (4, 8), (3, 8)]));
    }

    #[test]
    fn bonus_solutions_are_distinct_and_keyed_by_group() {
        let spot = |id, group| TreasureMapBonusRegionRow {
            id,
            group_id: GroupId(group),
            ..TreasureMapBonusRegionRow::default()
        };
        let solution = |id| BonusTreasureSolutionRow {
            id,
            solution: vec![id],
        };
        let spots = vec![spot(1, 70), spot(2, 71), spot(3, 72)];
        let tables = TreasureMapTables {
            bonus_regions: Table::from_rows("spots", spots).unwrap(),
            bonus_solutions: Table::from_rows("solutions", vec![solution(5), solution(6)]).unwrap(),
            ..TreasureMapTables::default()
        };
        let mut last = |bound: u32| bound - 1;

        let drawn = draw_bonus_solutions(&tables, &mut last);

        assert_eq!(drawn, BTreeMap::from([(70, 6), (71, 5)]));
    }

    #[test]
    fn a_spot_rolls_its_tier_misc_drop() {
        let row = region(&[1, 2, 3]);

        assert_eq!(misc_drop(&row, 8, 2500), Some(200_020_004));
        assert_eq!(misc_drop(&row, 8, 2501), None);
        assert_eq!(misc_drop(&row, 20, 251), None);
        assert_eq!(misc_drop(&row, 5, 1), None);
    }

    #[test]
    fn the_start_draws_the_tokens_and_solutions_a_spot_then_reads() {
        let mut harness = Harness::open(TREASURE_MAP);
        let player = harness.player;
        let activity = opening_treasure_map(&harness.world, player).unwrap();
        assert_eq!(activity, ActivityId(TREASURE_MAP));

        let solution = bonus_solution(&harness.world, player, activity, TREASURE_BONUS_GROUP);
        assert_eq!(solution, Some(TREASURE_SOLUTION.to_vec()));
        assert_eq!(
            bonus_solution(&harness.world, player, activity, GroupId(1)),
            None
        );

        let reward = spot_reward(&mut harness.world, player, activity, TREASURE_SPOT_GROUP);
        assert_eq!(
            reward.map(|reward| reward.tokens),
            Some(TREASURE_SPOT_TOKENS)
        );
        assert_eq!(
            spot_reward(&mut harness.world, player, activity, GroupId(1)),
            None
        );
    }
}
