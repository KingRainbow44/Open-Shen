//! Roguelike dungeon rooms: their kinds, states, the player's room and coins.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::life_state;
use open_shen_player_core::avatar::mirror::{by_guid, mirror_of};
use open_shen_player_core::team::specified::set_scene_team_led;
use open_shen_proto::game::{
    EnterRoguelikeDungeonNotify, RogueCellInfo, RogueCellState, RogueCellUpdateNotify,
    RogueDungeonPlayerCellChangeNotify, RoguelikeRuneRecord,
};
use open_shen_resources::{
    RogueCellType, RogueDungeonCellRow, RogueMonsterDifficulty, RogueTokenRow, RoguelikeTables,
};
use open_shen_types::{Guid, LifeState, Retcode};
use tracing::debug;

use crate::activities::roguelike::card::{
    is_mist_clear, is_spring_banned, refresh_cost, resource_bonus,
};
use crate::activities::roguelike::gadget::RoguelikeRoomsChanged;
use crate::activities::roguelike::run::{InRoguelikeLevel, SNAPSHOT, roguelike_detail};
use crate::info::{send_coin_info, send_info};
use crate::proto::{
    RoguelikeCellBin, RoguelikeChallengeCountBin, RoguelikeRuneCountBin, RoguelikeStageBin,
};
use crate::record::write_detail;

const NONE: u32 = RogueCellState::NONE.0 as u32;
const BATTLE: u32 = RogueCellState::BATTLE.0 as u32;
const SUCCESS: u32 = RogueCellState::SUCCESS.0 as u32;
const FINISH: u32 = RogueCellState::FINISH.0 as u32;
const TAKEN_CHEST: u32 = RogueCellState::TAKEN_CHEST.0 as u32;
/// The recover cell HP ratio's source, read here as a percent of max HP.
const RECOVER_HP_PERCENT: &str = "CONST_VALUE_ROGUELIKE_ACTIVITY_PARAMS";

/// The onstage list holds one to four avatars.
const MAX_ONSTAGE: usize = 4;

/// The cell state change event for the room's group, raised before the change applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellStateEvent {
    pub group_id: u32,
    pub state: u32,
    /// The normal room's pool, or the elite pool of the started difficulty, else 0.
    pub pool: u32,
}

/// The cell construct event's group and params for one room of a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellConstructed {
    pub group_id: u32,
    pub cell_id: u32,
    pub cell_type: u32,
}

/// Past the effect params and the gadgets: each room gets its kind.
pub(crate) fn construct(
    rng: &mut WorldRng,
    tables: &RoguelikeTables,
    stage: &mut RoguelikeStageBin,
) {
    // Step 1: Reset the stage and check the weight row.
    stage.cells.clear();
    stage.explored_cells.clear();
    stage.cur_cell_id = 0;
    if tables.weights.get(stage.weight_id).is_none() {
        return debug!(
            "roguelike weight {} has no row, no rooms built",
            stage.weight_id
        );
    }

    // Step 2: Split the cells into fixed kinds and free ones.
    let dungeon_id = stage.dungeon_id;
    let mut used = BTreeMap::new();
    let mut kinds: Vec<(u32, RogueCellType)> = Vec::new();
    let mut left: BTreeSet<u32> = BTreeSet::new();
    for row in tables.dungeon_cells(dungeon_id) {
        if row.special_type == RogueCellType::None {
            left.insert(row.cell_id);
        } else {
            kinds.push((row.cell_id, row.special_type));
        }
    }

    // Step 3: Draw the sequence picks from the free cells.
    for sequence in tables.dungeon_sequences(dungeon_id) {
        for picks in sequence.cells.iter().filter(|cell| cell.range.len() == 2) {
            let group: BTreeSet<u32> = sequence
                .cell_list
                .iter()
                .copied()
                .filter(|cell_id| left.contains(cell_id))
                .collect();
            let count = rng.range(picks.range[0]..=picks.range[1].max(picks.range[0]));
            let picked = if (count as usize) < group.len() {
                let weight = |&cell_id: &u32| {
                    let row = tables.cell(dungeon_id, cell_id);
                    let row = row.and_then(|row| tables.cell_weights.get(row.weight_id));

                    (cell_id, row.map_or(0, |row| row.weight(picks.cell_type)))
                };

                let mut weights: Vec<(u32, u32)> = group.iter().map(weight).collect();
                let mut picked = Vec::new();
                for _ in 0..count {
                    let Some(&cell_id) = rng.pick_weighted(&weights) else {
                        break;
                    };

                    weights.retain(|&(id, _)| id != cell_id);
                    picked.push(cell_id);
                }

                picked
            } else {
                group.into_iter().collect()
            };

            for cell_id in picked {
                left.remove(&cell_id);
                kinds.push((cell_id, picks.cell_type));
            }
        }
    }

    // Step 4: Leave the rest normal, then assign and store the cells.
    kinds.extend(
        left.into_iter()
            .map(|cell_id| (cell_id, RogueCellType::Normal)),
    );

    let assign = |(cell_id, kind)| assign_cell(rng, tables, dungeon_id, cell_id, kind, &mut used);
    let mut cells: Vec<RoguelikeCellBin> = kinds.into_iter().map(assign).collect();
    cells.sort_by_key(|cell| cell.cell_id);
    stage.cells = cells;
}

/// A normal room takes a normal pool, an elite room an easy and a hard one.
fn assign_cell(
    rng: &mut WorldRng,
    tables: &RoguelikeTables,
    dungeon_id: u32,
    cell_id: u32,
    kind: RogueCellType,
    used: &mut BTreeMap<u32, BTreeSet<u32>>,
) -> RoguelikeCellBin {
    let mut pool = |difficulty: RogueMonsterDifficulty| {
        let pools = tables.monster_pools(dungeon_id, difficulty);
        let used = used.entry(difficulty.code()).or_default();
        let fresh: Vec<u32> = pools
            .iter()
            .copied()
            .filter(|id| !used.contains(id))
            .collect();
        let from = if fresh.is_empty() { pools } else { &fresh };
        if from.is_empty() {
            debug!("roguelike dungeon {dungeon_id} has no {difficulty:?} monster pool");
            return 0;
        }

        let picked = from[rng.below(from.len() as u32) as usize];
        used.insert(picked);

        picked
    };

    let mut cell = RoguelikeCellBin {
        cell_id,
        cell_type: kind.code(),
        ..RoguelikeCellBin::default()
    };

    match kind {
        RogueCellType::Normal => cell.normal_pool = pool(RogueMonsterDifficulty::Normal),
        RogueCellType::Elite => {
            cell.elite_easy_pool = pool(RogueMonsterDifficulty::EliteEasy);
            cell.elite_hard_pool = pool(RogueMonsterDifficulty::EliteHard);
        }
        _ => {}
    }

    cell
}

