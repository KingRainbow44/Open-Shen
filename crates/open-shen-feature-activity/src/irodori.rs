//! Official `IrodoriActivity`: flower shelves, poetry, chess cards and entry, master levels.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_core::item;
use open_shen_player_quest::vars::{VarOp, VarWrite, write_quest_vars};
use open_shen_player_watcher::table::Cx;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    IrodoriActivityDetailInfo, IrodoriChessData, IrodoriChessLevelData, IrodoriChessMapData,
    IrodoriFlowerData, IrodoriMasterLevelDetailInfo, IrodoriMasterLevelInfo, IrodoriPoetryData,
    IrodoriPoetryThemeData, ItemParam,
};
use open_shen_resources::{
    IrodoriChessLevelRow, IrodoriChessTables, IrodoriFlowerSlot, IrodoriPoetryEntityType,
    IrodoriPoetryRow, IrodoriPoetryTables, NewActivityActionType, NewActivityCondType,
    NewActivityType, TypeName, WatcherTriggerType,
};
use open_shen_types::{DungeonId, ItemId, Retcode};
use tracing::{debug, warn};

use crate::cond_exec::{self, CondAction};
use crate::dungeon_context::{ActivityDungeon, DungeonStart, opening_of_type};
use crate::event::{IrodoriFlowerThemeFinished, IrodoriPoetryFilled, IrodoriPoetryMinReached};
use crate::ids::ActivityId;
use crate::index::ActivityIndex;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{
    IrodoriChessMapBin, IrodoriDetailBin, IrodoriFlowerShelfBin, IrodoriMasterDetailBin,
    IrodoriPoetryThemeBin,
};
use crate::record::{Activities, CondState, read_detail, write_detail};
use crate::vintage::day_index;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_login,
    on_exec,
    detail,
    ..ActivityKind::base(NewActivityType::Irodori)
};

/// A record whose open conds were met before their execs were known opens what they open.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<IrodoriDetailBin>(world, player, activity) else {
        return;
    };
    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
    else {
        return;
    };
    let met = record.conds_in(CondState::Met);
    let data = world.resource::<GameData>().0.clone();
    let conds = &data.activity().conds;

    let mut opens_chess = false;
    let mut master_levels = Vec::new();
    let rows = met.iter().filter_map(|cond| conds.get(*cond));
    for exec in rows.flat_map(|row| &row.meet_exec) {
        match cond_exec::parse(exec) {
            Ok(CondAction::Kind(NewActivityActionType::OpenIrodoriChessStage)) => {
                opens_chess = true;
            }
            Ok(CondAction::OpenIrodoriMasterStages(levels)) => master_levels.extend(levels),
            _ => {}
        }
    }

    if opens_chess && !detail.chess_open {
        detail.chess_open = true;
        write_detail(world, player, activity, &detail);
    }

    let held = &detail.master_details;
    master_levels.retain(|level_id| !held.iter().any(|held| held.level_id == *level_id));
    if !master_levels.is_empty() {
        open_master_levels(world, player, activity, &master_levels);
    }
}

/// Official `execAction`'s `OPEN_IRODORI_CHESS_STAGE`: the chess opens once.
fn on_exec(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    action: NewActivityActionType,
) -> bool {
    if action != NewActivityActionType::OpenIrodoriChessStage {
        return false;
    }

    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    if detail.chess_open {
        debug!("Irodori {}: the chess is already open", activity.0);
        return true;
    }
    detail.chess_open = true;
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
    true
}

/// Official `IrodoriMasterLevelData::init`'s difficulties.
pub(crate) const MASTER_DIFFICULTIES: [u32; 3] = [1, 2, 3];

