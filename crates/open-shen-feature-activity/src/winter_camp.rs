//! Official `WinterCampActivity`: its stages, snow drifts, snowmen and detail.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_watcher::table::Cx;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ActionReasonType, ItemParam, WinterCampActivityDetailInfo, WinterCampRaceStageInfo,
    WinterCampStageInfo,
};
use open_shen_resources::{
    NewActivityActionType, NewActivityType, WatcherTriggerType, WinterCampBattleRow,
    WinterCampExploreRow, WinterCampTables,
};
use open_shen_types::{DropId, GadgetId, GroupId, ItemId, ItemLimitType, Retcode};
use tracing::{debug, warn};

use crate::dungeon_context::opening_of_type;
use crate::group_bundle;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{
    WinterCampBattleBin, WinterCampDetailBin, WinterCampExploreBin, WinterCampRaceBin,
    WinterCampSnowmanBin,
};
use crate::record::{read_detail, write_detail};
use crate::vintage::day_index;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,
    on_login: start_due_stages,
    on_daily_refresh: start_due_stages,
    on_exec,
    detail,
    ..ActivityKind::base(NewActivityType::WinterCamp)
};

/// The seam's answers; until it installs them every group reads as having no gadgets.
#[derive(Resource, Clone, Copy)]
pub struct WinterCampReads {
    /// Official `getGroupGadgetNum`: the gadgets the group's script lists.
    pub group_gadgets: fn(&mut World, GroupId) -> Option<u32>,
}