/// The room's events on a level the player just entered.
pub fn constructed_cells(world: &World, player: Entity) -> Vec<CellConstructed> {
    let Some((_, detail)) = roguelike_detail(world, player) else {
        return Vec::new();
    };

    let Some(stage) = running_level(&detail.stages) else {
        return Vec::new();
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let event = |cell: &RoguelikeCellBin| {
        let row = tables.cell(stage.dungeon_id, cell.cell_id)?;
        Some(CellConstructed {
            group_id: row.group_id,
            cell_id: cell.cell_id,
            cell_type: cell.cell_type,
        })
    };

    stage.cells.iter().filter_map(event).collect()
}

/// `None` without a running level or the group's room.
pub fn cell_state(world: &World, player: Entity, group_id: u32) -> Option<u32> {
    let (_, detail) = roguelike_detail(world, player)?;
    let stage = running_level(&detail.stages)?;
    let data = world.resource::<GameData>().0.clone();
    let row = room_of_group(&data.activity().roguelike, stage, group_id)?;
    let cell = stage
        .cells
        .iter()
        .find(|cell| cell.cell_id == row.cell_id)?;

    Some(cell.state)
}

/// The state change script checks into its event.
///
/// `None` when the state is the same.
pub fn script_state_event(
    world: &World,
    player: Entity,
    group_id: u32,
    state: u32,
) -> Result<Option<CellStateEvent>, Retcode> {
    let (_, detail) = roguelike_detail(world, player).ok_or(Retcode::FAIL)?;
    let stage = running_level(&detail.stages).ok_or(Retcode::FAIL)?;
    let data = world.resource::<GameData>().0.clone();
    let row = room_of_group(&data.activity().roguelike, stage, group_id).ok_or(Retcode::FAIL)?;
    let cell = stage.cells.iter().find(|cell| cell.cell_id == row.cell_id);
    let cell = cell.ok_or(Retcode::FAIL)?;
    if cell.cell_type == RogueCellType::Init.code() {
        return Err(Retcode::FAIL);
    }

    Ok(state_event(cell, row.group_id, state, None))
}

/// The normal and elite challenge starts up to the event.
pub fn challenge_event(
    world: &World,
    player: Entity,
    cell_id: u32,
    elite_hard: Option<bool>,
) -> Result<CellStateEvent, Retcode> {
    let (_, detail) = roguelike_detail(world, player).ok_or(Retcode::FAIL)?;
    let stage = running_level(&detail.stages).ok_or(Retcode::FAIL)?;
    let cell = stage.cells.iter().find(|cell| cell.cell_id == cell_id);
    let cell = cell.ok_or(Retcode::ROGUELIKE_CELL_NOT_FOUND)?;
    let kind = match elite_hard {
        Some(_) => RogueCellType::Elite,
        None => RogueCellType::Normal,
    };

    if cell.cell_type != kind.code() {
        return Err(Retcode::ROGUELIKE_CELL_NOT_FOUND);
    }

    if cell.state != NONE {
        return Err(Retcode::ROGUELIKE_CELL_ALREADY_FINISHED);
    }

    if world.get::<InRoguelikeLevel>(player).is_none() {
        return Err(Retcode::ROGUELIKE_NOT_IN_ROGUE_DUNGEON);
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().roguelike.cell(stage.dungeon_id, cell_id);
    let row = row.ok_or(Retcode::FAIL)?;

    state_event(cell, row.group_id, BATTLE, elite_hard).ok_or(Retcode::FAIL)
}

/// The cell state change's event.
///
/// The elite overload's pool is the started one.
pub(crate) fn state_event(
    cell: &RoguelikeCellBin,
    group_id: u32,
    state: u32,
    elite_hard: Option<bool>,
) -> Option<CellStateEvent> {
    if cell.state == state {
        return None;
    }
    let pool = match elite_hard {
        Some(true) => cell.elite_hard_pool,
        Some(false) => cell.elite_easy_pool,
        None if cell.cell_type == RogueCellType::Normal.code() => cell.normal_pool,
        None => 0,
    };

    Some(CellStateEvent { group_id, state, pool })
}

/// After the cell state change event ran.
///
/// An elite start keeps its difficulty.
pub fn change_cell_state(
    world: &mut World,
    player: Entity,
    event: CellStateEvent,
    elite_hard: Option<bool>,
) -> Result<(), Retcode> {
    let (activity, mut detail) = roguelike_detail(world, player).ok_or(Retcode::FAIL)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let stage = running_level_mut(&mut detail.stages).ok_or(Retcode::FAIL)?;
    let row = room_of_group(tables, stage, event.group_id).ok_or(Retcode::FAIL)?;
    let dungeon_id = stage.dungeon_id;
    let cell = stage
        .cells
        .iter_mut()
        .find(|cell| cell.cell_id == row.cell_id);
    let cell = cell.ok_or(Retcode::FAIL)?;
    let kind = RogueCellType::from_code(cell.cell_type).unwrap_or_default();
    let allowed = match event.state {
        BATTLE => matches!(
            kind,
            RogueCellType::Elite | RogueCellType::Normal | RogueCellType::Boss
        ),
        TAKEN_CHEST => kind == RogueCellType::Chest,
        _ => true,
    };

    if !allowed {
        return Err(Retcode::FAIL);
    }

    cell.state = event.state;
    if let Some(hard) = elite_hard {
        let difficulty = if hard {
            RogueMonsterDifficulty::EliteHard
        } else {
            RogueMonsterDifficulty::EliteEasy
        };
        cell.elite_difficulty = difficulty.code();
    }

    let info = cell_info(dungeon_id, row.id, cell);
    write_detail(world, player, activity, &detail);
    let notify = RogueCellUpdateNotify {
        cell_info: Some(info),
        ..RogueCellUpdateNotify::default()
    };

    crate::send_to(world, player, notify);
    rooms_changed(world, player);

    Ok(())
}

/// The player's room and the explored set, also between two levels.
pub fn enter_cell(world: &mut World, player: Entity, group_id: u32) -> Result<(), Retcode> {
    let (activity, mut detail) = roguelike_detail(world, player).ok_or(Retcode::FAIL)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let stage = detail.stages.iter_mut().find(|bin| bin.is_in_combat);
    let stage = stage.ok_or(Retcode::FAIL)?;
    let row = room_of_group(tables, stage, group_id).ok_or(Retcode::FAIL)?;
    if !stage.cells.iter().any(|cell| cell.cell_id == row.cell_id) {
        return Err(Retcode::FAIL);
    }

    let old_cell_id = stage.cur_cell_id;
    stage.cur_cell_id = row.cell_id;
    if let Err(at) = stage.explored_cells.binary_search(&row.cell_id) {
        stage.explored_cells.insert(at, row.cell_id);
    }

    write_detail(world, player, activity, &detail);
    if old_cell_id != row.cell_id {
        let notify = RogueDungeonPlayerCellChangeNotify {
            cell_id: row.cell_id,
            old_cell_id,
            ..RogueDungeonPlayerCellChangeNotify::default()
        };
        crate::send_to(world, player, notify);
    }

    send_info(world, player, activity);

    Ok(())
}

/// The boss room borders a room reached from the start.
pub fn boss_prev_cells_finished(world: &World, player: Entity) -> bool {
    let Some((_, detail)) = roguelike_detail(world, player) else {
        return false;
    };

    let Some(stage) = running_level(&detail.stages) else {
        return false;
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let rows: BTreeMap<u32, &RogueDungeonCellRow> = tables
        .dungeon_cells(stage.dungeon_id)
        .map(|row| (row.cell_id, row))
        .collect();
    let cells: BTreeMap<u32, &RoguelikeCellBin> = stage
        .cells
        .iter()
        .map(|cell| (cell.cell_id, cell))
        .collect();
    if cells.is_empty() && !rows.is_empty() {
        return false;
    }

    let Some(init) = rows.values().find(|row| row.is_init_cell) else {
        return true;
    };

    if !cells.contains_key(&init.cell_id) {
        return true;
    }

    let boss = RogueCellType::Boss.code();
    let mut bosses = cells.values().filter(|cell| cell.cell_type == boss);
    let (Some(boss), None) = (bosses.next(), bosses.next()) else {
        return false;
    };

    let mut seen = BTreeSet::from([init.cell_id]);
    let mut todo = vec![init.cell_id];
    while let Some(cell_id) = todo.pop() {
        let next = rows
            .get(&cell_id)
            .map_or(&[][..], |row| &row.adjacency_cell_list);
        for &adjacent in next {
            let Some(cell) = cells.get(&adjacent) else {
                return false;
            };

            if is_passed(cell) && seen.insert(adjacent) {
                todo.push(adjacent);
            }
        }
    }

    let boss_row = rows.get(&boss.cell_id);
    let borders = boss_row.map_or(&[][..], |row| &row.adjacency_cell_list);

    borders.iter().any(|cell_id| seen.contains(cell_id))
}

/// A combat room left mid-fight is fought again from the start.
pub(crate) fn clear_when_temp_leave(stage: &mut RoguelikeStageBin) {
    for cell in &mut stage.cells {
        let kind = RogueCellType::from_code(cell.cell_type).unwrap_or_default();
        let is_combat = matches!(
            kind,
            RogueCellType::Elite | RogueCellType::Normal | RogueCellType::Boss
        );
        if is_combat && cell.state == BATTLE {
            cell.state = NONE;
        }
    }
}

/// Every normal, elite and boss room of the level finished.
pub(crate) fn all_fights_finished(stage: &RoguelikeStageBin) -> bool {
    stage.cells.iter().all(|cell| {
        let kind = RogueCellType::from_code(cell.cell_type).unwrap_or_default();
        let is_combat = matches!(
            kind,
            RogueCellType::Elite | RogueCellType::Normal | RogueCellType::Boss
        );

        !is_combat || cell.state == FINISH
    })
}

fn is_passed(cell: &RoguelikeCellBin) -> bool {
    let kind = RogueCellType::from_code(cell.cell_type).unwrap_or_default();
    match kind {
        RogueCellType::Elite | RogueCellType::Normal | RogueCellType::Boss => cell.state == FINISH,
        RogueCellType::Chest => matches!(cell.state, TAKEN_CHEST | FINISH | SUCCESS),
        _ => matches!(cell.state, SUCCESS | FINISH),
    }
}

/// A challenge settle won in a room: coin A paid, B and C cached by difficulty.
pub fn settle_challenge(world: &mut World, player: Entity, group_id: u32) {
    // Step 1: Find the running level and the room of the group.
    let Some((activity, mut detail)) = roguelike_detail(world, player) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let Some(stage) = running_level_mut(&mut detail.stages) else {
        return;
    };

    let Some(row) = room_of_group(tables, stage, group_id) else {
        return;
    };

    let Some(cell) = stage.cells.iter().find(|cell| cell.cell_id == row.cell_id) else {
        return;
    };

    // Step 2: Work out the challenge difficulty.
    let Some(difficulty) = challenge_difficulty(cell) else {
        return;
    };

    let Some(stage_row) = tables.stages.get(stage.stage_id) else {
        return;
    };

    // Step 3: Work out the coins the room pays.
    let bonus = resource_bonus(tables, stage);
    let token = tables.token(stage.stage_id, stage.cur_level, difficulty);
    let rolled = token.map_or_else(RolledCoins::default, |token| {
        roll_coins(&mut world.resource_mut::<WorldRng>(), token, bonus)
    });
    let RolledCoins { coin_a, coin_b, coin_c } = rolled;

    stage.cached_coin_b_num = stage.cached_coin_b_num.saturating_add(coin_b);

    let reached = stage.coin_c_num.saturating_add(stage.cached_coin_c_num);
    let room = stage_row.max_coin.saturating_sub(reached);
    stage.cached_coin_c_num += coin_c.min(room);

    // Step 4: Book the coins and the finished challenge.
    book_challenge(stage, difficulty.code(), coin_b, coin_c);
    detail.coin_a = detail.coin_a.saturating_add(coin_a);

    write_detail(world, player, activity, &detail);
    if coin_a > 0 {
        send_coin_info(world, player, activity);
    }

    send_info(world, player, activity);
}

/// The difficulty a room's challenge plays at, `None` for a room without one.
fn challenge_difficulty(cell: &RoguelikeCellBin) -> Option<RogueMonsterDifficulty> {
    let elite = [
        RogueMonsterDifficulty::EliteEasy,
        RogueMonsterDifficulty::EliteHard,
    ]
    .into_iter()
    .find(|difficulty| difficulty.code() == cell.elite_difficulty);

    match RogueCellType::from_code(cell.cell_type).unwrap_or_default() {
        RogueCellType::Boss => Some(RogueMonsterDifficulty::Boss),
        RogueCellType::Elite => Some(elite.unwrap_or_default()),
        RogueCellType::Normal => Some(RogueMonsterDifficulty::Normal),
        _ => {
            debug!("roguelike room {} has no challenge", cell.cell_id);
            None
        }
    }
}

/// The coins a room's token row paid.
#[derive(Default)]
struct RolledCoins {
    coin_a: u32,
    coin_b: u32,
    coin_c: u32,
}

/// Rolls the coins A, B and C a token row pays, coin A scaled by the resource bonus.
fn roll_coins(rng: &mut WorldRng, token: &RogueTokenRow, bonus: f32) -> RolledCoins {
    let mut roll = |counts: &[u32]| match *counts {
        [count] => count,
        [low, high] => rng.range(low..=high.max(low)),
        _ => 0,
    };
    let coin_a = (roll(&token.coin_a_num) as f32 * (bonus + 1.0)) as u32;

    RolledCoins {
        coin_a,
        coin_b: roll(&token.coin_b_num),
        coin_c: roll(&token.coin_c_num),
    }
}

/// Adds a won challenge's coins to the stage's count of its difficulty, keeping the list sorted.
fn book_challenge(stage: &mut RoguelikeStageBin, code: u32, coin_b: u32, coin_c: u32) {
    let at = stage
        .finished_challenges
        .partition_point(|count| count.difficulty < code);
    if stage
        .finished_challenges
        .get(at)
        .is_none_or(|count| count.difficulty != code)
    {
        let count = RoguelikeChallengeCountBin {
            difficulty: code,
            ..RoguelikeChallengeCountBin::default()
        };
        stage.finished_challenges.insert(at, count);
    }

    let count = &mut stage.finished_challenges[at];
    count.cell_num += 1;
    count.coin_b = count.coin_b.saturating_add(coin_b);
    count.coin_c = count.coin_c.saturating_add(coin_c);
}

/// Sends all data with the rune records.
pub fn enter_notify(
    world: &World,
    player: Entity,
    revise_monster_level: u32,
) -> Option<EnterRoguelikeDungeonNotify> {
    let (_, detail) = roguelike_detail(world, player)?;
    let stage = running_level(&detail.stages)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let mirrors = |guids: &[u64]| -> Vec<u64> {
        let mirror = |&guid: &u64| mirror_of(world, player, Guid(guid), SNAPSHOT);
        guids.iter().filter_map(mirror).map(|guid| guid.0).collect()
    };

    let info = |cell: &RoguelikeCellBin| {
        let row = tables.cell(stage.dungeon_id, cell.cell_id)?;
        Some((cell.cell_id, cell_info(stage.dungeon_id, row.id, cell)))
    };

    let (refresh_cost_item_id, refresh_cost_item_count) =
        refresh_cost(tables, stage).unwrap_or_default();
    let rune = |rune: &RoguelikeRuneCountBin| RoguelikeRuneRecord {
        rune_id: rune.rune_id,
        left_count: rune.left_count,
        max_count: rune.max_count,
        ..RoguelikeRuneRecord::default()
    };

    Some(EnterRoguelikeDungeonNotify {
        dungeon_weight_config_id: stage.weight_id,
        dungeon_id: stage.dungeon_id,
        onstage_avatar_guid_list: mirrors(&stage.onstage_guids),
        backstage_avatar_guid_list: mirrors(&stage.backstage_guids),
        cell_info_map: stage.cells.iter().filter_map(info).collect(),
        explored_cell_list: stage.explored_cells.clone(),
        cur_cell_id: stage.cur_cell_id,
        cur_level: stage.cur_level,
        stage_id: stage.stage_id,
        revise_monster_level,
        rune_record_list: stage.runes.iter().map(rune).collect(),
        is_mist_clear: is_mist_clear(tables, stage),
        refresh_cost_item_id,
        refresh_cost_item_count,
        bonus_resource_prop: resource_bonus(tables, stage),
        ..EnterRoguelikeDungeonNotify::default()
    })
}

/// Switching avatars in a spring room: the listed copies field, the rest wait backstage.
pub fn switch_avatar(
    world: &mut World,
    player: Entity,
    dungeon_id: u32,
    cell_id: u32,
    onstage: &[Guid],
    cur: Guid,
) -> Result<Vec<Guid>, Retcode> {
    // Step 1: Check the level, the spring room and the picked team.
    let (activity, mut detail) = roguelike_detail(world, player).ok_or(Retcode::FAIL)?;
    let stage = running_level_mut(&mut detail.stages).ok_or(Retcode::FAIL)?;
    if world.get::<InRoguelikeLevel>(player).is_none() || stage.dungeon_id != dungeon_id {
        return Err(Retcode::FAIL);
    }

    let cell = stage.cells.iter().find(|cell| cell.cell_id == cell_id);
    if cell.is_none_or(|cell| cell.cell_type != RogueCellType::Spring.code()) {
        return Err(Retcode::FAIL);
    }

    if onstage.is_empty() || onstage.len() > MAX_ONSTAGE {
        return Err(Retcode::FAIL);
    }

    if !onstage.contains(&cur) {
        return Err(Retcode::CAN_NOT_FIND_AVATAR);
    }

    // Step 2: Sort the picked avatars into joining and leaving.
    let copies = |guids: &[u64]| -> Vec<(Guid, u64)> {
        let copy = |&guid: &u64| Some((mirror_of(world, player, Guid(guid), SNAPSHOT)?, guid));
        guids.iter().filter_map(copy).collect()
    };

    let fielded = copies(&stage.onstage_guids);
    let waiting = copies(&stage.backstage_guids);
    let source = |copy: Guid| {
        let mut all = fielded.iter().chain(&waiting);
        all.find(|(guid, _)| *guid == copy)
            .map(|&(_, source)| source)
    };

    let mut joining = BTreeSet::new();
    let mut listed = BTreeSet::new();
    for &guid in onstage {
        if !fielded.iter().any(|(copy, _)| *copy == guid) {
            if !waiting.iter().any(|(copy, _)| *copy == guid) {
                return Err(Retcode::FAIL);
            }

            let avatar = by_guid(world, player, guid).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
            if life_state(world, avatar) == LifeState::Dead {
                return Err(Retcode::AVATAR_NOT_ALIVE);
            }

            joining.insert(guid);
        }

        if !listed.insert(guid) {
            return Err(Retcode::DUPLICATE_AVATAR);
        }
    }

    // Step 3: Rebuild the onstage and backstage lists, then save.
    let leaving: BTreeSet<Guid> = fielded
        .iter()
        .map(|&(copy, _)| copy)
        .filter(|copy| !onstage.contains(copy))
        .collect();

    let mut backstage: Vec<Guid> = waiting
        .iter()
        .map(|&(copy, _)| copy)
        .filter(|copy| !joining.contains(copy))
        .collect();
    backstage.extend(leaving);
    stage.onstage_guids = onstage.iter().filter_map(|&copy| source(copy)).collect();
    stage.backstage_guids = backstage.iter().filter_map(|&copy| source(copy)).collect();
    set_scene_team_led(world, player, onstage, cur);
    write_detail(world, player, activity, &detail);

    Ok(backstage)
}

/// The copies to heal and the room's `FINISH`, left to the seam.
#[derive(Clone, Debug, PartialEq)]
pub struct SpringHeal {
    /// Onstage then backstage, leaving out a copy a curse keeps from healing.
    pub copies: Vec<Guid>,
    /// The recover cell HP ratio, as a share of max HP.
    pub ratio: f32,
    pub state: CellStateEvent,
}

/// The heal request up to the heal.
///
/// Marks the spring used.
pub fn heal_spring(
    world: &mut World,
    player: Entity,
    dungeon_id: u32,
    cell_id: u32,
) -> Result<SpringHeal, Retcode> {
    let (activity, mut detail) = roguelike_detail(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    if world.get::<InRoguelikeLevel>(player).is_none() {
        return Err(Retcode::ROGUELIKE_NOT_IN_ROGUE_DUNGEON);
    }

    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let stage = running_level_mut(&mut detail.stages).ok_or(Retcode::FAIL)?;
    if stage.dungeon_id != dungeon_id {
        return Err(Retcode::FAIL);
    }

    if is_spring_banned(tables, stage) {
        return Err(Retcode::ROGUELIKE_SPRINT_IS_BANNED);
    }

    let cell = stage.cells.iter().find(|cell| cell.cell_id == cell_id);
    let cell = cell.ok_or(Retcode::FAIL)?;
    if cell.cell_type != RogueCellType::Spring.code() || cell.state == FINISH {
        return Err(Retcode::FAIL);
    }

    let row = tables.cell(dungeon_id, cell_id).ok_or(Retcode::FAIL)?;
    let state = state_event(cell, row.group_id, FINISH, None).ok_or(Retcode::FAIL)?;

    let sources = stage.onstage_guids.iter().chain(&stage.backstage_guids);
    let healed = sources.filter(|guid| !stage.noheal_guids.contains(guid));
    let copies = healed
        .filter_map(|&guid| mirror_of(world, player, Guid(guid), SNAPSHOT))
        .collect();
    let percent = data
        .item()
        .const_values
        .u32(RECOVER_HP_PERCENT)
        .unwrap_or(0);

    stage.is_used_spring = true;
    write_detail(world, player, activity, &detail);

    Ok(SpringHeal { copies, ratio: percent as f32 / 100.0, state })
}

/// The gadget changes of the cell state change and the spring ban, left to the seam.
pub(crate) fn rooms_changed(world: &mut World, player: Entity) {
    if let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        emit(world, RoguelikeRoomsChanged { uid });
    }
}

fn cell_info(dungeon_id: u32, cell_config_id: u32, cell: &RoguelikeCellBin) -> RogueCellInfo {
    RogueCellInfo {
        cell_type: cell.cell_type,
        dungeon_id,
        cell_id: cell.cell_id,
        cell_config_id,
        state: RogueCellState(cell.state as i32),
        ..RogueCellInfo::default()
    }
}

/// The cell config by group id, kept to the running level's dungeon.
pub(crate) fn room_of_group<'a>(
    tables: &'a RoguelikeTables,
    stage: &RoguelikeStageBin,
    group_id: u32,
) -> Option<&'a RogueDungeonCellRow> {
    let row = tables.cell_of_group(group_id)?;
    (row.dungeon_id == stage.dungeon_id).then_some(row)
}

/// A stage in combat that is not between two levels.
pub(crate) fn running_level(stages: &[RoguelikeStageBin]) -> Option<&RoguelikeStageBin> {
    let mut running = stages.iter();
    running.find(|bin| bin.is_in_combat && !bin.is_entering_next_level)
}

pub(crate) fn running_level_mut(
    stages: &mut [RoguelikeStageBin],
) -> Option<&mut RoguelikeStageBin> {
    let mut running = stages.iter_mut();
    running.find(|bin| bin.is_in_combat && !bin.is_entering_next_level)
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::{self, mirror};
    use open_shen_proto::game::RoguelikeDungeonSettleInfo;
    use open_shen_resources::{
        ConstValueRow, ConstValues, NewActivityRow, NewActivityType, ResourcePack,
        RogueCellWeightRow, RogueMonsterPoolRow, RogueSequenceCell, RogueSequenceRow,
        RogueStageRow, RogueTokenRow, RoguelikeCurseRow, RoguelikeDungeonWeightRow,
        RoguelikeEffect, RoguelikeEffectType, Table, TypeName,
    };

    use super::*;
    use crate::activities::roguelike::open_stage;
    use crate::activities::roguelike::run::{
        LevelEnd, RoguelikeRun, resume_stage, settle_level, start_stage,
    };
    use crate::ids::ActivityId;
    use crate::proto::RoguelikeDetailBin;
    use crate::record::read_detail;
    use crate::testing::*;
    use crate::{ActivityDungeon, dungeon_context::entered};

    const ROGUELIKE: u32 = 2008;
    const DUNGEON: u32 = 3017;
    const INIT: u32 = 1;
    const ELITE: u32 = 2;
    const SPRING: u32 = 3;
    const NORMAL: u32 = 4;
    const CHEST: u32 = 5;
    const BOSS: u32 = 6;
    const SECOND_NORMAL: u32 = 7;
    const SPRING_BAN: u32 = 1;

    fn group(cell_id: u32) -> u32 {
        247_001_000 + cell_id
    }

    fn pack() -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: ROGUELIKE,
            activity_type: TypeName::Known(NewActivityType::RoguelikeDungeon),
            ..NewActivityRow::default()
        });

        tables.activities = Table::from_rows("activities", activities).unwrap();
        let stage = RogueStageRow {
            stage_id: 1,
            max_level: 2,
            max_coin: 100,
            ..RogueStageRow::default()
        };

        let weight = |id, level, dungeon_id| RoguelikeDungeonWeightRow {
            id,
            stage: 1,
            level,
            dungeon_id,
            weight: 100,
            ..RoguelikeDungeonWeightRow::default()
        };

        let cell = |cell_id, adjacency: &[u32], special_type, weight_id| RogueDungeonCellRow {
            id: cell_id + 100,
            dungeon_id: DUNGEON,
            cell_id,
            group_id: group(cell_id),
            adjacency_cell_list: adjacency.to_vec(),
            weight_id,
            special_type,
            is_init_cell: cell_id == INIT,
            ..RogueDungeonCellRow::default()
        };

        let cells = vec![
            cell(INIT, &[ELITE], RogueCellType::Init, 1),
            cell(ELITE, &[INIT, SPRING], RogueCellType::None, 1),
            cell(SPRING, &[ELITE, NORMAL, CHEST], RogueCellType::None, 2),
            cell(
                NORMAL,
                &[SPRING, BOSS, SECOND_NORMAL],
                RogueCellType::None,
                1,
            ),
            cell(CHEST, &[SPRING], RogueCellType::Chest, 1),
            cell(BOSS, &[NORMAL], RogueCellType::Boss, 1),
            cell(SECOND_NORMAL, &[NORMAL], RogueCellType::None, 1),
        ];
        let picks =
            |cell_type, range: [u32; 2]| RogueSequenceCell { cell_type, range: range.to_vec() };
        let sequence = |id, cell_list: Vec<u32>, cells| RogueSequenceRow {
            id,
            dungeon_id: DUNGEON,
            sequence_id: id,
            cell_list,
            cells,
        };

        let sequences = vec![
            sequence(2, vec![ELITE], vec![picks(RogueCellType::Elite, [1, 1])]),
            sequence(
                1,
                vec![ELITE, SPRING, NORMAL],
                vec![
                    picks(RogueCellType::Spring, [1, 1]),
                    RogueSequenceCell::default(),
                ],
            ),
        ];
        let cell_weights = vec![
            RogueCellWeightRow { id: 1, ..RogueCellWeightRow::default() },
            RogueCellWeightRow { id: 2, spring: 10, store: 10, elite: 10 },
        ];
        let pool = |id, difficulty, pool_list: Vec<u32>| RogueMonsterPoolRow {
            id,
            dungeon_id: DUNGEON,
            difficulty,
            pool_list,
        };

        let monster_pools = vec![
            pool(1, RogueMonsterDifficulty::Normal, vec![11, 12]),
            pool(2, RogueMonsterDifficulty::EliteEasy, vec![21]),
            pool(3, RogueMonsterDifficulty::EliteHard, vec![31]),
        ];
        let token = |id, cell_type, coins: [Vec<u32>; 3]| {
            let [coin_a_num, coin_b_num, coin_c_num] = coins;
            RogueTokenRow {
                id,
                stage_id: 1,
                level: 1,
                cell_type,
                coin_a_num,
                coin_b_num,
                coin_c_num,
            }
        };

        let spring_ban = RoguelikeCurseRow {
            group_id: SPRING_BAN,
            level: 1,
            effect_config: RoguelikeEffect {
                effect_type: RoguelikeEffectType::DisableSpringCell,
                ..RoguelikeEffect::default()
            },
            is_clear_at_next_level: true,
        };

        let tokens = vec![
            token(
                1,
                RogueMonsterDifficulty::Normal,
                [vec![60], vec![10], vec![5]],
            ),
            token(
                2,
                RogueMonsterDifficulty::Boss,
                [vec![100, 100], vec![30], vec![200]],
            ),
        ];
        tables.roguelike = RoguelikeTables {
            stages: Table::from_rows("stages", vec![stage]).unwrap(),
            weights: Table::from_rows("weights", vec![weight(1, 1, DUNGEON), weight(2, 2, 3020)])
                .unwrap(),
            cells: Table::from_rows("cells", cells).unwrap(),
            sequences: Table::from_rows("sequences", sequences).unwrap(),
            cell_weights: Table::from_rows("cell weights", cell_weights).unwrap(),
            monster_pools: Table::from_rows("pools", monster_pools).unwrap(),
            tokens: Table::from_rows("tokens", tokens).unwrap(),
            curses: Table::from_rows("curses", vec![spring_ban]).unwrap(),
            ..RoguelikeTables::default()
        };

        let mut items = item_tables();
        let recover = ConstValueRow {
            name: "CONST_VALUE_ROGUELIKE_ACTIVITY_PARAMS".to_owned(),
            value: vec!["100".to_owned()],
        };

        items.const_values = ConstValues::from_rows("const", vec![recover]).unwrap();

        let mut pack = test_pack();
        pack.set_activity(tables);
        pack.set_item(items);

        pack
    }

    /// Stage 1's first level entered with one avatar, the player standing in it.
    fn in_level() -> (Harness, RoguelikeRun) {
        let (harness, run, _) = in_level_with(1);
        (harness, run)
    }

    /// The first of `count` avatars onstage, the rest backstage, each lent a copy.
    fn in_level_with(count: usize) -> (Harness, RoguelikeRun, Vec<Guid>) {
        let mut harness = Harness::open_in(ROGUELIKE, pack());
        let player = harness.player;
        let mut copies = Vec::new();
        let mut guids = Vec::new();
        for &avatar_id in &EXPEDITION_AVATARS[..count] {
            harness.obtain_avatar(avatar_id, 80);

            let avatar = avatar::by_id(&harness.world, player, avatar_id).unwrap();
            let guid = harness.world.get::<ObjectGuid>(avatar).unwrap().0;
            let copy = mirror::snapshot(&mut harness.world, player, guid, SNAPSHOT).unwrap();

            guids.push(guid);
            copies.push(copy);
        }

        open_stage(&mut harness.world, player, ActivityId(ROGUELIKE), 1);
        let start = start_stage(&mut harness.world, player, 1, &guids[..1], &guids[1..]);
        let run = enter(&mut harness, &start.unwrap().context);

        (harness, run, copies)
    }

    fn enter(harness: &mut Harness, context: &ActivityDungeon) -> RoguelikeRun {
        let player = harness.player;
        entered(&mut harness.world, player, context);
        harness.world.entity_mut(player).insert(InRoguelikeLevel);
        let ActivityDungeon::Roguelike(run) = context else {
            panic!("not a roguelike start: {context:?}");
        };

        run.clone()
    }

    fn stage(harness: &Harness) -> RoguelikeStageBin {
        let activity = ActivityId(ROGUELIKE);
        let detail = read_detail::<RoguelikeDetailBin>(&harness.world, harness.player, activity);
        let detail = detail.unwrap_or_default();

        detail.stages.into_iter().next().unwrap_or_default()
    }

    fn edit_cell(harness: &mut Harness, cell_id: u32, state: u32) {
        let activity = ActivityId(ROGUELIKE);
        let player = harness.player;
        let detail = read_detail::<RoguelikeDetailBin>(&harness.world, player, activity);
        let mut detail = detail.unwrap();
        let cells = &mut detail.stages[0].cells;
        cells
            .iter_mut()
            .find(|cell| cell.cell_id == cell_id)
            .unwrap()
            .state = state;
        write_detail(&mut harness.world, player, activity, &detail);
    }

    fn set_state(harness: &mut Harness, cell_id: u32, state: u32) -> Result<(), Retcode> {
        let player = harness.player;
        let event = script_state_event(&harness.world, player, group(cell_id), state)?;
        match event {
            Some(event) => change_cell_state(&mut harness.world, player, event, None),
            None => Ok(()),
        }
    }

    #[test]
    fn a_new_level_gives_each_room_its_kind_and_its_monster_pools() {
        let (harness, _) = in_level();

        let stage = stage(&harness);
        let kinds: Vec<(u32, u32)> = stage
            .cells
            .iter()
            .map(|cell| (cell.cell_id, cell.cell_type))
            .collect();
        let code = |kind: RogueCellType| kind.code();
        assert_eq!(
            kinds,
            [
                (INIT, code(RogueCellType::Init)),
                (ELITE, code(RogueCellType::Elite)),
                (SPRING, code(RogueCellType::Spring)),
                (NORMAL, code(RogueCellType::Normal)),
                (CHEST, code(RogueCellType::Chest)),
                (BOSS, code(RogueCellType::Boss)),
                (SECOND_NORMAL, code(RogueCellType::Normal)),
            ]
        );

        let elite = &stage.cells[1];
        assert_eq!((elite.elite_easy_pool, elite.elite_hard_pool), (21, 31));

        let mut normal_pools = [stage.cells[3].normal_pool, stage.cells[6].normal_pool];
        normal_pools.sort_unstable();
        assert_eq!(normal_pools, [11, 12]);
        assert_eq!(stage.cells[0].normal_pool, 0);
    }

    #[test]
    fn the_level_one_rooms_raise_their_construct_events() {
        let (harness, _) = in_level();

        let events = constructed_cells(&harness.world, harness.player);

        assert_eq!(events.len(), 7);
        let boss = events.iter().find(|event| event.cell_id == BOSS).unwrap();
        assert_eq!((boss.group_id, boss.cell_type), (group(BOSS), 6));
    }

    #[test]
    fn a_left_level_keeps_its_rooms_and_the_next_level_builds_its_own() {
        let (mut harness, run) = in_level();
        let player = harness.player;
        set_state(&mut harness, CHEST, TAKEN_CHEST).unwrap();
        let built = stage(&harness).cells;

        settle_level(&mut harness.world, player, &run, LevelEnd::Left).unwrap();
        harness
            .world
            .entity_mut(player)
            .remove::<InRoguelikeLevel>();
        let resumed = resume_stage(&mut harness.world, player, 1).unwrap();
        enter(&mut harness, &resumed.context);
        assert_eq!(stage(&harness).cells, built);

        settle_level(&mut harness.world, player, &run, LevelEnd::Won).unwrap();
        harness
            .world
            .entity_mut(player)
            .remove::<InRoguelikeLevel>();

        let next = resume_stage(&mut harness.world, player, 1).unwrap();
        enter(&mut harness, &next.context);

        let next = stage(&harness);
        assert_eq!((next.cur_level, next.dungeon_id), (2, 3020));
        assert!(next.cells.is_empty());
    }

    #[test]
    fn script_state_changes_keep_the_room_kind_rules() {
        let (mut harness, _) = in_level();
        let player = harness.player;
        harness.sent();

        let init = script_state_event(&harness.world, player, group(INIT), SUCCESS);
        assert_eq!(init, Err(Retcode::FAIL));

        let same = script_state_event(&harness.world, player, group(CHEST), NONE);
        assert_eq!(same, Ok(None));
        assert_eq!(set_state(&mut harness, CHEST, BATTLE), Err(Retcode::FAIL));
        assert_eq!(
            set_state(&mut harness, SPRING, TAKEN_CHEST),
            Err(Retcode::FAIL)
        );
        assert_eq!(cell_state(&harness.world, player, group(CHEST)), Some(NONE));

        let battle = script_state_event(&harness.world, player, group(NORMAL), BATTLE);
        let pool = stage(&harness).cells[3].normal_pool;
        let expected = CellStateEvent { group_id: group(NORMAL), state: BATTLE, pool };
        assert_eq!(battle, Ok(Some(expected)));

        set_state(&mut harness, CHEST, TAKEN_CHEST).unwrap();
        set_state(&mut harness, BOSS, BATTLE).unwrap();
        assert_eq!(
            cell_state(&harness.world, player, group(CHEST)),
            Some(TAKEN_CHEST)
        );

        let updates: Vec<RogueCellUpdateNotify> = harness.sent_of();
        let info = updates[0].cell_info.clone().unwrap();

        assert_eq!(updates.len(), 2);
        assert_eq!(
            (
                info.cell_id,
                info.cell_config_id,
                info.dungeon_id,
                info.cell_type
            ),
            (CHEST, CHEST + 100, DUNGEON, 7)
        );
        assert_eq!(info.state, RogueCellState::TAKEN_CHEST);
        assert_eq!(cell_state(&harness.world, player, 999), None);
    }

    #[test]
    fn a_started_challenge_names_its_pool_and_keeps_the_elite_difficulty() {
        let (mut harness, _) = in_level();
        let player = harness.player;

        let normal = challenge_event(&harness.world, player, NORMAL, None).unwrap();
        assert_eq!(normal.pool, stage(&harness).cells[3].normal_pool);

        let hard = challenge_event(&harness.world, player, ELITE, Some(true)).unwrap();
        assert_eq!(
            (hard.group_id, hard.state, hard.pool),
            (group(ELITE), BATTLE, 31)
        );
        change_cell_state(&mut harness.world, player, hard, Some(true)).unwrap();
        assert_eq!(stage(&harness).cells[1].elite_difficulty, 2);

        let again = challenge_event(&harness.world, player, ELITE, Some(false));
        assert_eq!(again, Err(Retcode::ROGUELIKE_CELL_ALREADY_FINISHED));

        let wrong = challenge_event(&harness.world, player, SPRING, None);
        assert_eq!(wrong, Err(Retcode::ROGUELIKE_CELL_NOT_FOUND));

        let missing = challenge_event(&harness.world, player, 99, None);
        assert_eq!(missing, Err(Retcode::ROGUELIKE_CELL_NOT_FOUND));
        harness
            .world
            .entity_mut(player)
            .remove::<InRoguelikeLevel>();

        let outside = challenge_event(&harness.world, player, NORMAL, None);
        assert_eq!(outside, Err(Retcode::ROGUELIKE_NOT_IN_ROGUE_DUNGEON));
    }

    #[test]
    fn entering_a_room_moves_the_player_and_marks_it_explored() {
        let (mut harness, _) = in_level();
        let player = harness.player;
        harness.sent();

        enter_cell(&mut harness.world, player, group(INIT)).unwrap();
        enter_cell(&mut harness.world, player, group(ELITE)).unwrap();
        enter_cell(&mut harness.world, player, group(INIT)).unwrap();
        enter_cell(&mut harness.world, player, group(INIT)).unwrap();

        let stage = stage(&harness);
        assert_eq!(
            (stage.cur_cell_id, stage.explored_cells),
            (INIT, vec![INIT, ELITE])
        );

        let moves: Vec<RogueDungeonPlayerCellChangeNotify> = harness.sent_of();
        let moves: Vec<(u32, u32)> = moves.iter().map(|m| (m.old_cell_id, m.cell_id)).collect();
        assert_eq!(moves, [(0, INIT), (INIT, ELITE), (ELITE, INIT)]);

        let unknown = enter_cell(&mut harness.world, player, 999);
        assert_eq!(unknown, Err(Retcode::FAIL));
    }

    #[test]
    fn the_boss_waits_for_a_passed_path_from_the_start() {
        let (mut harness, _) = in_level();
        let player = harness.player;
        assert!(!boss_prev_cells_finished(&harness.world, player));

        edit_cell(&mut harness, ELITE, FINISH);
        edit_cell(&mut harness, SPRING, SUCCESS);
        assert!(!boss_prev_cells_finished(&harness.world, player));
        edit_cell(&mut harness, NORMAL, SUCCESS);
        assert!(!boss_prev_cells_finished(&harness.world, player));

        edit_cell(&mut harness, NORMAL, FINISH);
        assert!(boss_prev_cells_finished(&harness.world, player));
    }

    #[test]
    fn a_won_challenge_pays_coins_by_its_rooms_difficulty() {
        let (mut harness, run) = in_level();
        let player = harness.player;

        settle_challenge(&mut harness.world, player, group(NORMAL));
        settle_challenge(&mut harness.world, player, group(BOSS));
        settle_challenge(&mut harness.world, player, group(ELITE));

        let paid = stage(&harness);
        assert_eq!((paid.cached_coin_b_num, paid.cached_coin_c_num), (50, 100));

        let activity = ActivityId(ROGUELIKE);
        let detail = read_detail::<RoguelikeDetailBin>(&harness.world, player, activity);
        assert_eq!(detail.unwrap().coin_a, 220);

        let info: RoguelikeDungeonSettleInfo =
            settle_level(&mut harness.world, player, &run, LevelEnd::Lost).unwrap();
        let counts: Vec<(u32, u32, u32, u32)> = info
            .finished_challenge_cell_num_map
            .iter()
            .map(|(&difficulty, coins)| (difficulty, coins.cell_num, coins.coin_b, coins.coin_c))
            .collect();
        assert_eq!(counts, [(0, 2, 20, 10), (3, 1, 30, 200)]);

        let detail = read_detail::<RoguelikeDetailBin>(&harness.world, player, activity);
        let detail = detail.unwrap();
        assert_eq!((detail.coin_a, detail.coin_c), (0, 100));
        assert!(detail.stages[0].cells.is_empty());
    }

    #[test]
    fn a_temporary_leave_sets_a_fought_combat_room_back_to_none() {
        let (mut harness, run) = in_level();
        let player = harness.player;

        edit_cell(&mut harness, NORMAL, BATTLE);
        edit_cell(&mut harness, BOSS, BATTLE);
        edit_cell(&mut harness, SPRING, BATTLE);
        edit_cell(&mut harness, ELITE, SUCCESS);

        settle_level(&mut harness.world, player, &run, LevelEnd::Left).unwrap();

        let states: Vec<(u32, u32)> = stage(&harness)
            .cells
            .iter()
            .map(|cell| (cell.cell_id, cell.state))
            .collect();
        assert_eq!(
            states,
            [
                (INIT, NONE),
                (ELITE, SUCCESS),
                (SPRING, BATTLE),
                (NORMAL, NONE),
                (CHEST, NONE),
                (BOSS, NONE),
                (SECOND_NORMAL, NONE),
            ]
        );
    }

    #[test]
    fn a_challenge_won_outside_a_combat_room_pays_nothing() {
        let (mut harness, _) = in_level();
        let player = harness.player;

        settle_challenge(&mut harness.world, player, group(SPRING));
        settle_challenge(&mut harness.world, player, group(CHEST));
        settle_challenge(&mut harness.world, player, group(INIT));

        let unpaid = stage(&harness);
        assert_eq!((unpaid.cached_coin_b_num, unpaid.cached_coin_c_num), (0, 0));
        assert!(unpaid.finished_challenges.is_empty());

        let activity = ActivityId(ROGUELIKE);
        let detail = read_detail::<RoguelikeDetailBin>(&harness.world, player, activity);
        assert_eq!(detail.unwrap().coin_a, 0);
    }

    fn clear_cells(harness: &mut Harness) {
        let activity = ActivityId(ROGUELIKE);
        let player = harness.player;
        let detail = read_detail::<RoguelikeDetailBin>(&harness.world, player, activity);
        let mut detail = detail.unwrap();
        detail.stages[0].cells.clear();
        write_detail(&mut harness.world, player, activity, &detail);
    }

    #[test]
    fn a_resumed_level_saved_without_rooms_builds_them() {
        let (mut harness, run) = in_level();
        let player = harness.player;
        settle_level(&mut harness.world, player, &run, LevelEnd::Left).unwrap();
        clear_cells(&mut harness);
        harness
            .world
            .entity_mut(player)
            .remove::<InRoguelikeLevel>();

        let resumed = resume_stage(&mut harness.world, player, 1).unwrap();
        enter(&mut harness, &resumed.context);

        assert_eq!(stage(&harness).cells.len(), 7);
    }

    #[test]
    fn the_boss_stays_shut_on_a_level_with_no_rooms_built() {
        let (mut harness, _) = in_level();
        clear_cells(&mut harness);
        assert!(!boss_prev_cells_finished(&harness.world, harness.player));
    }

    #[test]
    fn a_room_listed_twice_in_a_sequence_is_built_once() {
        let weight = RoguelikeDungeonWeightRow {
            id: 1,
            dungeon_id: DUNGEON,
            ..RoguelikeDungeonWeightRow::default()
        };

        let elite = RogueDungeonCellRow {
            id: 1,
            dungeon_id: DUNGEON,
            cell_id: ELITE,
            ..RogueDungeonCellRow::default()
        };

        let sequence = RogueSequenceRow {
            id: 1,
            dungeon_id: DUNGEON,
            sequence_id: 1,
            cell_list: vec![ELITE, ELITE],
            cells: vec![RogueSequenceCell { cell_type: RogueCellType::Elite, range: vec![2, 2] }],
        };

        let tables = RoguelikeTables {
            weights: Table::from_rows("weights", vec![weight]).unwrap(),
            cells: Table::from_rows("cells", vec![elite]).unwrap(),
            sequences: Table::from_rows("sequences", vec![sequence]).unwrap(),
            ..RoguelikeTables::default()
        };

        let mut stage = RoguelikeStageBin {
            weight_id: 1,
            dungeon_id: DUNGEON,
            ..RoguelikeStageBin::default()
        };

        construct(&mut WorldRng::from_seed(7), &tables, &mut stage);

        let cells: Vec<(u32, u32)> = stage
            .cells
            .iter()
            .map(|cell| (cell.cell_id, cell.cell_type))
            .collect();
        assert_eq!(cells, [(ELITE, RogueCellType::Elite.code())]);
    }

    #[test]
    fn the_enter_notify_lists_the_levels_rooms_and_the_players_room() {
        let (mut harness, _) = in_level();
        let player = harness.player;
        enter_cell(&mut harness.world, player, group(INIT)).unwrap();

        let notify = enter_notify(&harness.world, player, 70).unwrap();

        assert_eq!(
            (notify.stage_id, notify.cur_level, notify.dungeon_id),
            (1, 1, DUNGEON)
        );
        assert_eq!(
            (notify.dungeon_weight_config_id, notify.revise_monster_level),
            (1, 70)
        );
        assert_eq!(
            (notify.cur_cell_id, notify.explored_cell_list),
            (INIT, vec![INIT])
        );
        assert_eq!(notify.cell_info_map.len(), 7);
        assert_eq!(notify.cell_info_map[&BOSS].cell_type, 6);
    }

    #[test]
    fn a_spring_room_swaps_the_fielded_copies_with_waiting_ones() {
        let (mut harness, _, copies) = in_level_with(3);
        let player = harness.player;
        let [a, b, c] = [copies[0], copies[1], copies[2]];
        let mut switch = |cell_id, onstage: &[Guid], cur| {
            switch_avatar(&mut harness.world, player, DUNGEON, cell_id, onstage, cur)
        };

        assert_eq!(switch(NORMAL, &[b], b), Err(Retcode::FAIL));
        assert_eq!(switch(SPRING, &[], b), Err(Retcode::FAIL));
        assert_eq!(switch(SPRING, &[b], a), Err(Retcode::CAN_NOT_FIND_AVATAR));
        assert_eq!(switch(SPRING, &[b, b], b), Err(Retcode::DUPLICATE_AVATAR));
        assert_eq!(switch(SPRING, &[Guid(404)], Guid(404)), Err(Retcode::FAIL));
        assert_eq!(switch(SPRING, &[b, c], c), Ok(vec![a]));

        let stage = stage(&harness);
        let formal = |copy: Guid| {
            let avatar = mirror::by_guid(&harness.world, player, copy).unwrap();
            harness
                .world
                .get::<mirror::MirrorAvatar>(avatar)
                .unwrap()
                .source
                .0
        };

        assert_eq!(stage.onstage_guids, [formal(b), formal(c)]);
        assert_eq!(stage.backstage_guids, [formal(a)]);
    }

    #[test]
    fn a_switch_must_name_the_running_dungeon() {
        let (mut harness, _, copies) = in_level_with(2);
        let player = harness.player;
        let [a, b] = [copies[0], copies[1]];
        let switch = |world: &mut World, dungeon_id, cell_id| {
            switch_avatar(world, player, dungeon_id, cell_id, &[b], b)
        };

        enter_cell(&mut harness.world, player, group(SPRING)).unwrap();
        assert_eq!(
            switch(&mut harness.world, DUNGEON + 1, SPRING),
            Err(Retcode::FAIL)
        );
        assert_eq!(switch(&mut harness.world, 0, SPRING), Err(Retcode::FAIL));
        assert_eq!(switch(&mut harness.world, 0, 0), Err(Retcode::FAIL));
        assert_eq!(switch(&mut harness.world, DUNGEON, SPRING), Ok(vec![a]));
    }

    fn edit_stage(harness: &mut Harness, edit: impl FnOnce(&mut RoguelikeStageBin)) {
        let activity = ActivityId(ROGUELIKE);
        let player = harness.player;
        let detail = read_detail::<RoguelikeDetailBin>(&harness.world, player, activity);
        let mut detail = detail.unwrap();
        edit(&mut detail.stages[0]);
        write_detail(&mut harness.world, player, activity, &detail);
    }

    #[test]
    fn a_spring_heals_every_copy_once_and_finishes_its_room() {
        let (mut harness, _, copies) = in_level_with(3);
        let player = harness.player;

        let heal = heal_spring(&mut harness.world, player, DUNGEON, SPRING).unwrap();

        assert_eq!(heal.copies, copies);
        assert_eq!(heal.ratio, 1.0);

        let finish = CellStateEvent { group_id: group(SPRING), state: FINISH, pool: 0 };
        assert_eq!(heal.state, finish);
        assert!(stage(&harness).is_used_spring);
        change_cell_state(&mut harness.world, player, heal.state, None).unwrap();

        let again = heal_spring(&mut harness.world, player, DUNGEON, SPRING);
        assert_eq!(again, Err(Retcode::FAIL));
    }

    #[test]
    fn a_spring_heal_keeps_its_refusals() {
        let (mut harness, _) = in_level();
        let player = harness.player;
        let heal = |world: &mut World, dungeon_id, cell_id| {
            heal_spring(world, player, dungeon_id, cell_id).map(|_| ())
        };

        assert_eq!(
            heal(&mut harness.world, DUNGEON + 1, SPRING),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            heal(&mut harness.world, DUNGEON, NORMAL),
            Err(Retcode::FAIL)
        );
        assert_eq!(heal(&mut harness.world, DUNGEON, 404), Err(Retcode::FAIL));
        harness
            .world
            .entity_mut(player)
            .remove::<InRoguelikeLevel>();
        assert_eq!(
            heal(&mut harness.world, DUNGEON, SPRING),
            Err(Retcode::ROGUELIKE_NOT_IN_ROGUE_DUNGEON)
        );
        assert!(!stage(&harness).is_used_spring);
    }

    #[test]
    fn a_held_spring_curse_bans_the_heal() {
        let (mut harness, _) = in_level();
        let player = harness.player;
        edit_stage(&mut harness, |stage| {
            stage.curses.insert(SPRING_BAN, 1);
        });

        let heal = heal_spring(&mut harness.world, player, DUNGEON, SPRING);

        assert_eq!(heal, Err(Retcode::ROGUELIKE_SPRINT_IS_BANNED));
        assert!(!stage(&harness).is_used_spring);
    }

    #[test]
    fn a_spring_skips_the_copies_a_curse_keeps_from_healing() {
        let (mut harness, _, copies) = in_level_with(2);
        let player = harness.player;
        let fielded = stage(&harness).onstage_guids;
        edit_stage(&mut harness, |stage| stage.noheal_guids = fielded);

        let heal = heal_spring(&mut harness.world, player, DUNGEON, SPRING).unwrap();

        assert_eq!(heal.copies, [copies[1]]);
    }
}