/// Official `execAction`'s `OPEN_IRODORI_MASTER_STAGE`: each new level gets every difficulty.
pub(crate) fn open_master_levels(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    level_ids: &[u32],
) {
    let data = world.resource::<GameData>().0.clone();
    let master_levels = &data.activity().irodori_master_levels;
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();

    for &level_id in level_ids {
        let opened = detail
            .master_details
            .iter()
            .any(|held| held.level_id == level_id);
        if opened {
            debug!("Irodori master level {level_id} is already open");
            continue;
        }
        if master_levels.get(level_id).is_none() {
            warn!("Irodori master level {level_id} has no row to open");
            continue;
        }
        for difficulty in MASTER_DIFFICULTIES {
            detail.master_details.push(IrodoriMasterDetailBin {
                level_id,
                difficulty,
                ..IrodoriMasterDetailBin::default()
            });
        }
    }

    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official `equipCardForMap`.
pub fn equip_card(
    world: &mut World,
    player: Entity,
    card_id: u32,
    level_id: u32,
    is_hard_map: bool,
) -> Result<(), Retcode> {
    let activity = opening_irodori(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().irodori_chess;
    let card = tables.cards.get(card_id).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let level = tables
        .levels
        .get(level_id)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let map = tables.map_of_level(level_id, is_hard_map);
    let map = map.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    check_level_map_open(world, player, activity, &detail, level, is_hard_map)?;
    if !map.card_pool.contains(&card_id) {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }
    let held = map_bin(&mut detail, level_id, is_hard_map);
    if held.equipped_cards.contains(&card_id) {
        return Err(Retcode::IRODORI_CHESS_MAP_CARD_ALREADY_EQUIPED);
    }
    let equipped = valid_cards(tables, level_id, is_hard_map, &held.equipped_cards);
    let points = card_points(tables, &equipped).saturating_add(card.cost_points);
    if points > map.total_card_points {
        return Err(Retcode::IRODORI_CHESS_EQUIP_CARD_EXCEED_LIMIT);
    }

    let at = held
        .equipped_cards
        .binary_search(&card_id)
        .unwrap_or_else(|at| at);
    held.equipped_cards.insert(at, card_id);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
    Ok(())
}

/// Official `unequipCardForMap`; card 0 takes every card off the map.
pub fn unequip_card(
    world: &mut World,
    player: Entity,
    card_id: u32,
    level_id: u32,
    is_hard_map: bool,
) -> Result<(), Retcode> {
    let activity = opening_irodori(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().irodori_chess;
    let level = tables
        .levels
        .get(level_id)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    tables
        .map_of_level(level_id, is_hard_map)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    check_level_map_open(world, player, activity, &detail, level, is_hard_map)?;
    let held = map_bin(&mut detail, level_id, is_hard_map);
    if card_id == 0 {
        if held.equipped_cards.is_empty() {
            return Err(Retcode::IRODORI_CHESS_MAP_CARD_NOT_EQUIPED);
        }
        held.equipped_cards.clear();
    } else {
        tables.cards.get(card_id).ok_or(Retcode::NOT_FOUND_CONFIG)?;
        let at = held.equipped_cards.binary_search(&card_id);
        let at = at.map_err(|_| Retcode::IRODORI_CHESS_MAP_CARD_NOT_EQUIPED)?;
        held.equipped_cards.remove(at);
    }

    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
    Ok(())
}

/// Official `enterChessDungeon`'s checks with the equipped cards; the seam checks the world.
pub fn enter_irodori_chess(
    world: &World,
    player: Entity,
    level_id: u32,
    is_hard_map: bool,
) -> Result<DungeonStart, Retcode> {
    let activity = opening_irodori(world, player)?;
    let data = &world.resource::<GameData>().0;
    let tables = &data.activity().irodori_chess;
    let level = tables
        .levels
        .get(level_id)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let map = tables.map_of_level(level_id, is_hard_map);
    let map = map.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    check_level_map_open(world, player, activity, &detail, level, is_hard_map)?;
    let held = detail
        .chess_maps
        .iter()
        .find(|held| held.level_id == level_id && held.is_hard_map == is_hard_map);
    let equipped = held.map_or(&[][..], |held| &held.equipped_cards);
    let card_ids = valid_cards(tables, level_id, is_hard_map, equipped);
    if card_points(tables, &card_ids) > map.total_card_points {
        return Err(Retcode::IRODORI_CHESS_ENTER_FAIL_CARD_EXCEED_LIMIT);
    }

    Ok(DungeonStart {
        dungeon_id: DungeonId(map.dungeon_id),
        context: ActivityDungeon::IrodoriChess {
            level_id,
            is_hard_map,
            card_ids,
        },
        revise_level: None,
    })
}

/// Official `checkLevelMapOpen`: the chess open, the level's day come, the hard map's score.
fn check_level_map_open(
    world: &World,
    player: Entity,
    activity: ActivityId,
    detail: &IrodoriDetailBin,
    level: &IrodoriChessLevelRow,
    is_hard_map: bool,
) -> Result<(), Retcode> {
    if !detail.chess_open {
        return Err(Retcode::IRODORI_CHESS_NOT_OPEN);
    }
    if world.resource::<WallClock>().now().as_secs()
        < u64::from(level_open_time(world, player, activity, level))
    {
        return Err(Retcode::IRODORI_CHESS_LEVEL_NOT_OPEN);
    }
    if !is_hard_map {
        return Ok(());
    }

    if level.unlock_hard_score > best_score(detail, level.level_id, false) {
        return Err(Retcode::IRODORI_CHESS_MAP_NOT_OPEN);
    }
    Ok(())
}

/// The best `chess_dungeon_settled` kept for the level's normal or hard map.
fn best_score(detail: &IrodoriDetailBin, level_id: u32, is_hard_map: bool) -> u32 {
    let Some(level) = detail.chess_levels.get(&level_id) else {
        return 0;
    };
    if is_hard_map {
        level.hard_best_score
    } else {
        level.normal_best_score
    }
}

/// Official `getBeginTimeByOpenDay` of the level's `openDays` past the chess's open day, less 1.
fn level_open_time(
    world: &World,
    player: Entity,
    activity: ActivityId,
    level: &IrodoriChessLevelRow,
) -> u32 {
    let open_day = level
        .open_day()
        .saturating_add(chess_open_day(world, activity));
    let rules = *world.resource::<DailyRules>();
    let begin = world
        .get::<Activities>(player)
        .and_then(|activities| activities.get(activity))
        .map(|record| record.begin);
    let Some(begin) = begin else {
        return u32::MAX;
    };

    begin_secs_by_open_day(open_day.saturating_sub(1), begin, rules)
}

/// Official `getIrodoriChessOpenDayByActivityId`: the `DAYS_GREAT_EQUAL` of the chess open cond.
fn chess_open_day(world: &World, activity: ActivityId) -> u32 {
    let tables = world.resource::<GameData>().0.activity();
    let conds = world.resource::<ActivityIndex>().activity_conds(activity);
    let opens_chess = TypeName::Known(NewActivityActionType::OpenIrodoriChessStage);
    let days = TypeName::Known(NewActivityCondType::DaysGreatEqual);
    for cond in conds.iter().filter_map(|id| tables.conds.get(id.0)) {
        if !cond
            .meet_exec
            .iter()
            .any(|exec| exec.exec_type == opens_chess)
        {
            continue;
        }
        let day = cond.items.iter().find(|item| item.cond_type == days);
        if let Some(day) = day.and_then(|item| item.param(0)).filter(|day| *day > 0) {
            return u32::try_from(day).unwrap_or(0);
        }
    }

    0
}

/// Official `level_data_map[level]`'s normal or hard map, made on first touch.
fn map_bin(
    detail: &mut IrodoriDetailBin,
    level_id: u32,
    is_hard_map: bool,
) -> &mut IrodoriChessMapBin {
    let maps = &mut detail.chess_maps;
    let found = maps
        .iter()
        .position(|held| held.level_id == level_id && held.is_hard_map == is_hard_map);
    let at = found.unwrap_or_else(|| {
        maps.push(IrodoriChessMapBin {
            level_id,
            is_hard_map,
            ..IrodoriChessMapBin::default()
        });
        maps.len() - 1
    });
    &mut maps[at]
}

/// Official `filterValidChessCards`: cards with a row and in the map's pool.
fn valid_cards(
    tables: &IrodoriChessTables,
    level_id: u32,
    is_hard_map: bool,
    card_ids: &[u32],
) -> BTreeSet<u32> {
    let Some(map) = tables.map_of_level(level_id, is_hard_map) else {
        return BTreeSet::new();
    };
    let valid =
        |card_id: &&u32| tables.cards.get(**card_id).is_some() && map.card_pool.contains(card_id);
    card_ids.iter().filter(valid).copied().collect()
}

/// Official `calcTotalCardPoints`.
fn card_points(tables: &IrodoriChessTables, card_ids: &BTreeSet<u32>) -> u32 {
    let costs = card_ids
        .iter()
        .filter_map(|card_id| tables.cards.get(*card_id));
    costs.fold(0, |sum: u32, card| sum.saturating_add(card.cost_points))
}

/// The flower shelf's arrangement, as world-home's `check_tree` reads the request's tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlowerArrangement {
    /// Flower item to the count the arrangement uses.
    pub used: BTreeMap<u32, u32>,
    /// Items the arrangement's pass parts need owned.
    pub pass: BTreeMap<u32, u32>,
    /// Each node's slot and config id.
    pub slots: Vec<(String, u32)>,
}

/// `IrodoriEditFlowerCombinationRsp`'s flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlowerEdit {
    pub is_already_finished: bool,
    pub is_can_take_reward: bool,
}

/// Official `onEditFlowerCombinationReq` past the seam's scene, entity and tree checks.
pub fn edit_flower_combination(
    world: &mut World,
    player: Entity,
    gadget_id: u32,
    arrangement: &FlowerArrangement,
) -> Result<FlowerEdit, Retcode> {
    let activity = opening_irodori(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let themes = &data.activity().irodori_flower_themes;
    let theme = themes.iter().find(|row| row.gadget_id == gadget_id);
    let theme = theme.ok_or(Retcode::FAIL)?;
    if day_index(world, player, activity) < theme.unlock_day {
        return Err(Retcode::FAIL);
    }
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    check_used_count(world, player, &detail, gadget_id, arrangement)?;

    set_shelf(&mut detail, gadget_id, &arrangement.used);
    let mut edit = FlowerEdit::default();
    if detail.satisfied_themes.contains(&theme.theme_id) {
        edit.is_already_finished = true;
    } else {
        let groups = &data.activity().irodori_flower_groups;
        let Some(group) = groups.get(theme.group_id()) else {
            warn!("Irodori flower theme {} has no group row", theme.theme_id);
            write_detail(world, player, activity, &detail);
            return Err(Retcode::FAIL);
        };
        if is_satisfied(&group.flower_list, &arrangement.slots) {
            satisfy_theme(world, player, &mut detail, theme.theme_id);
            edit.is_can_take_reward = true;
        }
    }

    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
    Ok(edit)
}

/// Official `checkUsedCount`: every shelf's flowers held at once, and each pass part owned.
fn check_used_count(
    world: &World,
    player: Entity,
    detail: &IrodoriDetailBin,
    gadget_id: u32,
    arrangement: &FlowerArrangement,
) -> Result<(), Retcode> {
    let mut needed = arrangement.used.clone();
    let others = detail
        .flower_shelves
        .iter()
        .filter(|shelf| shelf.gadget_id != gadget_id);
    for shelf in others {
        for (&flower, &count) in &shelf.used_flowers {
            let total = needed.entry(flower).or_default();
            *total = total.saturating_add(count);
        }
    }

    for (&flower, &count) in &needed {
        if item::count(world, player, ItemId(flower)) < count {
            return Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
        }
    }
    let owned = |item: &u32| item::count(world, player, ItemId(*item)) > 0;
    if !arrangement.pass.keys().all(owned) {
        return Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
    }
    Ok(())
}

fn set_shelf(detail: &mut IrodoriDetailBin, gadget_id: u32, used: &BTreeMap<u32, u32>) {
    let shelves = &mut detail.flower_shelves;
    let used_flowers = used
        .iter()
        .map(|(flower, count)| (*flower, *count))
        .collect();
    match shelves.binary_search_by_key(&gadget_id, |shelf| shelf.gadget_id) {
        Ok(at) => shelves[at].used_flowers = used_flowers,
        Err(at) => shelves.insert(
            at,
            IrodoriFlowerShelfBin {
                gadget_id,
                used_flowers,
                ..IrodoriFlowerShelfBin::default()
            },
        ),
    }
}

/// Official `isFlowerCombinationSatisfied`: every answer slot once, with its config id.
fn is_satisfied(answer: &[IrodoriFlowerSlot], slots: &[(String, u32)]) -> bool {
    if answer.is_empty() || answer.len() != slots.len() {
        return false;
    }
    let mut seen = BTreeSet::new();
    slots.iter().all(|(slot, config_id)| {
        let wanted = answer.iter().find(|row| row.slot_identifier == *slot);
        wanted.is_some_and(|row| row.config_id == *config_id) && seen.insert(slot.as_str())
    })
}

/// Official's `IrodoriFinishFlowerThemeEvent` and the satisfied list.
fn satisfy_theme(world: &mut World, player: Entity, detail: &mut IrodoriDetailBin, theme_id: u32) {
    if let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        emit(world, IrodoriFlowerThemeFinished { uid, theme_id });
    }
    let kind = WatcherTriggerType::IrodoriFinishFlowerTheme;
    watcher::report_with(world, player, kind, &theme_id, theme_step);
    detail.satisfied_themes.push(theme_id);
}

fn opening_irodori(world: &World, player: Entity) -> Result<ActivityId, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Irodori);
    opening
        .map(|(activity, _)| activity)
        .ok_or(Retcode::ACTIVITY_CLOSE)
}