impl Default for WinterCampReads {
    fn default() -> Self {
        Self {
            group_gadgets: |_, _| None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SnowDriftRefusal {
    ContentClosed,
    NoExploreStage,
    /// Not the explore stage's group.
    OtherGroup,
    Taken,
    AllTaken,
    NoDropGroup,
}

/// Official `findOpenningActivity<WinterCampActivity>`.
pub fn opening_winter_camp(world: &World, player: Entity) -> Option<ActivityId> {
    opening_of_type(world, player, NewActivityType::WinterCamp).map(|(activity, _)| activity)
}

/// Official `getExploreGroupLinkBundleId`: 0 once finished or before the first stage.
pub fn explore_bundle(world: &World, player: Entity, activity: ActivityId) -> u32 {
    let detail = read_detail::<WinterCampDetailBin>(world, player, activity).unwrap_or_default();
    let explore = detail.explore.unwrap_or_default();
    if explore.is_finished {
        return 0;
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().winter_camp.explores.get(explore.id);

    row.map_or(0, |row| row.group_link_id)
}

/// Official `getBattleGroupLinkBundleId`, as the explore one.
pub fn battle_bundle(world: &World, player: Entity, activity: ActivityId) -> u32 {
    let detail = read_detail::<WinterCampDetailBin>(world, player, activity).unwrap_or_default();
    let battle = detail.battle.unwrap_or_default();
    if battle.is_finished {
        return 0;
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().winter_camp.battles.get(battle.id);

    row.map_or(0, |row| row.group_link_id)
}

/// Official `onSnowDriftInteract`: the drop granted, if any; `drift_count` is the group's gadgets.
pub fn snow_drift(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    group: GroupId,
    config_id: u32,
    drift_count: u32,
) -> Result<Option<u32>, SnowDriftRefusal> {
    let mut detail =
        read_detail::<WinterCampDetailBin>(world, player, activity).unwrap_or_default();
    if detail.is_content_closed {
        return Err(SnowDriftRefusal::ContentClosed);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().winter_camp;
    let mut explore = detail.explore.clone().unwrap_or_default();
    let row = tables.explores.get(explore.id);
    let row = row.ok_or(SnowDriftRefusal::NoExploreStage)?;
    if row.group_id != group {
        return Err(SnowDriftRefusal::OtherGroup);
    }
    if explore.drop_records.contains_key(&config_id) {
        return Err(SnowDriftRefusal::Taken);
    }
    let taken = u32::try_from(explore.drop_records.len()).unwrap_or(u32::MAX);
    if taken >= drift_count {
        return Err(SnowDriftRefusal::AllTaken);
    }
    let drop_group = row.drop_groups.get(explore.drop_group_index as usize);
    let drop_group = drop_group.ok_or(SnowDriftRefusal::NoDropGroup)?;

    let roll = world.resource_mut::<WorldRng>().below(drift_count - taken);
    let drop_id = pick_drop(&drop_group.drop_id, &explore, roll);
    explore.drop_records.insert(config_id, drop_id.unwrap_or(0));
    let finished = explore.drop_records.len() >= drift_count as usize;
    detail.explore = Some(explore);
    write_detail(world, player, activity, &detail);

    if let Some(drop_id) = drop_id {
        grant_drop(world, player, drop_id);
    }
    if finished {
        finish_explore(world, player, activity);
    }
    Ok(drop_id)
}

/// Official `onChallengeFinishEvent` of a successful challenge, `bundle_id` its group's bundle.
pub fn battle_challenge_succeeded(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    bundle_id: u32,
    challenge_index: u32,
) -> bool {
    let Some(detail) = read_detail::<WinterCampDetailBin>(world, player, activity) else {
        return false;
    };
    let battle = detail.battle.unwrap_or_default();
    if detail.is_content_closed || battle.id == 0 || battle.is_finished {
        return false;
    }
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().winter_camp.battles.get(battle.id) else {
        warn!("winter camp battle {} has no row", battle.id);
        return false;
    };
    if row.group_link_id != bundle_id || row.challenge_index != challenge_index {
        return false;
    }

    finish_battle(world, player, activity);
    true
}

/// Official `onGalleryFinishEvent` of a triathlon gallery: true when the race's best moved.
pub fn race_settled(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    gallery_id: u32,
    score: u32,
) -> bool {
    let Some(mut detail) = read_detail::<WinterCampDetailBin>(world, player, activity) else {
        return false;
    };
    if detail.is_content_closed {
        return false;
    }
    let data = world.resource::<GameData>().0.clone();
    let mut races = data.activity().winter_camp.races.iter();
    let Some(row) = races.find(|row| row.gallery_id == gallery_id) else {
        debug!("gallery {gallery_id} is no winter camp race");
        return false;
    };
    let Some(race) = detail.races.iter_mut().find(|race| race.id == row.id) else {
        debug!("winter camp race {} is not open", row.id);
        return false;
    };
    if score <= race.max_score {
        return false;
    }

    race.max_score = score;
    write_detail(world, player, activity, &detail);
    true
}

/// Official `isValidGroupId`: the schedule's snowman row lists the snowman gadget's group.
pub fn check_snowman_group(
    world: &World,
    player: Entity,
    group_id: GroupId,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::WinterCamp);
    let (_, schedule) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = &world.resource::<GameData>().0;
    let row = data.activity().winter_camp.snowmen.get(schedule.0);
    let listed = row.is_some_and(|row| row.group_id_list.contains(&group_id));

    listed
        .then_some(())
        .ok_or(Retcode::WINTER_CAMP_GADGET_INVALID)
}

/// Official `onEditSnowmanCombinationReq` past the seam's checks, up to its info notify.
pub fn edit_snowman(
    world: &mut World,
    player: Entity,
    gadget_id: GadgetId,
    used_items: &BTreeMap<ItemId, u32>,
) -> Result<(), Retcode> {
    let activity = opening_winter_camp(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    let mut detail =
        read_detail::<WinterCampDetailBin>(world, player, activity).unwrap_or_default();
    check_used_item_limit(world, player, &detail, gadget_id, used_items)?;

    let used_items = used_items
        .iter()
        .map(|(item, count)| (item.0, *count))
        .collect();
    let snowman = WinterCampSnowmanBin {
        used_items,
        ..WinterCampSnowmanBin::default()
    };
    detail.snowmen.insert(gadget_id.0, snowman);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
    Ok(())
}

/// Official `triggerWinterCampSnowmanEdit`, which runs after the edited tree is sent.
pub fn report_snowman_edit(world: &mut World, player: Entity) {
    let Some(activity) = opening_winter_camp(world, player) else {
        return;
    };
    let detail = read_detail::<WinterCampDetailBin>(world, player, activity).unwrap_or_default();

    let kind = WatcherTriggerType::WinterCampSnowmanCompleiet;
    watcher::report_with(world, player, kind, &detail, snowman_step);
}

pub(crate) fn install_refresh(world: &mut World) {
    let kind = WatcherTriggerType::WinterCampSnowmanCompleiet;
    watcher::set_leaf_refresh(world, kind, snowmen_now);
}

/// Official `checkUsedItemNumLimit`: every snowman's parts held at once, this one's as edited.
fn check_used_item_limit(
    world: &World,
    player: Entity,
    detail: &WinterCampDetailBin,
    gadget_id: GadgetId,
    used_items: &BTreeMap<ItemId, u32>,
) -> Result<(), Retcode> {
    let mut needed = used_items.clone();
    let others = detail
        .snowmen
        .iter()
        .filter(|&(&other, _)| other != gadget_id.0);
    for (_, snowman) in others {
        for (&item, &count) in &snowman.used_items {
            let total = needed.entry(ItemId(item)).or_default();
            *total = total.saturating_add(count);
        }
    }

    let held = |(&item, &count): (&ItemId, &u32)| item::count(world, player, item) >= count;
    if !needed.iter().all(held) {
        return Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
    }
    Ok(())
}

/// Official `WinterCampSnowmanCompleteWatcher`: the snowmen of at least p0 parts, never lowered.
fn snowman_step(config: &WatcherConfig, detail: &WinterCampDetailBin) -> Option<Step> {
    let node_num = config.param(0).unwrap_or(0);
    let size = |snowman: &&WinterCampSnowmanBin| {
        let counts = snowman.used_items.values();
        counts.fold(0u32, |total, &count| total.saturating_add(count))
    };
    let complete = detail
        .snowmen
        .values()
        .filter(|snowman| size(snowman) >= node_num)
        .count();

    Some(Step::Max(u32::try_from(complete).unwrap_or(u32::MAX)))
}

/// Official `refreshProgressImpl`, over the opening winter camp's snowmen.
fn snowmen_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let activity = opening_winter_camp(cx.world, cx.player)?;
    let detail = read_detail::<WinterCampDetailBin>(cx.world, cx.player, activity)?;

    snowman_step(config, &detail)
}

/// The `roll`th drop id of the group not yet given, ascending; none past their end.
fn pick_drop(drop_ids: &[u32], explore: &WinterCampExploreBin, roll: u32) -> Option<u32> {
    let mut unused: Vec<u32> = drop_ids
        .iter()
        .copied()
        .filter(|drop_id| !explore.drop_records.values().any(|given| given == drop_id))
        .collect();
    unused.sort_unstable();
    unused.dedup();

    unused.get(roll as usize).copied()
}

/// One roll of `drop_id`, past stack limits discarded, as official `addItemBatchWithStackLimit`.
fn grant_drop(world: &mut World, player: Entity, drop_id: u32) {
    let level = basic::level(world, player);
    let reason = ActionReason::limited(
        ActionReasonType::SNOW_DRIFTS,
        ItemLimitType::WINTER_CAMP_DROP,
    );
    let rolled = item::roll_drop(world, player, DropId(drop_id), 1, level, reason.item_limit);
    let items = match rolled {
        Ok(items) => items,
        Err(error) => {
            warn!("snow drift drop {drop_id} not rolled: {error}");
            return;
        }
    };

    item::grant_with_stack_limit(world, player, &items, reason);
}

/// Official `finishExplore`: the stage's bundle goes, the next stage starts.
fn finish_explore(world: &mut World, player: Entity, activity: ActivityId) {
    let finished = explore_bundle(world, player, activity);
    let Some(mut detail) = read_detail::<WinterCampDetailBin>(world, player, activity) else {
        return;
    };
    if let Some(explore) = detail.explore.as_mut() {
        explore.is_finished = true;
    }
    let started = start_next_explore(world, player, activity, &mut detail);

    write_detail(world, player, activity, &detail);
    unregister_bundle(world, player, finished);
    register_bundles(world, player, activity, started);
}

/// Official `finishBattle`, as `finish_explore`.
fn finish_battle(world: &mut World, player: Entity, activity: ActivityId) {
    let finished = battle_bundle(world, player, activity);
    let Some(mut detail) = read_detail::<WinterCampDetailBin>(world, player, activity) else {
        return;
    };
    if let Some(battle) = detail.battle.as_mut() {
        battle.is_finished = true;
    }
    let started = start_next_battle(world, player, activity, &mut detail);

    write_detail(world, player, activity, &detail);
    unregister_bundle(world, player, finished);
    register_bundles(world, player, activity, started);
}

fn unregister_bundle(world: &mut World, player: Entity, bundle: u32) {
    if bundle != 0 {
        group_bundle::unregister(world, player, bundle);
    }
}

/// Official `onStart` draws only the drop seed: the opening execs ran with the conds before it.
fn on_start(world: &mut World, player: Entity, activity: ActivityId) {
    let mut detail =
        read_detail::<WinterCampDetailBin>(world, player, activity).unwrap_or_default();
    detail.drop_gen_index = world.resource_mut::<WorldRng>().next_u32();

    write_detail(world, player, activity, &detail);
}

/// Official `onLogin` and `onDailyRefresh`: each stage kind's next stage, if due.
fn start_due_stages(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<WinterCampDetailBin>(world, player, activity) else {
        return;
    };
    let explore = start_next_explore(world, player, activity, &mut detail);
    let battle = start_next_battle(world, player, activity, &mut detail);
    let races = start_due_races(world, player, activity, &mut detail);

    write_detail(world, player, activity, &detail);
    register_bundles(world, player, activity, explore.into_iter().chain(battle));
    open_races(world, player, activity, races);
}

/// Official `execAction`'s four winter camp actions.
fn on_exec(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    action: NewActivityActionType,
) -> bool {
    match action {
        NewActivityActionType::OpenWinterCampExplore => open_explore(world, player, activity),
        NewActivityActionType::OpenWinterCampBattle => open_battle(world, player, activity),
        NewActivityActionType::OpenWinterCampRace => open_race(world, player, activity),
        NewActivityActionType::CloseWinterCampContent => close_content(world, player, activity),
        _ => return false,
    }

    true
}

/// Official `OPEN_WINTER_CAMP_EXPLORE`: only before the first stage, which it then starts.
fn open_explore(world: &mut World, player: Entity, activity: ActivityId) {
    let mut detail =
        read_detail::<WinterCampDetailBin>(world, player, activity).unwrap_or_default();
    let explore = detail.explore.get_or_insert_default();
    if explore.id != 0 {
        return;
    }
    explore.is_finished = true;

    let started = start_next_explore(world, player, activity, &mut detail);
    write_detail(world, player, activity, &detail);
    register_bundles(world, player, activity, started);
}

/// Official `OPEN_WINTER_CAMP_BATTLE`, as the explore one.
fn open_battle(world: &mut World, player: Entity, activity: ActivityId) {
    let mut detail =
        read_detail::<WinterCampDetailBin>(world, player, activity).unwrap_or_default();
    let battle = detail.battle.get_or_insert_default();
    if battle.id != 0 {
        return;
    }
    battle.is_finished = true;

    let started = start_next_battle(world, player, activity, &mut detail);
    write_detail(world, player, activity, &detail);
    register_bundles(world, player, activity, started);
}

fn open_race(world: &mut World, player: Entity, activity: ActivityId) {
    let mut detail =
        read_detail::<WinterCampDetailBin>(world, player, activity).unwrap_or_default();
    detail.is_race_started = true;

    let races = start_due_races(world, player, activity, &mut detail);
    write_detail(world, player, activity, &detail);
    open_races(world, player, activity, races);
}

fn close_content(world: &mut World, player: Entity, activity: ActivityId) {
    let mut detail =
        read_detail::<WinterCampDetailBin>(world, player, activity).unwrap_or_default();
    detail.is_content_closed = true;
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official `tryStartNextRace` registers each started race's bundle, then resends the info.
fn open_races(world: &mut World, player: Entity, activity: ActivityId, bundles: Vec<u32>) {
    if bundles.is_empty() {
        return;
    }

    register_bundles(world, player, activity, bundles);
    send_info(world, player, activity);
}

/// Official `registerGroupBundle` after each started stage; a stage with no bundle registers none.
fn register_bundles(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    started: impl IntoIterator<Item = u32>,
) {
    for bundle in started.into_iter().filter(|&bundle| bundle != 0) {
        group_bundle::register(world, player, activity, bundle);
    }
}

/// Official `tryStartNextExplore`, answering its bundle; a stage with no drop group never starts.
fn start_next_explore(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    detail: &mut WinterCampDetailBin,
) -> Option<u32> {
    let current = detail.explore.clone().unwrap_or_default();
    if detail.is_content_closed || !current.is_finished {
        return None;
    }
    let data = world.resource::<GameData>().0.clone();
    let next = next_explore(&data.activity().winter_camp, current.id)?;
    if day_index(world, player, activity) < next.open_day || next.drop_groups.is_empty() {
        return None;
    }

    let reads = world.get_resource::<WinterCampReads>().copied();
    let gadgets = reads.unwrap_or_default().group_gadgets;
    let drop_groups = u32::try_from(next.drop_groups.len()).unwrap_or(u32::MAX);
    detail.explore = Some(WinterCampExploreBin {
        id: next.id,
        drop_group_index: detail.drop_gen_index % drop_groups,
        total_progress: gadgets(world, next.group_id).unwrap_or(0),
        ..WinterCampExploreBin::default()
    });
    Some(next.group_link_id)
}

/// Official `tryStartNextBattle`, answering the started stage's bundle.
fn start_next_battle(
    world: &World,
    player: Entity,
    activity: ActivityId,
    detail: &mut WinterCampDetailBin,
) -> Option<u32> {
    let current = detail.battle.clone().unwrap_or_default();
    if detail.is_content_closed || !current.is_finished {
        return None;
    }
    let data = world.resource::<GameData>().0.clone();
    let next = next_battle(&data.activity().winter_camp, current.id)?;
    if day_index(world, player, activity) < next.open_day {
        return None;
    }

    detail.battle = Some(WinterCampBattleBin {
        id: next.id,
        ..WinterCampBattleBin::default()
    });
    Some(next.group_link_id)
}

/// Official `tryStartNextRace` once the race exec ran: every race open by today, by id.
fn start_due_races(
    world: &World,
    player: Entity,
    activity: ActivityId,
    detail: &mut WinterCampDetailBin,
) -> Vec<u32> {
    if detail.is_content_closed || !detail.is_race_started {
        return Vec::new();
    }
    let day = day_index(world, player, activity);
    let data = world.resource::<GameData>().0.clone();

    let mut started = Vec::new();
    for row in data.activity().winter_camp.races.iter() {
        let held = detail.races.iter().any(|race| race.id == row.id);
        if day < row.open_day || held {
            continue;
        }
        let race = WinterCampRaceBin {
            id: row.id,
            ..WinterCampRaceBin::default()
        };
        detail.races.push(race);
        started.push(row.group_link_id);
    }
    detail.races.sort_by_key(|race| race.id);

    started
}

/// Official `findWinterCampNextExploreExcelConfig`: the row after `current` by priority, then id.
fn next_explore(tables: &WinterCampTables, current: u32) -> Option<&WinterCampExploreRow> {
    let mut rows: Vec<_> = tables.explores.iter().collect();
    rows.sort_by_key(|row| (row.priority, row.id));
    next_after(&rows, current, |row| row.id).copied()
}

fn next_battle(tables: &WinterCampTables, current: u32) -> Option<&WinterCampBattleRow> {
    let mut rows: Vec<_> = tables.battles.iter().collect();
    rows.sort_by_key(|row| (row.priority, row.id));
    next_after(&rows, current, |row| row.id).copied()
}

/// The first of `rows` for `current` 0, else the one after `current`.
fn next_after<R>(rows: &[R], current: u32, id: fn(&R) -> u32) -> Option<&R> {
    if current == 0 {
        return rows.first();
    }
    let at = rows.iter().position(|row| id(row) == current)?;

    rows.get(at + 1)
}

fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let saved = read_detail::<WinterCampDetailBin>(world, player, activity)?;
    let data = world.resource::<GameData>().0.clone();
    let info = detail_info(&data.activity().winter_camp, &saved);

    Some(Detail::WinterCampInfo(info))
}

/// Official `toClient`; the taken rewards and wishes stay empty, as neither is built.
fn detail_info(
    tables: &WinterCampTables,
    saved: &WinterCampDetailBin,
) -> WinterCampActivityDetailInfo {
    let explore = saved.explore.clone().unwrap_or_default();
    let mut explore_info = WinterCampStageInfo {
        id: explore.id,
        is_finished: explore.is_finished,
        ..WinterCampStageInfo::default()
    };
    if tables.explores.get(explore.id).is_some() {
        explore_info.cur_progress = u32::try_from(explore.drop_records.len()).unwrap_or(u32::MAX);
        explore_info.total_progress = explore.total_progress;
    }

    let battle = saved.battle.clone().unwrap_or_default();
    let battle_info = WinterCampStageInfo {
        id: battle.id,
        is_finished: battle.is_finished,
        cur_progress: u32::from(battle.is_finished),
        total_progress: 1,
        ..WinterCampStageInfo::default()
    };
    let race_info = |race: &WinterCampRaceBin| WinterCampRaceStageInfo {
        id: race.id,
        max_score: race.max_score,
        ..WinterCampRaceStageInfo::default()
    };

    WinterCampActivityDetailInfo {
        is_content_closed: saved.is_content_closed,
        explore_info: Some(explore_info),
        battle_info: Some(battle_info),
        race_info_list: saved.races.iter().map(race_info).collect(),
        used_item_list: used_items(saved),
        ..WinterCampActivityDetailInfo::default()
    }
}

/// Every snowman's parts summed by item, ascending.
fn used_items(saved: &WinterCampDetailBin) -> Vec<ItemParam> {
    let mut summed: BTreeMap<u32, u32> = BTreeMap::new();
    for snowman in saved.snowmen.values() {
        for (&item_id, &count) in &snowman.used_items {
            let total = summed.entry(item_id).or_default();
            *total = total.saturating_add(count);
        }
    }

    let param = |(item_id, count)| ItemParam {
        item_id,
        count,
        ..ItemParam::default()
    };
    summed.into_iter().map(param).collect()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_types::{ItemCount, UnixMillis};

    use super::*;
    use crate::testing::*;

    fn saved(harness: &Harness) -> WinterCampDetailBin {
        let activity = ActivityId(WINTER_CAMP);
        let detail = read_detail::<WinterCampDetailBin>(&harness.world, harness.player, activity);
        detail.unwrap()
    }

    fn explore(harness: &Harness) -> WinterCampExploreBin {
        saved(harness).explore.unwrap_or_default()
    }

    fn drift(harness: &mut Harness, config_id: u32) -> Result<Option<u32>, SnowDriftRefusal> {
        let (player, activity) = (harness.player, ActivityId(WINTER_CAMP));
        let group = WINTER_DRIFT_GROUP;
        let drifted = snow_drift(&mut harness.world, player, activity, group, config_id, 2);
        harness.settle();
        drifted
    }

    fn battle(harness: &mut Harness, bundle_id: u32, challenge_index: u32) -> bool {
        let (player, activity) = (harness.player, ActivityId(WINTER_CAMP));
        let world = &mut harness.world;
        let finished =
            battle_challenge_succeeded(world, player, activity, bundle_id, challenge_index);
        harness.settle();
        finished
    }

    fn race(harness: &mut Harness, gallery_id: u32, score: u32) -> bool {
        let (player, activity) = (harness.player, ActivityId(WINTER_CAMP));
        race_settled(&mut harness.world, player, activity, gallery_id, score)
    }

    fn day(harness: &mut Harness, day: u64) {
        harness.advance_to(UnixMillis(BEGIN.0 + (day - 1) * DAY_MS + 3_600_000));
    }

    #[test]
    fn the_open_exec_starts_the_first_stages_on_their_open_day() {
        let harness = Harness::open(WINTER_CAMP);
        let (player, activity) = (harness.player, ActivityId(WINTER_CAMP));

        assert_eq!(opening_winter_camp(&harness.world, player), Some(activity));
        assert_eq!(
            explore_bundle(&harness.world, player, activity),
            WINTER_EXPLORE_BUNDLES[0]
        );
        assert_eq!(
            battle_bundle(&harness.world, player, activity),
            WINTER_BATTLE_BUNDLES[0]
        );
        assert_eq!(explore(&harness).total_progress, WINTER_DRIFT_GADGETS);
    }

    #[test]
    fn a_snow_drift_drop_comes_from_the_stage_group() {
        let mut harness = Harness::open(WINTER_CAMP);

        let dropped = drift(&mut harness, 1).unwrap();
        assert!(dropped.is_none_or(|drop_id| WINTER_DROPS.contains(&drop_id)));
        assert_eq!(drift(&mut harness, 1), Err(SnowDriftRefusal::Taken));
        let other = snow_drift(
            &mut harness.world,
            harness.player,
            ActivityId(WINTER_CAMP),
            GroupId(1),
            3,
            2,
        );
        assert_eq!(other, Err(SnowDriftRefusal::OtherGroup));
    }

    #[test]
    fn the_last_snow_drift_finishes_the_stage_and_starts_the_next() {
        let mut harness = Harness::open(WINTER_CAMP);
        let (player, activity) = (harness.player, ActivityId(WINTER_CAMP));

        drift(&mut harness, 1).unwrap();
        drift(&mut harness, 2).unwrap();

        let next = explore(&harness);
        assert_eq!((next.id, next.is_finished), (2, false));
        assert!(next.drop_records.is_empty());
        assert_eq!(
            explore_bundle(&harness.world, player, activity),
            WINTER_EXPLORE_BUNDLES[1]
        );
        assert_eq!(harness.unregistered_bundles(), [WINTER_EXPLORE_BUNDLES[0]]);
    }

    #[test]
    fn each_started_stage_registers_its_group_link_bundle() {
        let mut harness = Harness::open(WINTER_CAMP);
        let [first, second] = WINTER_EXPLORE_BUNDLES;
        let [battle, _] = WINTER_BATTLE_BUNDLES;
        let [race, _] = WINTER_RACE_BUNDLES;
        assert_eq!(harness.registered_bundles(), [first, battle, race]);

        drift(&mut harness, 1).unwrap();
        drift(&mut harness, 2).unwrap();

        assert_eq!(harness.registered_bundles(), [first, battle, race, second]);
    }

    #[test]
    fn its_battle_challenge_finishes_the_stage_and_starts_the_next() {
        let mut harness = Harness::open(WINTER_CAMP);
        let (player, activity) = (harness.player, ActivityId(WINTER_CAMP));
        let [first, second] = WINTER_BATTLE_BUNDLES;

        assert!(!battle(&mut harness, first, 2));
        assert!(!battle(&mut harness, second, 1));
        assert!(battle(&mut harness, first, 1));

        let next = saved(&harness).battle.unwrap_or_default();
        assert_eq!((next.id, next.is_finished), (2, false));
        assert_eq!(battle_bundle(&harness.world, player, activity), second);
        assert_eq!(harness.unregistered_bundles(), [first]);
        assert!(harness.registered_bundles().ends_with(&[second]));
    }

    #[test]
    fn races_open_by_their_day_once_the_race_exec_ran() {
        let mut harness = Harness::open(WINTER_CAMP);
        let [first, late] = WINTER_RACE_BUNDLES;
        let race_ids = |harness: &Harness| {
            let races = saved(harness).races;
            races.iter().map(|race| race.id).collect::<Vec<_>>()
        };
        assert!(saved(&harness).is_race_started);
        assert_eq!(race_ids(&harness), [1]);

        day(&mut harness, 2);

        assert_eq!(race_ids(&harness), [1, 2]);
        let registered = harness.registered_bundles();
        assert_eq!(registered.iter().filter(|&&id| id == first).count(), 1);
        assert!(registered.ends_with(&[late]));
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let sent = infos
            .iter()
            .filter_map(|notify| notify.activity_info.as_ref());
        assert!(
            sent.map(|info| info.activity_id)
                .any(|id| id == WINTER_CAMP)
        );
    }

    #[test]
    fn a_race_keeps_its_best_score_from_its_gallery() {
        let mut harness = Harness::open(WINTER_CAMP);
        let [first, late] = WINTER_RACE_GALLERIES;

        assert!(race(&mut harness, first, 300));
        assert!(!race(&mut harness, first, 200));
        assert!(!race(&mut harness, late, 900));
        assert!(!race(&mut harness, 1, 900));

        let races = saved(&harness).races;
        assert_eq!(races.len(), 1);
        assert_eq!((races[0].id, races[0].max_score), (1, 300));
    }

    #[test]
    fn the_close_exec_closes_the_content_on_its_day() {
        let mut harness = Harness::open(WINTER_CAMP);

        day(&mut harness, WINTER_CLOSE_DAY);

        assert!(saved(&harness).is_content_closed);
        assert_eq!(drift(&mut harness, 1), Err(SnowDriftRefusal::ContentClosed));
        assert!(!race(&mut harness, WINTER_RACE_GALLERIES[0], 300));
    }

    #[test]
    fn the_detail_reports_each_stage_and_race() {
        let mut harness = Harness::open(WINTER_CAMP);
        drift(&mut harness, 1).unwrap();
        race(&mut harness, WINTER_RACE_GALLERIES[0], 300);
        let data = harness.world.resource::<GameData>().0.clone();

        let info = detail_info(&data.activity().winter_camp, &saved(&harness));

        let explore = info.explore_info.unwrap();
        let progress = (explore.cur_progress, explore.total_progress);
        assert_eq!((explore.id, explore.is_finished), (1, false));
        assert_eq!(progress, (1, WINTER_DRIFT_GADGETS));
        let battle = info.battle_info.unwrap();
        let battle_progress = (battle.cur_progress, battle.total_progress);
        assert_eq!((battle.id, battle_progress), (1, (0, 1)));
        let races: Vec<_> = info
            .race_info_list
            .iter()
            .map(|race| (race.id, race.max_score))
            .collect();
        assert_eq!(races, [(1, 300)]);
        assert!(!info.is_content_closed && info.used_item_list.is_empty());
    }

    fn give(harness: &mut Harness, item: ItemId, count: u32) {
        let items = [ItemCount { item, count }];
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut harness.world, harness.player, &items, reason);
        harness.settle();
    }

    fn build(
        harness: &mut Harness,
        gadget_id: u32,
        parts: &[(ItemId, u32)],
    ) -> Result<(), Retcode> {
        let player = harness.player;
        let used = parts.iter().copied().collect();
        let built = edit_snowman(&mut harness.world, player, GadgetId(gadget_id), &used);
        if built.is_ok() {
            report_snowman_edit(&mut harness.world, player);
        }
        harness.settle();
        built
    }

    #[test]
    fn a_snowman_needs_the_opening_camp_and_a_group_its_schedule_lists() {
        let harness = Harness::open(WINTER_CAMP);
        let closed = Harness::new();
        let check =
            |harness: &Harness, group| check_snowman_group(&harness.world, harness.player, group);

        assert_eq!(check(&harness, WINTER_SNOWMAN_GROUP), Ok(()));
        assert_eq!(
            check(&harness, WINTER_DRIFT_GROUP),
            Err(Retcode::WINTER_CAMP_GADGET_INVALID)
        );
        assert_eq!(
            check(&closed, WINTER_SNOWMAN_GROUP),
            Err(Retcode::ACTIVITY_CLOSE)
        );
    }

    #[test]
    fn every_snowmans_parts_must_be_held_at_once() {
        let mut harness = Harness::open(WINTER_CAMP);
        let [snow, _] = WINTER_SNOWMAN_ITEMS;
        give(&mut harness, snow, 2);

        let first = build(&mut harness, 1, &[(snow, 2)]);
        let second = build(&mut harness, 2, &[(snow, 1)]);
        let rebuilt = build(&mut harness, 1, &[(snow, 1)]);
        let second_again = build(&mut harness, 2, &[(snow, 1)]);

        assert_eq!(first, Ok(()));
        assert_eq!(second, Err(Retcode::ITEM_COUNT_NOT_ENOUGH));
        assert_eq!((rebuilt, second_again), (Ok(()), Ok(())));
    }

    #[test]
    fn the_detail_sums_every_snowmans_parts_by_item() {
        let mut harness = Harness::open(WINTER_CAMP);
        let [snow, ice] = WINTER_SNOWMAN_ITEMS;
        give(&mut harness, snow, 3);
        give(&mut harness, ice, 1);
        build(&mut harness, 1, &[(snow, 1), (ice, 1)]).unwrap();
        build(&mut harness, 2, &[(snow, 2)]).unwrap();
        let data = harness.world.resource::<GameData>().0.clone();

        let info = detail_info(&data.activity().winter_camp, &saved(&harness));

        let used: Vec<_> = info
            .used_item_list
            .iter()
            .map(|item| (item.item_id, item.count))
            .collect();
        assert_eq!(used, [(snow.0, 3), (ice.0, 1)]);
    }

    #[test]
    fn the_snowman_watcher_counts_the_snowmen_of_at_least_its_parts() {
        let mut harness = Harness::open(WINTER_CAMP);
        let [snow, ice] = WINTER_SNOWMAN_ITEMS;
        give(&mut harness, snow, 3);
        give(&mut harness, ice, 1);

        build(&mut harness, 1, &[(snow, 1)]).unwrap();
        let one_part = harness.watcher_cur(SNOWMAN_WATCHER);
        build(&mut harness, 1, &[(snow, 1), (ice, 1)]).unwrap();
        let one_snowman = harness.watcher_cur(SNOWMAN_WATCHER);
        build(&mut harness, 2, &[(snow, 2)]).unwrap();
        let two_snowmen = harness.watcher_cur(SNOWMAN_WATCHER);
        build(&mut harness, 2, &[(snow, 1)]).unwrap();

        assert_eq!((one_part, one_snowman, two_snowmen), (0, 1, 2));
        assert_eq!(harness.watcher_cur(SNOWMAN_WATCHER), 2);
    }

    #[test]
    fn a_snowman_watcher_counts_the_snowmen_built_before_it_was_added() {
        let mut harness = Harness::open(WINTER_CAMP);
        let (player, activity) = (harness.player, ActivityId(WINTER_CAMP));
        let mut detail = saved(&harness);
        let parts = BTreeMap::from([(WINTER_SNOWMAN_ITEMS[0].0, 2)]);
        let snowman = WinterCampSnowmanBin {
            used_items: parts,
            ..WinterCampSnowmanBin::default()
        };
        detail.snowmen.insert(1, snowman);
        write_detail(&mut harness.world, player, activity, &detail);

        harness.relog();

        assert_eq!(harness.watcher_cur(SNOWMAN_WATCHER), 1);
    }

    #[test]
    fn pick_drop_skips_given_drops_and_answers_none_past_them() {
        let mut explore = WinterCampExploreBin::default();
        explore.drop_records.insert(7, 30);

        assert_eq!(pick_drop(&[30, 20, 10], &explore, 0), Some(10));
        assert_eq!(pick_drop(&[30, 20, 10], &explore, 1), Some(20));
        assert_eq!(pick_drop(&[30, 20, 10], &explore, 2), None);
    }
}