/// Official `enterChessDungeon` for the console; the level open check and card points cap are not made.
pub fn start_irodori_chess(
    world: &World,
    player: Entity,
    level_id: u32,
    is_hard_map: bool,
    card_ids: BTreeSet<u32>,
) -> Result<DungeonStart, Retcode> {
    opening_of_type(world, player, NewActivityType::Irodori).ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = &world.resource::<GameData>().0;
    let tables = &data.activity().irodori_chess;
    let level = tables.levels.get(level_id).ok_or(Retcode::FAIL)?;
    let map_id = if is_hard_map {
        level.hard_map_id
    } else {
        level.normal_map_id
    };
    let map = tables.maps.get(map_id).ok_or(Retcode::FAIL)?;

    Ok(DungeonStart {
        dungeon_id: DungeonId(map.dungeon_id),
        context: ActivityDungeon::IrodoriChess {
            level_id,
            is_hard_map,
            card_ids,
        },
        revise_level: None,
    })
}

/// Official `onChessDungeonSettle`: `Some(is_new_record)`, `None` with the Irodori closed.
pub fn chess_dungeon_settled(
    world: &mut World,
    player: Entity,
    level_id: u32,
    is_hard_map: bool,
    settle_score: u32,
) -> Option<bool> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::Irodori)?;
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    let level = detail.chess_levels.entry(level_id).or_default();
    let best = if is_hard_map {
        &mut level.hard_best_score
    } else {
        &mut level.normal_best_score
    };
    if settle_score <= *best {
        return Some(false);
    }

    *best = settle_score;
    write_detail(world, player, activity, &detail);
    let kind = WatcherTriggerType::IrodoriChessStageReachScore;
    let record = (level_id, is_hard_map, settle_score);
    watcher::report_with(world, player, kind, &record, chess_score_step);
    send_info(world, player, activity);
    Some(true)
}

pub(crate) fn install_refresh(world: &mut World) {
    let kind = WatcherTriggerType::IrodoriChessStageReachScore;
    watcher::set_leaf_refresh(world, kind, chess_score_now);
}

/// Official `IrodoriChessStageReachScoreWatcher`: p0 the level, p1 1 for hard, p2 the score.
fn chess_score_step(
    config: &WatcherConfig,
    &(level_id, is_hard_map, best): &(u32, bool, u32),
) -> Option<Step> {
    let is_hard = config.param(1).unwrap_or(0) != 0;
    let is_map = config.param(0) == Some(level_id) && is_hard == is_hard_map;

    (is_map && best >= config.param(2).unwrap_or(0)).then_some(Step::Max(1))
}

/// Official `refreshProgressImpl`: the opening Irodori's best on the watcher's map.
fn chess_score_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let activity = opening_irodori(cx.world, cx.player).ok()?;
    let detail = read_detail::<IrodoriDetailBin>(cx.world, cx.player, activity)?;
    let level_id = config.param(0)?;
    let is_hard_map = config.param(1).unwrap_or(0) != 0;
    let best = best_score(&detail, level_id, is_hard_map);

    chess_score_step(config, &(level_id, is_hard_map, best))
}

/// Official GM `IRODORI FLOWER_FINISH`; `FAIL` for a theme with no row, where official is silent.
pub fn finish_flower_theme_by_gm(
    world: &mut World,
    player: Entity,
    theme_id: u32,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Irodori);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    if data
        .activity()
        .irodori_flower_themes
        .get(theme_id)
        .is_none()
    {
        return Err(Retcode::FAIL);
    }
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    if detail.satisfied_themes.contains(&theme_id) {
        return Ok(());
    }

    satisfy_theme(world, player, &mut detail, theme_id);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    Ok(())
}

/// What the scanned entity is, official `findIndexIdByEntityInCurTheme`'s casts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoetryEntity {
    Gadget(u32),
    Monster(u32),
    Other,
}

/// Official `onScanEntityReq` past the seam's scene, MP and entity checks.
pub fn scan_entity(
    world: &mut World,
    player: Entity,
    entity: PoetryEntity,
) -> Result<IrodoriPoetryThemeData, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Irodori);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    let poetry = &data.activity().irodori_poetry;
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    let theme_id = current_theme(&detail, poetry);
    let row = poetry.themes.get(theme_id).ok_or(Retcode::FAIL)?;
    if day_index(world, player, activity) < row.unlock_day {
        return Err(Retcode::FAIL);
    }
    let (min, limit) = row.inspiration();
    let theme = theme_bin(&mut detail, theme_id);
    if progress(theme) >= limit {
        return Err(Retcode::IRODORI_POETRY_INSPIRATION_REACH_LIMIE);
    }
    let index_id = index_of(row, entity).ok_or(Retcode::FAIL)?;
    let Err(at) = theme.scanned_indexes.binary_search(&index_id) else {
        return Err(Retcode::IRODORI_POETRY_ENTITY_ALREADY_SCANNED);
    };

    theme.scanned_indexes.insert(at, index_id);
    let reached = progress(theme) == min;
    let theme_data = theme_data(row, theme);
    write_detail(world, player, activity, &detail);
    if reached && let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        emit(world, IrodoriPoetryMinReached { uid, theme_id });
    }
    send_info(world, player, activity);

    Ok(theme_data)
}

/// Official `onFillPoetryReq` past the seam's scene and MP checks.
pub fn fill_poetry(
    world: &mut World,
    player: Entity,
    theme_id: u32,
    line_id: u32,
) -> Result<IrodoriPoetryThemeData, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Irodori);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    let poetry = &data.activity().irodori_poetry;
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    if theme_id != current_theme(&detail, poetry) {
        return Err(Retcode::IRODORI_POETRY_INVALID_THEME_ID);
    }
    let row = poetry.themes.get(theme_id);
    let row = row.ok_or(Retcode::IRODORI_POETRY_INVALID_THEME_ID)?;
    if day_index(world, player, activity) < row.unlock_day {
        return Err(Retcode::FAIL);
    }
    let (min, _) = row.inspiration();
    let theme = theme_bin(&mut detail, theme_id);
    if progress(theme) < min {
        return Err(Retcode::IRODORI_POETRY_NOT_GET_ALL_INSPIRATION);
    }
    if !available_lines(row, theme).contains(&line_id) {
        return Err(Retcode::IRODORI_POETRY_INVALID_LINE_ID);
    }
    let line = poetry.lines.get(line_id);
    let line = line.ok_or(Retcode::IRODORI_POETRY_INVALID_LINE_ID)?;
    let write = VarWrite {
        index: 1,
        value: line.var,
        op: VarOp::Set,
    };
    write_quest_vars(world, player, row.main_quest_id, &[write]).map_err(|_| Retcode::FAIL)?;

    theme.selected_line = line_id;
    let theme_data = theme_data(row, theme);
    write_detail(world, player, activity, &detail);
    if let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        emit(world, IrodoriPoetryFilled { uid, theme_id });
    }
    let kind = WatcherTriggerType::IrodoriFinishPoetryTheme;
    watcher::report_with(world, player, kind, &theme_id, theme_step);
    send_info(world, player, activity);

    Ok(theme_data)
}

/// Official `cur_theme_id`: 1 at the start, one up per fill, 0 past the last row.
fn current_theme(detail: &IrodoriDetailBin, poetry: &IrodoriPoetryTables) -> u32 {
    let themes = detail.poetry_themes.iter();
    let filled = themes.filter(|theme| theme.selected_line != 0).count();
    if filled >= poetry.themes.len() {
        return 0;
    }

    u32::try_from(filled + 1).unwrap_or(0)
}

fn theme_bin(detail: &mut IrodoriDetailBin, theme_id: u32) -> &mut IrodoriPoetryThemeBin {
    let themes = &mut detail.poetry_themes;
    let at = themes.iter().position(|theme| theme.theme_id == theme_id);
    let at = at.unwrap_or_else(|| {
        themes.push(IrodoriPoetryThemeBin {
            theme_id,
            ..IrodoriPoetryThemeBin::default()
        });
        themes.len() - 1
    });
    &mut themes[at]
}

fn progress(theme: &IrodoriPoetryThemeBin) -> u32 {
    u32::try_from(theme.scanned_indexes.len()).unwrap_or(u32::MAX)
}

/// Official `findIndexIdByEntityInCurTheme`: the id the theme's entity type reads, if listed.
fn index_of(row: &IrodoriPoetryRow, entity: PoetryEntity) -> Option<u32> {
    let index_id = match (row.entity_type, entity) {
        (IrodoriPoetryEntityType::Gather, PoetryEntity::Gadget(id)) => id,
        (IrodoriPoetryEntityType::Monster, PoetryEntity::Monster(id)) => id,
        _ => return None,
    };
    row.lists_index(index_id).then_some(index_id)
}

/// Official `updateAvaliablePoetryLineIdSet`: the line of each scan config with a scanned index.
fn available_lines(row: &IrodoriPoetryRow, theme: &IrodoriPoetryThemeBin) -> Vec<u32> {
    let scanned = |ids: &[u32]| ids.iter().any(|id| theme.scanned_indexes.contains(id));
    let configs = row.scan_config_list.iter();
    let configs = configs.filter(|config| scanned(&config.index_id_list));
    let lines: BTreeSet<u32> = configs.map(|config| config.line_id).collect();
    lines.into_iter().collect()
}

/// Official `poetryThemeToClient`.
fn theme_data(row: &IrodoriPoetryRow, theme: &IrodoriPoetryThemeBin) -> IrodoriPoetryThemeData {
    let (min_progress, max_progress) = row.inspiration();
    IrodoriPoetryThemeData {
        theme_id: row.id,
        min_progress,
        max_progress,
        scanned_index_list: theme.scanned_indexes.clone(),
        progress: progress(theme),
        selected_line_id: theme.selected_line,
        line_id_list: available_lines(row, theme),
        ..IrodoriPoetryThemeData::default()
    }
}

/// Official `poetryToClient`: every row by id, an unrecorded one with only its id and bounds.
fn poetry_data(detail: &IrodoriDetailBin, poetry: &IrodoriPoetryTables) -> IrodoriPoetryData {
    let unrecorded = IrodoriPoetryThemeBin::default();
    let recorded = |row: &IrodoriPoetryRow| {
        let mut themes = detail.poetry_themes.iter();
        themes.find(|theme| theme.theme_id == row.id)
    };
    let themes = poetry.themes.iter();
    let themes = themes.map(|row| theme_data(row, recorded(row).unwrap_or(&unrecorded)));

    IrodoriPoetryData {
        theme_data_list: themes.collect(),
        cur_theme_id: current_theme(detail, poetry),
        ..IrodoriPoetryData::default()
    }
}

/// Official `IrodoriFinishFlowerThemeWatcher` and its poetry twin: `param[0]` the theme.
fn theme_step(config: &WatcherConfig, theme_id: &u32) -> Option<Step> {
    (config.param(0) == Some(*theme_id)).then_some(Step::Add(1))
}

/// Official `toClient`.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let detail = read_detail::<IrodoriDetailBin>(world, player, activity)?;
    let poetry = &world.resource::<GameData>().0.activity().irodori_poetry;
    let flower_data = IrodoriFlowerData {
        finished_theme_list: detail.satisfied_themes.clone(),
        used_flower_list: used_flowers(&detail),
        ..IrodoriFlowerData::default()
    };
    Some(Detail::IrodoriInfo(IrodoriActivityDetailInfo {
        master_level_list: master_levels(&detail),
        poetry_data: Some(poetry_data(&detail, poetry)),
        flower_data: Some(flower_data),
        chess_data: Some(chess_data(world, player, activity, &detail)),
        ..IrodoriActivityDetailInfo::default()
    }))
}

/// Official `flowerToClient`'s `used_flower_list`: every shelf's flowers summed.
fn used_flowers(detail: &IrodoriDetailBin) -> Vec<ItemParam> {
    let mut used: BTreeMap<u32, u32> = BTreeMap::new();
    for (&item_id, &count) in detail
        .flower_shelves
        .iter()
        .flat_map(|shelf| &shelf.used_flowers)
    {
        let total = used.entry(item_id).or_default();
        *total = total.saturating_add(count);
    }
    let param = |(item_id, count)| ItemParam {
        item_id,
        count,
        ..ItemParam::default()
    };
    used.into_iter().map(param).collect()
}

/// Official `chessToClient`: every level row, its maps' equipped cards filtered.
fn chess_data(
    world: &World,
    player: Entity,
    activity: ActivityId,
    detail: &IrodoriDetailBin,
) -> IrodoriChessData {
    let tables = &world.resource::<GameData>().0.activity().irodori_chess;
    let map_data = |level: &IrodoriChessLevelRow, is_hard_map| {
        let held = detail
            .chess_maps
            .iter()
            .find(|held| held.level_id == level.level_id && held.is_hard_map == is_hard_map);
        let equipped = held.map_or(&[][..], |held| &held.equipped_cards);
        let cards = valid_cards(tables, level.level_id, is_hard_map, equipped);
        IrodoriChessMapData {
            equipped_card_list: cards.into_iter().collect(),
            map_id: level.map_id(is_hard_map),
            best_score: best_score(detail, level.level_id, is_hard_map),
            ..IrodoriChessMapData::default()
        }
    };
    let level_data = |level: &IrodoriChessLevelRow| IrodoriChessLevelData {
        normal_map_data: Some(map_data(level, false)),
        hard_map_data: Some(map_data(level, true)),
        open_time: level_open_time(world, player, activity, level),
        level_id: level.level_id,
        ..IrodoriChessLevelData::default()
    };

    IrodoriChessData {
        level_data_list: tables.levels.iter().map(level_data).collect(),
        is_open: detail.chess_open,
        ..IrodoriChessData::default()
    }
}

/// Official `masterToClient`: each open level with its difficulties.
fn master_levels(detail: &IrodoriDetailBin) -> Vec<IrodoriMasterLevelInfo> {
    let mut levels: BTreeMap<u32, Vec<IrodoriMasterLevelDetailInfo>> = BTreeMap::new();
    for held in &detail.master_details {
        let info = IrodoriMasterLevelDetailInfo {
            is_have_try: held.is_have_try,
            is_finish: held.is_finish,
            min_finish_time: held.min_finish_time,
            difficulty: held.difficulty,
            ..IrodoriMasterLevelDetailInfo::default()
        };
        levels.entry(held.level_id).or_default().push(info);
    }
    let level = |(level_id, detail_info)| IrodoriMasterLevelInfo {
        detail_info,
        level_id,
        ..IrodoriMasterLevelInfo::default()
    };
    levels.into_iter().map(level).collect()
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::daily::begin_secs_by_open_day;
    use open_shen_player_core::item::ActionReason;
    use open_shen_player_quest::quest_var;
    use open_shen_player_quest::state::{ParentQuest, QuestBook};
    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_proto::game::{ActionReasonType, ActivityInfoNotify};
    use open_shen_protobuf::Message;
    use open_shen_resources::TypeName;
    use open_shen_types::{ItemCount, MainQuestId, UnixMillis};

    use super::*;
    use crate::proto::IrodoriChessLevelBin;
    use crate::testing::*;

    #[test]
    fn start_irodori_chess_needs_the_opening_activity_and_plays_the_levels_map() {
        let closed = Harness::new();
        let cards = BTreeSet::from([7, 9]);
        let closed_start = start_irodori_chess(&closed.world, closed.player, 1, false, cards);
        let harness = Harness::open(IRODORI);
        let start = |level_id, is_hard_map| {
            let cards = BTreeSet::from([7, 9]);
            start_irodori_chess(&harness.world, harness.player, level_id, is_hard_map, cards)
        };

        assert_eq!(closed_start, Err(Retcode::ACTIVITY_CLOSE));
        let expected = DungeonStart {
            dungeon_id: IRODORI_DUNGEON,
            context: ActivityDungeon::IrodoriChess {
                level_id: 1,
                is_hard_map: false,
                card_ids: BTreeSet::from([7, 9]),
            },
            revise_level: None,
        };
        assert_eq!(start(1, false), Ok(expected));
        let hard = start(1, true).map(|start| start.dungeon_id);
        assert_eq!(hard, Ok(IRODORI_HARD_DUNGEON));
        assert_eq!(start(404, false), Err(Retcode::FAIL));
    }

    fn finish(harness: &mut Harness, theme_id: u32) -> Result<(), Retcode> {
        let player = harness.player;
        let finished = finish_flower_theme_by_gm(&mut harness.world, player, theme_id);
        harness.settle();
        finished
    }

    fn satisfied(harness: &Harness) -> Vec<u32> {
        let record = harness.record(IRODORI);
        let detail = IrodoriDetailBin::decode(&record.detail[..]).unwrap();
        detail.satisfied_themes
    }

    fn theme_watcher(harness: &Harness) -> u32 {
        let id = WatcherId::new(WatcherKind::Activity, IRODORI_THEME_WATCHER);
        let progress = watcher::progress(&harness.world, harness.player, id);
        progress.map_or(0, |progress| progress.cur)
    }

    fn flower_detail(harness: &Harness) -> Option<IrodoriFlowerData> {
        let info = detail(&harness.world, harness.player, ActivityId(IRODORI))?;
        let Detail::IrodoriInfo(info) = info else {
            panic!("not an Irodori detail: {info:?}");
        };
        info.flower_data
    }

    fn scan(
        harness: &mut Harness,
        entity: PoetryEntity,
    ) -> Result<IrodoriPoetryThemeData, Retcode> {
        let player = harness.player;
        let scanned = scan_entity(&mut harness.world, player, entity);
        harness.settle();
        scanned
    }

    fn fill(
        harness: &mut Harness,
        theme_id: u32,
        line_id: u32,
    ) -> Result<IrodoriPoetryThemeData, Retcode> {
        let player = harness.player;
        let filled = fill_poetry(&mut harness.world, player, theme_id, line_id);
        harness.settle();
        filled
    }

    /// Holds both poetry themes' parent quests, so a fill can write their var 1.
    fn hold_poetry_quests(harness: &mut Harness) {
        let mains = [POETRY_MAIN, MainQuestId(POETRY_MAIN.0 + 1)];
        let book = QuestBook::with_parents(mains.map(ParentQuest::new));
        let player = harness.player;
        harness.world.entity_mut(player).insert(book);
    }

    fn poetry_detail(harness: &Harness) -> IrodoriPoetryData {
        let info = detail(&harness.world, harness.player, ActivityId(IRODORI)).unwrap();
        let Detail::IrodoriInfo(info) = info else {
            panic!("not an Irodori detail: {info:?}");
        };
        info.poetry_data.unwrap()
    }

    fn next_day(harness: &mut Harness) {
        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS));
    }

    #[test]
    fn a_scan_records_its_index_once_and_raises_the_minimum_once() {
        let mut harness = Harness::open(IRODORI);

        let first = scan(&mut harness, PoetryEntity::Gadget(702)).unwrap();
        let again = scan(&mut harness, PoetryEntity::Gadget(702));
        let second = scan(&mut harness, PoetryEntity::Gadget(701)).unwrap();
        let third = scan(&mut harness, PoetryEntity::Gadget(703)).unwrap();

        assert_eq!((first.progress, first.line_id_list), (1, vec![111]));
        assert_eq!(again, Err(Retcode::IRODORI_POETRY_ENTITY_ALREADY_SCANNED));
        assert_eq!(second.scanned_index_list, [701, 702]);
        assert_eq!((second.min_progress, second.max_progress), (2, 3));
        assert_eq!(third.line_id_list, [111, 112]);
        let reached = IrodoriPoetryMinReached {
            uid: UID,
            theme_id: 1,
        };
        assert_eq!(harness.caught().poetry_minimums, [reached]);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        assert_eq!(infos.len(), 3, "one info per recorded scan");
    }

    #[test]
    fn a_scan_of_another_type_an_unlisted_index_or_past_the_limit_is_refused() {
        let mut harness = Harness::open(IRODORI);

        let monster = scan(&mut harness, PoetryEntity::Monster(701));
        let unlisted = scan(&mut harness, PoetryEntity::Gadget(801));
        let other = scan(&mut harness, PoetryEntity::Other);
        for index_id in [701, 702, 703] {
            scan(&mut harness, PoetryEntity::Gadget(index_id)).unwrap();
        }
        let full = scan(&mut harness, PoetryEntity::Gadget(704));
        let mut closed = Harness::open(FUNGUS);
        let closed = scan(&mut closed, PoetryEntity::Gadget(701));

        for refused in [monster, unlisted, other] {
            assert_eq!(refused, Err(Retcode::FAIL));
        }
        assert_eq!(full, Err(Retcode::IRODORI_POETRY_INSPIRATION_REACH_LIMIE));
        assert_eq!(closed, Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn a_fill_writes_its_quest_var_chooses_the_line_and_moves_to_the_next_theme() {
        let mut harness = Harness::open(IRODORI);
        hold_poetry_quests(&mut harness);
        next_day(&mut harness);
        scan(&mut harness, PoetryEntity::Gadget(701)).unwrap();
        scan(&mut harness, PoetryEntity::Gadget(703)).unwrap();

        let filled = fill(&mut harness, 1, 112).unwrap();
        let refilled = fill(&mut harness, 1, 111);
        let monster = scan(&mut harness, PoetryEntity::Monster(801)).unwrap();
        fill(&mut harness, 2, 211).unwrap();

        assert_eq!(filled.selected_line_id, 112);
        assert_eq!(refilled, Err(Retcode::IRODORI_POETRY_INVALID_THEME_ID));
        assert_eq!(monster.theme_id, 2);
        let var = |main| quest_var(&harness.world, harness.player, main, 1);
        assert_eq!(var(POETRY_MAIN), Some(1));
        assert_eq!(var(MainQuestId(POETRY_MAIN.0 + 1)), Some(4));
        let fill_of = |theme_id| IrodoriPoetryFilled { uid: UID, theme_id };
        assert_eq!(harness.caught().poetry_fills, [fill_of(1), fill_of(2)]);
        let current = poetry_detail(&harness).cur_theme_id;
        assert_eq!(current, 0, "past the last theme");
    }

    #[test]
    fn a_fill_is_refused_in_officials_order() {
        let mut harness = Harness::open(IRODORI);

        let other_theme = fill(&mut harness, 2, 211);
        let too_few = fill(&mut harness, 1, 111);
        scan(&mut harness, PoetryEntity::Gadget(701)).unwrap();
        scan(&mut harness, PoetryEntity::Gadget(702)).unwrap();
        let unscanned_line = fill(&mut harness, 1, 112);
        let no_quest = fill(&mut harness, 1, 111);
        hold_poetry_quests(&mut harness);
        fill(&mut harness, 1, 111).unwrap();
        let locked = scan(&mut harness, PoetryEntity::Monster(802));
        next_day(&mut harness);
        scan(&mut harness, PoetryEntity::Monster(802)).unwrap();
        let no_line_row = fill(&mut harness, 2, 212);

        assert_eq!(other_theme, Err(Retcode::IRODORI_POETRY_INVALID_THEME_ID));
        assert_eq!(
            too_few,
            Err(Retcode::IRODORI_POETRY_NOT_GET_ALL_INSPIRATION)
        );
        assert_eq!(unscanned_line, Err(Retcode::IRODORI_POETRY_INVALID_LINE_ID));
        assert_eq!(no_quest, Err(Retcode::FAIL));
        assert_eq!(locked, Err(Retcode::FAIL));
        assert_eq!(no_line_row, Err(Retcode::IRODORI_POETRY_INVALID_LINE_ID));
        let fill_of = |theme_id| IrodoriPoetryFilled { uid: UID, theme_id };
        assert_eq!(harness.caught().poetry_fills, [fill_of(1)]);
    }

    #[test]
    fn the_detail_shows_every_poetry_theme_and_the_current_one() {
        let mut harness = Harness::open(IRODORI);
        let fresh = poetry_detail(&harness);

        scan(&mut harness, PoetryEntity::Gadget(703)).unwrap();

        assert_eq!(fresh.cur_theme_id, 1);
        let ids = fresh.theme_data_list.iter().map(|theme| theme.theme_id);
        assert_eq!(ids.collect::<Vec<_>>(), [1, 2]);
        let monsters = &fresh.theme_data_list[1];
        assert_eq!((monsters.min_progress, monsters.max_progress), (1, 2));
        assert_eq!(monsters.progress, 0);
        let scanned = &poetry_detail(&harness).theme_data_list[0];
        assert_eq!(scanned.scanned_index_list, [703]);
        assert_eq!(
            (scanned.progress, scanned.line_id_list.clone()),
            (1, vec![112])
        );
    }

    #[test]
    fn a_finished_theme_is_published_and_recorded_once() {
        let mut harness = Harness::open(IRODORI);

        assert_eq!(finish(&mut harness, 3), Ok(()));
        assert_eq!(finish(&mut harness, 1), Ok(()));
        assert_eq!(finish(&mut harness, 3), Ok(()));

        assert_eq!(satisfied(&harness), [3, 1]);
        let published = &harness.caught().flower_themes;
        let event = |theme_id| IrodoriFlowerThemeFinished { uid: UID, theme_id };
        assert_eq!(published[..], [event(3), event(1)]);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        assert_eq!(infos.len(), 2, "one info per newly satisfied theme");
    }

    #[test]
    fn an_unknown_theme_or_a_closed_activity_changes_nothing() {
        let mut harness = Harness::open(IRODORI);

        assert_eq!(finish(&mut harness, 99), Err(Retcode::FAIL));
        assert!(harness.record(IRODORI).detail.is_empty());

        let mut closed = Harness::open(FUNGUS);
        assert_eq!(finish(&mut closed, 1), Err(Retcode::ACTIVITY_CLOSE));

        for harness in [&harness, &closed] {
            assert!(harness.caught().flower_themes.is_empty());
        }
    }

    #[test]
    fn a_newly_satisfied_theme_moves_its_flower_theme_watcher_once() {
        let mut harness = Harness::open(IRODORI);

        finish(&mut harness, 1).unwrap();
        assert_eq!(theme_watcher(&harness), 0);
        finish(&mut harness, 3).unwrap();
        finish(&mut harness, 3).unwrap();

        assert_eq!(theme_watcher(&harness), 1);
    }

    #[test]
    fn the_detail_lists_the_satisfied_themes_and_nothing_else() {
        let mut harness = Harness::open(IRODORI);
        let fresh = flower_detail(&harness).unwrap_or_default();

        finish(&mut harness, 2).unwrap();
        finish(&mut harness, 4).unwrap();

        assert!(fresh.finished_theme_list.is_empty());
        let flowers = flower_detail(&harness).unwrap();
        assert_eq!(flowers.finished_theme_list, [2, 4]);
        assert!(flowers.used_flower_list.is_empty());
    }

    #[test]
    fn a_finished_theme_moves_its_flower_theme_watcher_once() {
        let mut harness = Harness::open(IRODORI);
        let watcher_of = |theme: &str| WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::IrodoriFinishFlowerTheme),
            params: [theme, "", "", "", ""].map(Box::from),
            progress: 1,
        };
        let theme_3 = WatcherId::new(WatcherKind::Activity, 12_012_303);
        let unnamed = WatcherId::new(WatcherKind::Activity, 12_012_399);
        let player = harness.player;
        watcher::add(&mut harness.world, player, theme_3, &watcher_of("3"));
        watcher::add(&mut harness.world, player, unnamed, &watcher_of(""));
        harness.settle();

        finish(&mut harness, 3).unwrap();
        finish(&mut harness, 1).unwrap();
        finish(&mut harness, 3).unwrap();

        let cur = |id| watcher::progress(&harness.world, player, id).map(|progress| progress.cur);
        assert_eq!(cur(theme_3), Some(1));
        assert_eq!(cur(unnamed), Some(0));
    }

    fn chess_day(harness: &mut Harness, day: u32) {
        let day = u64::from(day);
        harness.advance_to(UnixMillis(BEGIN.0 + (day - 1) * DAY_MS + 3_600_000));
    }

    fn info(harness: &Harness) -> IrodoriActivityDetailInfo {
        match detail(&harness.world, harness.player, ActivityId(IRODORI)) {
            Some(Detail::IrodoriInfo(info)) => info,
            Some(other) => panic!("not an Irodori detail: {other:?}"),
            None => IrodoriActivityDetailInfo::default(),
        }
    }

    fn chess(harness: &Harness) -> IrodoriChessData {
        info(harness).chess_data.unwrap_or_default()
    }

    fn equipped(harness: &Harness, level_id: u32, is_hard_map: bool) -> Vec<u32> {
        let chess = chess(harness);
        let level = chess
            .level_data_list
            .into_iter()
            .find(|level| level.level_id == level_id);
        let level = level.unwrap();
        let map = if is_hard_map {
            level.hard_map_data
        } else {
            level.normal_map_data
        };
        map.unwrap().equipped_card_list
    }

    fn equip(
        harness: &mut Harness,
        card_id: u32,
        level_id: u32,
        hard: bool,
    ) -> Result<(), Retcode> {
        let player = harness.player;
        let equipped = equip_card(&mut harness.world, player, card_id, level_id, hard);
        harness.settle();
        equipped
    }

    fn unequip(harness: &mut Harness, card_id: u32, level_id: u32) -> Result<(), Retcode> {
        let player = harness.player;
        let unequipped = unequip_card(&mut harness.world, player, card_id, level_id, false);
        harness.settle();
        unequipped
    }

    fn edit_detail(harness: &mut Harness, edit: impl FnOnce(&mut IrodoriDetailBin)) {
        let (world, player) = (&mut harness.world, harness.player);
        let activity = ActivityId(IRODORI);
        let mut detail =
            read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
        edit(&mut detail);
        write_detail(world, player, activity, &detail);
    }

    #[test]
    fn the_chess_opens_on_its_cond_day_and_each_level_a_day_after_the_last() {
        let mut harness = Harness::open(IRODORI);
        let closed = chess(&harness);

        chess_day(&mut harness, IRODORI_CHESS_DAY);

        assert!(!closed.is_open);
        let open = chess(&harness);
        assert!(open.is_open);
        let rules = *harness.world.resource::<DailyRules>();
        let day_s = |day| begin_secs_by_open_day(day, BEGIN, rules);
        let open_times: Vec<u32> = open
            .level_data_list
            .iter()
            .map(|level| level.open_time)
            .collect();
        assert_eq!(
            open_times,
            [day_s(IRODORI_CHESS_DAY), day_s(IRODORI_CHESS_DAY + 1)]
        );
        let level = &open.level_data_list[0];
        let map_ids =
            [&level.normal_map_data, &level.hard_map_data].map(|map| map.as_ref().unwrap().map_id);
        assert_eq!(map_ids, [1, 5]);
    }

    #[test]
    fn equipping_needs_the_chess_the_levels_day_the_pool_and_the_points() {
        let mut harness = Harness::open(IRODORI);
        let unopened = equip(&mut harness, 7, 1, false);
        chess_day(&mut harness, IRODORI_CHESS_DAY);
        harness.sent();

        assert_eq!(unopened, Err(Retcode::IRODORI_CHESS_NOT_OPEN));
        let early = Err(Retcode::IRODORI_CHESS_LEVEL_NOT_OPEN);
        assert_eq!(equip(&mut harness, 7, 2, false), early);
        for (card_id, level_id) in [(10, 1), (99, 1), (7, 9)] {
            let refused = equip(&mut harness, card_id, level_id, false);
            assert_eq!(refused, Err(Retcode::NOT_FOUND_CONFIG), "card {card_id}");
        }
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        assert_eq!(equip(&mut harness, 7, 1, false), Ok(()));
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
        let again = Err(Retcode::IRODORI_CHESS_MAP_CARD_ALREADY_EQUIPED);
        assert_eq!(equip(&mut harness, 7, 1, false), again);
        assert_eq!(equip(&mut harness, 9, 1, false), Ok(()));
        let over = Err(Retcode::IRODORI_CHESS_EQUIP_CARD_EXCEED_LIMIT);
        assert_eq!(equip(&mut harness, 8, 1, false), over);
        assert_eq!(equipped(&harness, 1, false), [7, 9]);
        chess_day(&mut harness, IRODORI_CHESS_DAY + 1);
        assert_eq!(equip(&mut harness, 8, 2, false), Ok(()));
    }

    #[test]
    fn a_hard_map_needs_its_normal_maps_unlock_score() {
        let mut harness = Harness::open(IRODORI);
        let player = harness.player;
        chess_day(&mut harness, IRODORI_CHESS_DAY);
        chess_dungeon_settled(&mut harness.world, player, 1, false, 99);
        let locked = equip(&mut harness, 7, 1, true);

        chess_dungeon_settled(&mut harness.world, player, 1, false, 100);

        assert_eq!(locked, Err(Retcode::IRODORI_CHESS_MAP_NOT_OPEN));
        let level = chess(&harness).level_data_list.swap_remove(0);
        assert_eq!(level.normal_map_data.unwrap().best_score, 100);
        assert_eq!(equip(&mut harness, 7, 1, true), Ok(()));
        assert_eq!(equipped(&harness, 1, true), [7]);
        assert!(equipped(&harness, 1, false).is_empty());
    }

    #[test]
    fn unequipping_takes_one_card_or_every_card_off() {
        let mut harness = Harness::open(IRODORI);
        chess_day(&mut harness, IRODORI_CHESS_DAY);
        equip(&mut harness, 7, 1, false).unwrap();
        equip(&mut harness, 9, 1, false).unwrap();

        let not_equipped = Err(Retcode::IRODORI_CHESS_MAP_CARD_NOT_EQUIPED);
        assert_eq!(unequip(&mut harness, 8, 1), not_equipped);
        assert_eq!(unequip(&mut harness, 99, 1), Err(Retcode::NOT_FOUND_CONFIG));
        assert_eq!(unequip(&mut harness, 7, 1), Ok(()));
        assert_eq!(equipped(&harness, 1, false), [9]);
        assert_eq!(unequip(&mut harness, 0, 1), Ok(()));
        assert!(equipped(&harness, 1, false).is_empty());
        assert_eq!(unequip(&mut harness, 0, 1), not_equipped);
    }

    #[test]
    fn entering_plays_the_maps_dungeon_with_its_pooled_cards_within_the_points() {
        let mut harness = Harness::open(IRODORI);
        let closed = Harness::new();
        chess_day(&mut harness, IRODORI_CHESS_DAY);
        equip(&mut harness, 7, 1, false).unwrap();
        equip(&mut harness, 9, 1, false).unwrap();
        let enter = |harness: &Harness, is_hard_map| {
            enter_irodori_chess(&harness.world, harness.player, 1, is_hard_map)
        };

        let expected = DungeonStart {
            dungeon_id: IRODORI_DUNGEON,
            context: ActivityDungeon::IrodoriChess {
                level_id: 1,
                is_hard_map: false,
                card_ids: BTreeSet::from([7, 9]),
            },
            revise_level: None,
        };
        assert_eq!(enter(&harness, false), Ok(expected));
        assert_eq!(
            enter(&harness, true),
            Err(Retcode::IRODORI_CHESS_MAP_NOT_OPEN)
        );
        assert_eq!(enter(&closed, false), Err(Retcode::ACTIVITY_CLOSE));
        edit_detail(&mut harness, |detail| {
            map_bin(detail, 1, false).equipped_cards = vec![7, 8, 9, 10];
        });
        let over = Err(Retcode::IRODORI_CHESS_ENTER_FAIL_CARD_EXCEED_LIMIT);
        assert_eq!(enter(&harness, false), over);
    }

    fn masters(harness: &Harness) -> Vec<(u32, Vec<u32>)> {
        let levels = info(harness).master_level_list.into_iter();
        let difficulties = |level: IrodoriMasterLevelInfo| {
            let held = level.detail_info.iter().map(|detail| detail.difficulty);
            (level.level_id, held.collect())
        };
        levels.map(difficulties).collect()
    }

    #[test]
    fn the_master_exec_opens_each_difficulty_of_its_level_once() {
        let mut harness = Harness::open(IRODORI);
        let early = masters(&harness);

        chess_day(&mut harness, IRODORI_MASTER_DAY);
        let opened = masters(&harness);
        let player = harness.player;
        open_master_levels(&mut harness.world, player, ActivityId(IRODORI), &[1, 404]);

        assert!(early.is_empty());
        assert_eq!(opened, [(1, vec![1, 2, 3])]);
        assert_eq!(masters(&harness), opened);
    }

    #[test]
    fn a_record_whose_open_execs_were_skipped_opens_the_chess_and_masters_on_login() {
        let mut harness = Harness::open(IRODORI);
        let as_skipped_execs = |world: &mut World, player: Entity| {
            let activity = ActivityId(IRODORI);
            let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap();
            detail.chess_open = false;
            detail.master_details.clear();
            write_detail(world, player, activity, &detail);
        };

        harness.relog_with(as_skipped_execs);
        let early = (chess(&harness).is_open, masters(&harness));
        chess_day(&mut harness, IRODORI_MASTER_DAY);
        harness.relog_with(as_skipped_execs);

        assert_eq!(early, (false, Vec::new()));
        assert!(chess(&harness).is_open);
        assert_eq!(masters(&harness), [(1, vec![1, 2, 3])]);
    }

    fn arrangement(slots: &[(&str, u32)], used: &[(ItemId, u32)]) -> FlowerArrangement {
        FlowerArrangement {
            used: used.iter().map(|(item, count)| (item.0, *count)).collect(),
            slots: slots
                .iter()
                .map(|(slot, id)| ((*slot).to_owned(), *id))
                .collect(),
            ..FlowerArrangement::default()
        }
    }

    fn arrange(
        harness: &mut Harness,
        theme_id: u32,
        arrangement: &FlowerArrangement,
    ) -> Result<FlowerEdit, Retcode> {
        let player = harness.player;
        let gadget_id = FLOWER_SHELF + theme_id - 1;
        let edited = edit_flower_combination(&mut harness.world, player, gadget_id, arrangement);
        harness.settle();
        edited
    }

    fn give(harness: &mut Harness, item: ItemId, count: u32) {
        let items = [ItemCount { item, count }];
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut harness.world, harness.player, &items, reason);
        harness.settle();
    }

    #[test]
    fn an_arrangement_matching_its_group_satisfies_the_theme_once() {
        let mut harness = Harness::open(IRODORI);
        give(&mut harness, GEM, 5);
        let right = arrangement(
            &[("FrontScene", 10_001), ("VitalFlower1", 10_014)],
            &[(GEM, 2)],
        );
        let wrong = arrangement(
            &[("FrontScene", 10_001), ("VitalFlower1", 10_013)],
            &[(GEM, 2)],
        );

        let missed = arrange(&mut harness, 1, &wrong);
        let met = arrange(&mut harness, 1, &right);
        let again = arrange(&mut harness, 1, &right);

        assert_eq!(missed, Ok(FlowerEdit::default()));
        let reward = FlowerEdit {
            is_can_take_reward: true,
            ..FlowerEdit::default()
        };
        assert_eq!(met, Ok(reward));
        let finished = FlowerEdit {
            is_already_finished: true,
            ..FlowerEdit::default()
        };
        assert_eq!(again, Ok(finished));
        assert_eq!(satisfied(&harness), [1]);
        assert_eq!(harness.caught().flower_themes.len(), 1);
    }

    #[test]
    fn a_doubled_slot_a_short_arrangement_or_a_stripped_group_satisfies_nothing() {
        let mut harness = Harness::open(IRODORI);
        let doubled = arrangement(&[("FrontScene", 10_001), ("FrontScene", 10_001)], &[]);
        let short = arrangement(&[("FrontScene", 10_001)], &[]);
        let any = arrangement(&[("FrontScene", 10_002)], &[]);

        let edits = [
            arrange(&mut harness, 1, &doubled),
            arrange(&mut harness, 1, &short),
            arrange(&mut harness, 2, &any),
        ];

        assert_eq!(edits, [Ok(FlowerEdit::default()); 3]);
        assert!(satisfied(&harness).is_empty());
    }

    #[test]
    fn a_theme_without_its_group_row_keeps_the_shelf_and_fails_unless_satisfied() {
        let mut harness = Harness::open(IRODORI);
        give(&mut harness, GEM, 1);
        let using = arrangement(&[("FrontScene", 10_001)], &[(GEM, 1)]);
        harness.sent();

        let edited = arrange(&mut harness, 5, &using);
        let notified = harness.sent_of::<ActivityInfoNotify>().len();
        finish(&mut harness, 5).unwrap();

        assert_eq!((edited, notified), (Err(Retcode::FAIL), 0));
        let used = info(&harness).flower_data.unwrap().used_flower_list;
        assert_eq!(used.iter().map(|used| used.count).sum::<u32>(), 1);
        let finished = FlowerEdit {
            is_already_finished: true,
            ..FlowerEdit::default()
        };
        assert_eq!(arrange(&mut harness, 5, &using), Ok(finished));
    }

    #[test]
    fn every_shelfs_flowers_must_be_held_at_once_and_the_detail_sums_them() {
        let mut harness = Harness::open(IRODORI);
        give(&mut harness, GEM, 3);
        let using = |count| arrangement(&[], &[(GEM, count)]);
        let mut passing = using(0);
        passing.pass.insert(MARKET_QUEST_ITEM.0, 1);

        let first = arrange(&mut harness, 2, &using(2));
        let short = arrange(&mut harness, 3, &using(2));
        let fits = arrange(&mut harness, 3, &using(1));
        let replaced = arrange(&mut harness, 2, &using(2));
        let unheld_pass = arrange(&mut harness, 1, &passing);

        assert!(first.is_ok() && fits.is_ok() && replaced.is_ok());
        assert_eq!(short, Err(Retcode::ITEM_COUNT_NOT_ENOUGH));
        assert_eq!(unheld_pass, Err(Retcode::ITEM_COUNT_NOT_ENOUGH));
        let used = info(&harness).flower_data.unwrap().used_flower_list;
        assert_eq!(
            used,
            [ItemParam {
                item_id: GEM.0,
                count: 3,
                ..ItemParam::default()
            }]
        );
    }

    #[test]
    fn an_unknown_shelf_a_locked_theme_or_a_closed_activity_is_refused() {
        let mut harness = Harness::open(IRODORI);
        let mut closed = Harness::new();
        let none = arrangement(&[], &[]);

        assert_eq!(arrange(&mut harness, 9, &none), Err(Retcode::FAIL));
        assert_eq!(arrange(&mut harness, 4, &none), Err(Retcode::FAIL));
        assert_eq!(arrange(&mut closed, 1, &none), Err(Retcode::ACTIVITY_CLOSE));
        chess_day(&mut harness, 9);
        assert_eq!(arrange(&mut harness, 4, &none), Ok(FlowerEdit::default()));
    }

    #[test]
    fn a_fill_moves_its_poetry_theme_watcher_once() {
        let mut harness = Harness::open(IRODORI);
        hold_poetry_quests(&mut harness);
        let watcher_of = |theme: &str| WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::IrodoriFinishPoetryTheme),
            params: [theme, "", "", "", ""].map(Box::from),
            progress: 1,
        };
        let theme_1 = WatcherId::new(WatcherKind::Activity, 12_012_101);
        let theme_2 = WatcherId::new(WatcherKind::Activity, 12_012_102);
        let player = harness.player;
        watcher::add(&mut harness.world, player, theme_1, &watcher_of("1"));
        watcher::add(&mut harness.world, player, theme_2, &watcher_of("2"));
        harness.settle();
        scan(&mut harness, PoetryEntity::Gadget(701)).unwrap();
        scan(&mut harness, PoetryEntity::Gadget(702)).unwrap();

        let refused = fill(&mut harness, 1, 112);
        fill(&mut harness, 1, 111).unwrap();

        assert_eq!(refused, Err(Retcode::IRODORI_POETRY_INVALID_LINE_ID));
        let cur = |id| watcher::progress(&harness.world, player, id).map(|progress| progress.cur);
        assert_eq!(cur(theme_1), Some(1));
        assert_eq!(cur(theme_2), Some(0));
    }

    fn chess_levels(harness: &Harness) -> BTreeMap<u32, IrodoriChessLevelBin> {
        let detail =
            read_detail::<IrodoriDetailBin>(&harness.world, harness.player, ActivityId(IRODORI));
        detail.map(|detail| detail.chess_levels).unwrap_or_default()
    }

    #[test]
    fn a_chess_settle_keeps_each_maps_best_and_says_when_it_is_new() {
        let mut harness = Harness::open(IRODORI);
        let player = harness.player;
        let world = &mut harness.world;

        let first = chess_dungeon_settled(world, player, 1, false, 300);
        let lower = chess_dungeon_settled(world, player, 1, false, 200);
        let hard = chess_dungeon_settled(world, player, 1, true, 100);
        let equal = chess_dungeon_settled(world, player, 1, false, 300);

        assert_eq!(
            (first, lower, hard, equal),
            (Some(true), Some(false), Some(true), Some(false))
        );
        let level = IrodoriChessLevelBin {
            normal_best_score: 300,
            hard_best_score: 100,
            ..IrodoriChessLevelBin::default()
        };
        assert_eq!(chess_levels(&harness), BTreeMap::from([(1, level)]));
    }

    #[test]
    fn a_detail_main_saved_reads_its_themes_and_chess_bests() {
        let mut harness = Harness::open(IRODORI);
        let player = harness.player;
        // Theme 1 satisfied and level 1's normal best 300, main's fields 1 and 3 only.
        let main_saved = [
            0x0a, 0x01, 0x01, 0x1a, 0x07, 0x08, 0x01, 0x12, 0x03, 0x08, 0xac, 0x02,
        ];

        let mut activities = harness.world.get_mut::<Activities>(player).unwrap();
        let record = activities.records.get_mut(&ActivityId(IRODORI)).unwrap();
        record.detail = main_saved.to_vec();

        assert_eq!(satisfied(&harness), [1]);
        let level = chess(&harness).level_data_list.swap_remove(0);
        assert_eq!(level.normal_map_data.unwrap().best_score, 300);
    }

    #[test]
    fn a_new_chess_record_moves_the_score_watchers_of_its_map_once_it_reaches_theirs() {
        let mut harness = Harness::open(IRODORI);
        let player = harness.player;
        let cur = |harness: &Harness| {
            (
                harness.watcher_cur(CHESS_SCORE_WATCHER),
                harness.watcher_cur(CHESS_HARD_SCORE_WATCHER),
            )
        };

        chess_dungeon_settled(&mut harness.world, player, 1, false, 200);
        harness.settle();
        let short = cur(&harness);
        chess_dungeon_settled(&mut harness.world, player, 2, false, 900);
        chess_dungeon_settled(&mut harness.world, player, 1, true, 100);
        harness.settle();
        let hard = cur(&harness);
        chess_dungeon_settled(&mut harness.world, player, 1, false, 300);
        harness.settle();

        assert_eq!(short, (0, 0));
        assert_eq!(hard, (0, 1));
        assert_eq!(cur(&harness), (1, 1));
    }

    #[test]
    fn a_chess_score_watcher_counts_a_best_already_held_when_it_is_added() {
        let mut harness = Harness::open(IRODORI);
        edit_detail(&mut harness, |detail| {
            detail.chess_levels.entry(1).or_default().normal_best_score = 300;
        });

        harness.relog();

        assert_eq!(harness.watcher_cur(CHESS_SCORE_WATCHER), 1);
        assert_eq!(harness.watcher_cur(CHESS_HARD_SCORE_WATCHER), 0);
    }

    #[test]
    fn a_chess_settle_with_the_irodori_closed_records_nothing() {
        let mut harness = Harness::new();
        let player = harness.player;

        let settled = chess_dungeon_settled(&mut harness.world, player, 1, false, 300);

        assert_eq!(settled, None);
    }
}
