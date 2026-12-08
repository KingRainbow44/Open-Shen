//! Roguelike dungeon levels: the entry, settles and rune counts.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar;
use open_shen_player_core::avatar::mirror::SnapshotKind;
use open_shen_player_quest::api::is_quest_finished;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::{RoguelikeDungeonSettleInfo, RoguelikeSettleCoinInfo};
use open_shen_resources::{NewActivityType, ResourcePack, RogueStageRow, WatcherTriggerType};
use open_shen_types::{DungeonId, Guid, QuestId, Retcode, Uid};
use tracing::debug;

use crate::activities::roguelike::card::{clear_level, report_settled_picks, rune_free_percent};
use crate::activities::roguelike::cell::{all_fights_finished, clear_when_temp_leave, construct};
use crate::dungeon_context::{ActivityDungeon, DungeonStart, opening_of_type};
use crate::ids::ActivityId;
use crate::info::{send_coin_info, send_info};
use crate::proto::{
    RoguelikeChallengeCountBin, RoguelikeDetailBin, RoguelikeRuneCountBin, RoguelikeStageBin,
};
use crate::record::{Activities, read_detail, write_detail};

/// The dungeon context with the run's picks, kept on the level's dungeon scene.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoguelikeRun {
    pub stage_id: u32,
    pub level: u32,
    pub weight_id: u32,
    pub dungeon_id: DungeonId,
    pub onstage: Vec<Guid>,
    pub backstage: Vec<Guid>,
}

/// How a level's dungeon settled, as the settle reads its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LevelEnd {
    Won,
    Lost,
    /// The cancel: a temporary leave the stage can resume from.
    Left,
}

/// The two ends of giving up a run.
#[derive(Clone, Debug, PartialEq)]
pub enum GiveUp {
    /// The player stands in the level: the seam settles it failed, which ends the run.
    SettleLevel,
    /// A left run, or one between two levels, ended here.
    Ended(RoguelikeDungeonSettleInfo),
}

/// The second half of entering the next level, after the level's success settle.
#[derive(Clone, Copy, Debug)]
pub struct EnterRoguelikeNextLevel {
    pub uid: Uid,
}

impl Intent for EnterRoguelikeNextLevel {}

/// The crystal link's snapshot type here is `AVATAR_SNAPSHOT_TYPE_NONE`, so runs take this.
pub const SNAPSHOT: SnapshotKind = SnapshotKind::ROGUE_ACTIVITY;

/// Runtime only, kept by the game seam on the player while in a run's level.
#[derive(Component, Clone, Copy, Debug)]
pub struct InRoguelikeLevel;

/// At most four per side.
const MAX_TEAM_SIDE: usize = 4;

/// Selects avatars and enters the init dungeon at level 1.
///
/// A left run resumes instead.
pub fn start_stage(
    world: &mut World,
    player: Entity,
    stage_id: u32,
    onstage: &[Guid],
    backstage: &[Guid],
) -> Result<DungeonStart, Retcode> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::RoguelikeDungeon)
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    let detail = read_detail::<RoguelikeDetailBin>(world, player, activity).unwrap_or_default();
    if detail.is_content_closed {
        return Err(Retcode::ROGUELIKE_ACTIVITY_CONTENT_CLOSED);
    }

    let data = world.resource::<GameData>().0.clone();
    let stage = data.activity().roguelike.stages.get(stage_id);
    let stage = stage.ok_or(Retcode::FAIL)?;
    let running = detail.stages.iter().find(|bin| bin.stage_id == stage_id);
    if running.is_some_and(|bin| bin.is_in_combat) {
        return resume_stage(world, player, stage_id);
    }

    check_can_start(world, player, &data, &detail, stage)?;
    check_team(world, player, onstage, backstage)?;

    let level = 1;
    let (weight_id, dungeon_id) = pick_dungeon(world, &data, stage_id, level)?;
    let world_level = start_world_level(world, player, activity);
    let run = RoguelikeRun {
        stage_id,
        level,
        weight_id,
        dungeon_id,
        onstage: onstage.to_vec(),
        backstage: backstage.to_vec(),
    };

    Ok(DungeonStart {
        dungeon_id,
        context: ActivityDungeon::Roguelike(run),
        revise_level: revise_level(&data, stage.revise_level_id, world_level),
    })
}

/// Resumes the dungeon past the world checks.
///
/// 7.2 has no `RogueResumeDungeonReq`.
pub fn resume_stage(
    world: &mut World,
    player: Entity,
    stage_id: u32,
) -> Result<DungeonStart, Retcode> {
    let (activity, detail) = roguelike_detail(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    if detail.is_content_closed {
        return Err(Retcode::ROGUELIKE_ACTIVITY_CONTENT_CLOSED);
    }

    if world.get::<InRoguelikeLevel>(player).is_some() {
        return Err(Retcode::FAIL);
    }

    if detail.open_stages.binary_search(&stage_id).is_err() {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().roguelike.stages.get(stage_id);
    let stage = detail.stages.iter().find(|bin| bin.stage_id == stage_id);
    let (Some(row), Some(stage)) = (row, stage.filter(|bin| bin.is_in_combat)) else {
        return Err(Retcode::FAIL);
    };

    resume(world, player, activity, &data, row, stage)
}

/// The saved level, or the next one picked.
fn resume(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    data: &ResourcePack,
    row: &RogueStageRow,
    stage: &RoguelikeStageBin,
) -> Result<DungeonStart, Retcode> {
    let (weight_id, dungeon_id) = if stage.is_entering_next_level {
        pick_dungeon(world, data, stage.stage_id, stage.cur_level)?
    } else {
        (stage.weight_id, DungeonId(stage.dungeon_id))
    };

    let world_level = start_world_level(world, player, activity);
    let run = RoguelikeRun {
        stage_id: stage.stage_id,
        level: stage.cur_level,
        weight_id,
        dungeon_id,
        onstage: stage.onstage_guids.iter().copied().map(Guid).collect(),
        backstage: stage.backstage_guids.iter().copied().map(Guid).collect(),
    };

    Ok(DungeonStart {
        dungeon_id,
        context: ActivityDungeon::Roguelike(run),
        revise_level: revise_level(data, row.revise_level_id, world_level),
    })
}

/// The world level limit, stood in for by the world level the record started at.
fn start_world_level(world: &World, player: Entity, activity: ActivityId) -> u32 {
    world
        .get::<Activities>(player)
        .and_then(|records| records.get(activity))
        .map_or(0, |record| record.start_world_level)
}

/// The stage dungeon start check past the stage row and the world.
fn check_can_start(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    detail: &RoguelikeDetailBin,
    stage: &RogueStageRow,
) -> Result<(), Retcode> {
    let stage_id = stage.stage_id;
    if detail.open_stages.binary_search(&stage_id).is_err() {
        return Err(Retcode::ROGUELIKE_DUNGEON_NOT_OPEN);
    }

    if detail.stages.iter().any(|bin| bin.is_in_combat) {
        return Err(Retcode::ROGUELIKE_DUNGEON_HAVE_UNFINISHED_PROGRESS);
    }

    let passed = |id: u32| {
        detail
            .stages
            .iter()
            .any(|bin| bin.stage_id == id && bin.is_passed)
    };

    let mut earlier = data.activity().roguelike.stages.iter();
    if earlier.any(|row| row.stage_id < stage_id && !passed(row.stage_id)) {
        return Err(Retcode::ROGUELIKE_DUNGEON_PRE_STAGE_NOT_FINISHED);
    }

    let pre_quest = QuestId(stage.pre_quest_id);
    if stage.pre_quest_id != 0 && !is_quest_finished(world, player, pre_quest) {
        return Err(Retcode::ROGUELIKE_DUNGEON_PRE_QUEST_NOT_FINISHED);
    }

    Ok(())
}

/// The avatar checks: formal avatars, each once, one to four onstage, four backstage.
fn check_team(
    world: &World,
    player: Entity,
    onstage: &[Guid],
    backstage: &[Guid],
) -> Result<(), Retcode> {
    if onstage.is_empty() || onstage.len() > MAX_TEAM_SIDE || backstage.len() > MAX_TEAM_SIDE {
        return Err(Retcode::FAIL);
    }

    let mut seen = BTreeSet::new();
    for &guid in onstage.iter().chain(backstage) {
        if avatar::by_guid(world, player, guid).is_none() || !seen.insert(guid) {
            return Err(Retcode::FAIL);
        }
    }

    Ok(())
}

/// The dungeon id by stage and level.
///
/// No weight row is the construction's refusal.
fn pick_dungeon(
    world: &mut World,
    data: &ResourcePack,
    stage_id: u32,
    level: u32,
) -> Result<(u32, DungeonId), Retcode> {
    let tables = &data.activity().roguelike;
    let weights = tables.level_weights(stage_id, level);
    let picked = world
        .resource_mut::<WorldRng>()
        .pick_weighted(&weights)
        .copied();
    let row = picked.and_then(|id| tables.weights.get(id));
    let Some(row) = row else {
        debug!("roguelike stage {stage_id} level {level} has no dungeon weight row");
        return Err(Retcode::FAIL);
    };

    Ok((row.id, DungeonId(row.dungeon_id)))
}

/// The world level's grade, else the last.
///
/// `None` keeps the dungeon's.
pub(crate) fn revise_level(
    data: &ResourcePack,
    revise_level_id: u32,
    world_level: u32,
) -> Option<u32> {
    let row = data.exploration().revise_level_grows.get(revise_level_id)?;
    let grade = row.grade.get(world_level as usize).or(row.grade.last());

    grade.copied()
}

/// Once the level is entered: avatars selected and the level's dungeon entered.
pub(crate) fn remember_entry(world: &mut World, player: Entity, run: &RoguelikeRun) {
    let Some((activity, mut detail)) = roguelike_detail(world, player) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let runes = equipped_rune_counts(&data, &detail.equipped_runes);
    let elements = element_count(world, player, run);
    let coin_a = std::mem::take(&mut detail.coin_a);
    let stage = stage_bin(&mut detail, run.stage_id);
    let is_fresh = !stage.is_in_combat;
    let builds_rooms = is_fresh || stage.is_entering_next_level || stage.cells.is_empty();

    if is_fresh {
        stage.is_in_combat = true;
        stage.is_explored = true;
        stage.onstage_guids = run.onstage.iter().map(|guid| guid.0).collect();
        stage.backstage_guids = run.backstage.iter().map(|guid| guid.0).collect();
        stage.avatar_count =
            u32::try_from(run.onstage.len() + run.backstage.len()).unwrap_or(u32::MAX);
        stage.avatar_element_count = elements;
        stage.runes = runes;
    }

    if stage.is_entering_next_level {
        clear_level(&data.activity().roguelike, stage);
    }

    stage.cur_level = run.level;
    stage.is_entering_next_level = false;
    stage.has_temp_leaved = false;
    stage.weight_id = run.weight_id;
    stage.dungeon_id = run.dungeon_id.0;

    if builds_rooms {
        let mut rng = world.resource_mut::<WorldRng>();
        construct(&mut rng, &data.activity().roguelike, stage);
    }

    if !is_fresh {
        detail.coin_a = coin_a;
    }

    write_detail(world, player, activity, &detail);
    if is_fresh && coin_a > 0 {
        send_coin_info(world, player, activity);
    }

    send_info(world, player, activity);
}

/// The run's formal avatars' distinct current elements.
fn element_count(world: &World, player: Entity, run: &RoguelikeRun) -> u32 {
    let team = run.onstage.iter().chain(&run.backstage);
    let elements: BTreeSet<u32> = team
        .filter_map(|&guid| avatar::by_guid(world, player, guid))
        .map(|avatar| avatar::element(world, avatar).code())
        .collect();

    u32::try_from(elements.len()).unwrap_or(u32::MAX)
}

/// The equipped runes into the rune counts: each at its default use count.
fn equipped_rune_counts(data: &ResourcePack, equipped: &[u32]) -> Vec<RoguelikeRuneCountBin> {
    let runes = &data.activity().roguelike.runes;
    let count = |rune_id: u32| {
        let uses = runes.get(rune_id).map_or(0, |rune| rune.default_use_count);
        RoguelikeRuneCountBin {
            rune_id,
            left_count: uses,
            max_count: uses,
            ..RoguelikeRuneCountBin::default()
        }
    };

    equipped.iter().copied().map(count).collect()
}

/// The success, failure and the cancel's temporary leave.
pub fn settle_level(
    world: &mut World,
    player: Entity,
    run: &RoguelikeRun,
    end: LevelEnd,
) -> Option<RoguelikeDungeonSettleInfo> {
    // Step 1: Open the stage and start the settle info.
    let (activity, mut detail) = roguelike_detail(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let stage_row = data.activity().roguelike.stages.get(run.stage_id)?;
    let mut info = RoguelikeDungeonSettleInfo {
        cur_level: run.level,
        stage_id: run.stage_id,
        ..RoguelikeDungeonSettleInfo::default()
    };

    let stage = stage_bin(&mut detail, run.stage_id);
    if end != LevelEnd::Left {
        let all_fights = all_fights_finished(stage);
        stage
            .level_finish_all_challenge
            .insert(run.level, all_fights);
    }

    // Step 2: Settle the end of the level.
    let ending = LevelEndCx { stage_row, run, end }.settle(stage, &mut info);
    let LevelEnding { coins, settled_picks, run_end } = ending;

    // Step 3: Book the coins.
    let ended = info.is_final_level || end == LevelEnd::Lost;
    let coin_a = if ended {
        std::mem::take(&mut detail.coin_a)
    } else {
        0
    };

    detail.coin_b = detail.coin_b.saturating_add(coins.0);
    detail.coin_c = detail.coin_c.saturating_add(coins.1);
    if end == LevelEnd::Won {
        unlock_runes(&mut detail.runes, &stage_row.unlock_rune_list);
    }

    // Step 4: Save and report the picks.
    write_detail(world, player, activity, &detail);
    report_settled_picks(world, player, &settled_picks);
    if let Some(run_end) = run_end {
        report_run_end(world, player, &run_end);
    }

    if coin_a > 0 {
        send_coin_info(world, player, activity);
    }

    if end != LevelEnd::Left {
        send_info(world, player, activity);
    }

    Some(info)
}

/// What a level's end hands the settle that books and reports it.
struct LevelEnding {
    coins: (u32, u32),
    settled_picks: BTreeMap<u32, u32>,
    run_end: Option<RunEnd>,
}

/// The run, stage row and end a level settles against.
struct LevelEndCx<'a> {
    stage_row: &'a RogueStageRow,
    run: &'a RoguelikeRun,
    end: LevelEnd,
}

impl LevelEndCx<'_> {
    /// Moves the stage to the next level or ends it, filling the settle info.
    fn settle(
        &self,
        stage: &mut RoguelikeStageBin,
        info: &mut RoguelikeDungeonSettleInfo,
    ) -> LevelEnding {
        let (stage_row, run, end) = (self.stage_row, self.run, self.end);
        let mut coins = (0, 0);
        let mut settled_picks = BTreeMap::new();
        let mut run_end = None;
        match end {
            LevelEnd::Left => {
                stage.has_temp_leaved = true;
                clear_when_temp_leave(stage);
            }
            LevelEnd::Won if run.level < stage_row.max_level => {
                stage.max_passed_level = stage.max_passed_level.max(stage.cur_level);
                stage.is_entering_next_level = true;
                stage.cur_level = run.level + 1;
            }
            LevelEnd::Won | LevelEnd::Lost => {
                if end == LevelEnd::Won {
                    stage.max_passed_level = stage.max_passed_level.max(stage.cur_level);
                    stage.is_passed = true;
                    info.is_final_level = true;
                }

                run_end = Some(RunEnd::of(stage, end == LevelEnd::Won));
                if end == LevelEnd::Lost {
                    settled_picks = std::mem::take(&mut stage.chosen_card_types);
                }

                fill_settle_info(stage, stage_row, info);
                coins = flush_coins(stage, stage_row);
                clear_runtime(stage);
            }
        }

        LevelEnding { coins, settled_picks, run_end }
    }
}

/// The dungeon settle event of a run's last settle, read before its runtime clears.
#[derive(Clone, Copy, Debug)]
struct RunEnd {
    stage_id: u32,
    /// Passed in combat: no settle event is built for a stage out of combat.
    passed: bool,
    avatars: u32,
    elements: u32,
    any_dead: bool,
    all_fights: bool,
    kills: u32,
    used_spring: bool,
}

impl RunEnd {
    fn of(stage: &RoguelikeStageBin, won: bool) -> Self {
        Self {
            stage_id: stage.stage_id,
            passed: won && stage.is_in_combat,
            avatars: stage.avatar_count,
            elements: stage.avatar_element_count,
            any_dead: stage.is_avatar_dead,
            all_fights: stage.level_finish_all_challenge.values().all(|&all| all),
            kills: stage.kill_monster_num,
            used_spring: stage.is_used_spring,
        }
    }
}

type PassedStep = fn(&WatcherConfig, &RunEnd) -> Option<Step>;

/// The monster die trigger with the run's count, then the passed stage's settle event.
fn report_run_end(world: &mut World, player: Entity, end: &RunEnd) {
    use WatcherTriggerType as T;

    let kills = Kills {
        stage_id: end.stage_id,
        count: end.kills,
        at_run_end: true,
    };

    watcher::report_with(world, player, T::RogueKillMonsterNum, &kills, kill_step);
    if !end.passed {
        return;
    }

    let passed: [(T, PassedStep); 5] = [
        (T::RogueFinishWithoutUsingSpringCell, no_spring_step),
        (T::RogueFinishAllChallengeCell, all_fights_step),
        (
            T::RogueFinishWithAvatarElementTypeNumLessThan,
            element_num_step,
        ),
        (T::RogueFinishWithAvatarNumLessThan, avatar_num_step),
        (T::RogueFinishNoAvatarDead, no_dead_step),
    ];
    for (kind, step) in passed {
        watcher::report_with(world, player, kind, end, step);
    }
}

/// Stage `param[0]` passed, no spring used.
fn no_spring_step(config: &WatcherConfig, end: &RunEnd) -> Option<Step> {
    (config.param(0) == Some(end.stage_id) && !end.used_spring).then_some(Step::Add(1))
}

/// Stage `param[0]` passed with every level's fights won.
fn all_fights_step(config: &WatcherConfig, end: &RunEnd) -> Option<Step> {
    (config.param(0) == Some(end.stage_id) && end.all_fights).then_some(Step::Add(1))
}

/// At most `param[0]` elements, stage `param[1]`.
fn element_num_step(config: &WatcherConfig, end: &RunEnd) -> Option<Step> {
    let fits = config.param(0).is_some_and(|most| end.elements <= most);

    (config.param(1) == Some(end.stage_id) && fits).then_some(Step::Add(1))
}

/// Stage `param[1]` passed with at most `param[0]` avatars.
fn avatar_num_step(config: &WatcherConfig, end: &RunEnd) -> Option<Step> {
    let fits = config.param(0).is_some_and(|most| end.avatars <= most);

    (config.param(1) == Some(end.stage_id) && fits).then_some(Step::Add(1))
}

/// Stage `param[0]` passed with no copy of the run dead.
fn no_dead_step(config: &WatcherConfig, end: &RunEnd) -> Option<Step> {
    (config.param(0) == Some(end.stage_id) && !end.any_dead).then_some(Step::Add(1))
}

/// One kill in a level, or the run's count at its end.
struct Kills {
    stage_id: u32,
    count: u32,
    at_run_end: bool,
}

/// Stage `param[0]`, where 0 is any.
///
/// `param[1]` adds each kill, else run count.
fn kill_step(config: &WatcherConfig, kills: &Kills) -> Option<Step> {
    let stage = config.param(0).unwrap_or(0);
    if stage != 0 && stage != kills.stage_id {
        return None;
    }

    let accumulates = config.param(1).is_some_and(|flag| flag != 0);

    match (accumulates, kills.at_run_end) {
        (true, false) => Some(Step::Add(kills.count)),
        (false, true) => Some(Step::Set(kills.count)),
        _ => None,
    }
}

/// Nothing for a stage out of combat.
fn fill_settle_info(
    stage: &RoguelikeStageBin,
    row: &RogueStageRow,
    info: &mut RoguelikeDungeonSettleInfo,
) {
    if !stage.is_in_combat {
        return;
    }

    let count = |count: &RoguelikeChallengeCountBin| {
        let coins = RoguelikeSettleCoinInfo {
            cell_num: count.cell_num,
            coin_b: count.coin_b,
            coin_c: count.coin_c,
            ..RoguelikeSettleCoinInfo::default()
        };
        (count.difficulty, coins)
    };

    let finished = stage.finished_challenges.iter().map(count);
    info.finished_challenge_cell_num_map = finished.collect();
    info.total_coin_b_num = stage.cached_coin_b_num;
    info.total_coin_c_num = stage.cached_coin_c_num;

    let coin_c = stage.coin_c_num.saturating_add(stage.cached_coin_c_num);
    info.is_coin_c_reach_limit = coin_c >= row.max_coin;
}

/// Flushes the coins: the cached coin B whole, coin C up to the stage's `maxCoin`.
fn flush_coins(stage: &mut RoguelikeStageBin, row: &RogueStageRow) -> (u32, u32) {
    let coin_b = stage.cached_coin_b_num;
    let room = row.max_coin.saturating_sub(stage.coin_c_num);
    let coin_c = stage.cached_coin_c_num.min(room);
    stage.coin_c_num += coin_c;
    stage.cached_coin_b_num = 0;
    stage.cached_coin_c_num = 0;

    (coin_b, coin_c)
}

/// Clears the stage's runtime data with the runtime's team and rune counts.
fn clear_runtime(stage: &mut RoguelikeStageBin) {
    stage.is_in_combat = false;
    stage.is_entering_next_level = false;
    stage.has_temp_leaved = false;
    stage.cur_level = 0;
    stage.cached_coin_b_num = 0;
    stage.cached_coin_c_num = 0;
    stage.onstage_guids.clear();
    stage.backstage_guids.clear();
    stage.avatar_count = 0;
    stage.avatar_element_count = 0;
    stage.is_avatar_dead = false;
    stage.kill_monster_num = 0;
    stage.level_finish_all_challenge.clear();
    stage.is_used_spring = false;
    stage.runes.clear();
    stage.weight_id = 0;
    stage.dungeon_id = 0;
    stage.cells.clear();
    stage.explored_cells.clear();
    stage.cur_cell_id = 0;
    stage.finished_challenges.clear();
    stage.selected_cards.clear();
    stage.curses.clear();
    stage.offered_cards.clear();
    stage.offered_depot_id = 0;
    stage.is_offer_refreshable = false;
    stage.card_cell_id = 0;
    stage.refresh_count = 0;
    stage.drawn_cells.clear();
    stage.draws_without_ssr = 0;
    stage.free_refreshes = 0;
    stage.noheal_guids.clear();
    stage.dynamic_team_values.clear();
    stage.viewed_cards.clear();
    stage.viewed_curses.clear();
    stage.chosen_card_types.clear();
}

/// Adds each rune to `unlocked` once, keeping it ascending.
pub(crate) fn unlock_runes(unlocked: &mut Vec<u32>, runes: &[u32]) {
    for &rune in runes {
        if let Err(at) = unlocked.binary_search(&rune) {
            unlocked.insert(at, rune);
        }
    }
}

/// Enters the next level after the success settle: the next level, `None` once passed.
pub fn next_level_start(
    world: &mut World,
    player: Entity,
) -> Result<Option<DungeonStart>, Retcode> {
    let (activity, detail) = roguelike_detail(world, player).ok_or(Retcode::FAIL)?;
    let Some(stage) = detail.stages.iter().find(|bin| bin.is_in_combat) else {
        return Ok(None);
    };

    if !stage.is_entering_next_level {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().roguelike.stages.get(stage.stage_id);
    let row = row.ok_or(Retcode::FAIL)?;

    resume(world, player, activity, &data, row, stage).map(Some)
}

/// 7.2 has no `RoguelikeGiveUpReq`.
pub fn give_up(world: &mut World, player: Entity, stage_id: u32) -> Result<GiveUp, Retcode> {
    let (activity, mut detail) = roguelike_detail(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    let running = detail.stages.iter().find(|bin| bin.is_in_combat);
    let in_level = running.is_some_and(|bin| !bin.is_entering_next_level);
    if in_level && world.get::<InRoguelikeLevel>(player).is_some() {
        return Ok(GiveUp::SettleLevel);
    }

    let ended_id = match running {
        Some(bin) if in_level => bin.stage_id,
        _ => stage_id,
    };

    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().roguelike.stages.get(ended_id);
    let row = row.ok_or(Retcode::FAIL)?;
    let stage = stage_bin(&mut detail, ended_id);
    if !stage.is_in_combat {
        return Err(Retcode::FAIL);
    }

    // The request's stage is reported even when the running one ended.
    let mut info = RoguelikeDungeonSettleInfo {
        stage_id,
        cur_level: stage.cur_level,
        ..RoguelikeDungeonSettleInfo::default()
    };

    fill_settle_info(stage, row, &mut info);

    let (coin_b, coin_c) = flush_coins(stage, row);
    let settled_picks = std::mem::take(&mut stage.chosen_card_types);
    let run_end = RunEnd::of(stage, false);

    clear_runtime(stage);
    detail.coin_b = detail.coin_b.saturating_add(coin_b);
    detail.coin_c = detail.coin_c.saturating_add(coin_c);
    write_detail(world, player, activity, &detail);
    report_settled_picks(world, player, &settled_picks);
    report_run_end(world, player, &run_end);
    send_info(world, player, activity);

    Ok(GiveUp::Ended(info))
}

/// A monster dying in an unsettled level of the run's stage.
pub fn monster_died(world: &mut World, player: Entity, stage_id: u32) {
    let Some((activity, mut detail)) = roguelike_detail(world, player) else {
        return;
    };

    let stage = detail
        .stages
        .iter_mut()
        .find(|bin| bin.stage_id == stage_id);
    let Some(stage) = stage.filter(|bin| bin.is_in_combat) else {
        return;
    };

    stage.kill_monster_num = stage.kill_monster_num.saturating_add(1);

    write_detail(world, player, activity, &detail);
    let kills = Kills { stage_id, count: 1, at_run_end: false };
    watcher::report_with(
        world,
        player,
        WatcherTriggerType::RogueKillMonsterNum,
        &kills,
        kill_step,
    );
}

/// An avatar copy dying in the run's level.
pub fn avatar_died(world: &mut World, player: Entity, stage_id: u32) {
    let Some((activity, mut detail)) = roguelike_detail(world, player) else {
        return;
    };

    let stage = detail
        .stages
        .iter_mut()
        .find(|bin| bin.stage_id == stage_id);
    let Some(stage) = stage.filter(|bin| bin.is_in_combat && !bin.is_avatar_dead) else {
        return;
    };

    stage.is_avatar_dead = true;

    write_detail(world, player, activity, &detail);
}

/// A rune trigger in a running level: a chosen rune with uses left loses one.
pub fn trigger_rune(world: &mut World, player: Entity, rune_id: u32) -> Result<u32, Retcode> {
    let (activity, mut detail) = roguelike_detail(world, player).ok_or(Retcode::FAIL)?;
    let stage = detail.stages.iter_mut().find(|bin| bin.is_in_combat);
    let stage = stage.ok_or(Retcode::FAIL)?;
    let data = world.resource::<GameData>().0.clone();
    let free_percent = rune_free_percent(&data.activity().roguelike, stage);
    let rune = stage.runes.iter_mut().find(|rune| rune.rune_id == rune_id);
    let rune = rune.ok_or(Retcode::FAIL)?;
    if rune.left_count == 0 {
        return Err(Retcode::ROGUELIKE_RUNE_COUNT_NOT_ENOUGH);
    }

    if !world.resource_mut::<WorldRng>().chance(free_percent, 100) {
        rune.left_count -= 1;
    }

    let left = rune.left_count;
    write_detail(world, player, activity, &detail);

    Ok(left)
}

/// The rune available count, 0 for a rune the run did not choose.
pub fn rune_left(world: &World, player: Entity, rune_id: u32) -> u32 {
    let Some((_, detail)) = roguelike_detail(world, player) else {
        return 0;
    };

    let mut runes = detail.stages.iter().filter(|bin| bin.is_in_combat);
    let rune = runes.find_map(|bin| bin.runes.iter().find(|rune| rune.rune_id == rune_id));

    rune.map_or(0, |rune| rune.left_count)
}

pub(crate) fn roguelike_detail(
    world: &World,
    player: Entity,
) -> Option<(ActivityId, RoguelikeDetailBin)> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::RoguelikeDungeon)?;
    let detail = read_detail::<RoguelikeDetailBin>(world, player, activity).unwrap_or_default();

    Some((activity, detail))
}

/// The stage's saved runtime, added at its id's place when it has none yet.
fn stage_bin(detail: &mut RoguelikeDetailBin, stage_id: u32) -> &mut RoguelikeStageBin {
    let at = detail.stages.partition_point(|bin| bin.stage_id < stage_id);
    if detail
        .stages
        .get(at)
        .is_none_or(|bin| bin.stage_id != stage_id)
    {
        let bin = RoguelikeStageBin { stage_id, ..RoguelikeStageBin::default() };
        detail.stages.insert(at, bin);
    }

    &mut detail.stages[at]
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{self, Cost, RoguelikeCoin};
    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_proto::game::{ActionReasonType, ActivityCoinInfoNotify, RogueCellState};
    use open_shen_resources::{
        AvatarSelectionRow, NewActivityRow, RogueCellType, RoguelikeDungeonWeightRow,
        RoguelikeRuneRow, RoguelikeTables, Table, TriggerConfig, TypeName,
    };
    use open_shen_types::{ItemCount, ItemId};

    use super::*;
    use crate::activities::roguelike::{check_coin, equip_runes, open_stage};
    use crate::avatar::selection::select_avatar_card;
    use crate::dungeon_context::entered;
    use crate::ids::ActivityCondId;
    use crate::proto::RoguelikeCellBin;
    use crate::record::CondState;
    use crate::testing::*;

    const ROGUELIKE: u32 = 2008;
    const STORY_QUEST: u32 = 4_002_017;
    const UNLOCKED_RUNE: u32 = 110;
    const PICK_COND: u32 = 2_008_001;
    const COIN_A: ItemId = ItemId(132);
    const COIN_B: ItemId = ItemId(133);
    const COIN_C: ItemId = ItemId(134);

    fn pack() -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: ROGUELIKE,
            activity_type: TypeName::Known(NewActivityType::RoguelikeDungeon),
            ..NewActivityRow::default()
        });

        tables.activities = Table::from_rows("activities", activities).unwrap();
        let stage = |stage_id, pre_quest_id, unlock_rune_list| RogueStageRow {
            stage_id,
            max_level: 2,
            max_coin: 100,
            pre_quest_id,
            unlock_rune_list,
            ..RogueStageRow::default()
        };

        let stages = vec![
            stage(1, 0, vec![UNLOCKED_RUNE]),
            stage(2, STORY_QUEST, vec![]),
            stage(3, 0, vec![]),
        ];
        let rune = |id| RoguelikeRuneRow { id, is_default_unlock: true, default_use_count: 2 };
        let weight = |id, stage, level, dungeon_id| RoguelikeDungeonWeightRow {
            id,
            stage,
            level,
            dungeon_id,
            weight: 100,
            ..RoguelikeDungeonWeightRow::default()
        };

        let weights = vec![
            weight(1, 1, 1, 3017),
            weight(2, 1, 2, 3020),
            weight(3, 2, 1, 3021),
        ];
        tables.roguelike = RoguelikeTables {
            stages: Table::from_rows("stages", stages).unwrap(),
            runes: Table::from_rows("runes", vec![rune(101), rune(102)]).unwrap(),
            weights: Table::from_rows("weights", weights).unwrap(),
            ..RoguelikeTables::default()
        };

        let pick = AvatarSelectionRow {
            schedule_id: 1,
            cond_id: PICK_COND,
            avatar_reward_list: vec![FIVE_GEMS],
            cost_item_id_list: vec![COIN_C],
            cost_item_num_list: vec![60],
            ..AvatarSelectionRow::default()
        };

        tables.avatar_selections = Table::from_rows("selections", vec![pick]).unwrap();

        let mut pack = test_pack();
        pack.set_activity(tables);

        pack
    }

    fn harness() -> (Harness, Vec<Guid>) {
        let mut harness = Harness::open_in(ROGUELIKE, pack());
        let guids = EXPEDITION_AVATARS[..5]
            .iter()
            .map(|&avatar_id| {
                harness.obtain_avatar(avatar_id, 80);
                let avatar = avatar::by_id(&harness.world, harness.player, avatar_id).unwrap();

                harness.world.get::<ObjectGuid>(avatar).unwrap().0
            })
            .collect();
        for stage_id in [1, 2, 3] {
            let player = harness.player;
            open_stage(&mut harness.world, player, ActivityId(ROGUELIKE), stage_id);
        }

        (harness, guids)
    }

    fn start(
        harness: &mut Harness,
        stage_id: u32,
        onstage: &[Guid],
    ) -> Result<DungeonStart, Retcode> {
        let player = harness.player;
        start_stage(&mut harness.world, player, stage_id, onstage, &[])
    }

    fn enter(harness: &mut Harness, start: &DungeonStart) -> RoguelikeRun {
        let player = harness.player;
        entered(&mut harness.world, player, &start.context);
        let ActivityDungeon::Roguelike(run) = &start.context else {
            panic!("not a roguelike start: {start:?}");
        };

        run.clone()
    }

    fn settle(
        harness: &mut Harness,
        run: &RoguelikeRun,
        end: LevelEnd,
    ) -> RoguelikeDungeonSettleInfo {
        let player = harness.player;
        settle_level(&mut harness.world, player, run, end).unwrap()
    }

    fn stage(harness: &Harness, stage_id: u32) -> RoguelikeStageBin {
        let activity = ActivityId(ROGUELIKE);
        let detail = read_detail::<RoguelikeDetailBin>(&harness.world, harness.player, activity);
        let detail = detail.unwrap_or_default();
        let found = detail
            .stages
            .into_iter()
            .find(|bin| bin.stage_id == stage_id);

        found.unwrap_or_default()
    }

    fn pass_stage_one(harness: &mut Harness, team: &[Guid]) {
        let first = start(harness, 1, team).unwrap();
        let run = enter(harness, &first);
        settle(harness, &run, LevelEnd::Won);

        let player = harness.player;
        let second = next_level_start(&mut harness.world, player)
            .unwrap()
            .unwrap();
        let run = enter(harness, &second);
        settle(harness, &run, LevelEnd::Won);
    }

    #[test]
    fn a_stage_start_picks_its_level_one_dungeon_with_the_picked_team() {
        let (mut harness, guids) = harness();

        let start = start(&mut harness, 1, &guids[..2]).unwrap();

        assert_eq!(start.dungeon_id, DungeonId(3017));
        assert_eq!(start.revise_level, None);
        let ActivityDungeon::Roguelike(run) = start.context else {
            panic!("not a roguelike start");
        };

        assert_eq!((run.stage_id, run.level, run.weight_id), (1, 1, 1));
        assert_eq!(run.onstage, guids[..2]);
        assert!(run.backstage.is_empty());
    }

    #[test]
    fn a_start_runs_the_stage_and_team_checks() {
        let (mut harness, guids) = harness();
        let team = &guids[..1];

        assert_eq!(start(&mut harness, 9, team), Err(Retcode::FAIL));
        assert_eq!(
            start(&mut harness, 2, team),
            Err(Retcode::ROGUELIKE_DUNGEON_PRE_STAGE_NOT_FINISHED)
        );
        assert_eq!(start(&mut harness, 1, &[]), Err(Retcode::FAIL));
        assert_eq!(start(&mut harness, 1, &guids), Err(Retcode::FAIL));
        assert_eq!(
            start(&mut harness, 1, &[guids[0], guids[0]]),
            Err(Retcode::FAIL)
        );
        assert_eq!(start(&mut harness, 1, &[Guid(404)]), Err(Retcode::FAIL));

        let player = harness.player;
        let backstage = start_stage(&mut harness.world, player, 1, team, &guids);
        assert_eq!(backstage, Err(Retcode::FAIL));

        let mut closed = Harness::new();
        assert_eq!(start(&mut closed, 1, team), Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn a_running_stage_refuses_any_other_start_and_a_passed_one_leaves_its_pre_quest() {
        let (mut harness, guids) = harness();
        let team = &guids[..1];
        let first = start(&mut harness, 1, team).unwrap();
        enter(&mut harness, &first);

        let busy = Err(Retcode::ROGUELIKE_DUNGEON_HAVE_UNFINISHED_PROGRESS);
        assert_eq!(start(&mut harness, 3, team), busy);

        let mut harness = self::harness().0;
        pass_stage_one(&mut harness, team);
        let pre_quest = Err(Retcode::ROGUELIKE_DUNGEON_PRE_QUEST_NOT_FINISHED);
        assert_eq!(start(&mut harness, 2, team), pre_quest);
    }

    #[test]
    fn a_stage_without_a_weight_row_for_its_level_is_refused() {
        let (mut harness, guids) = harness();
        pass_stage_one(&mut harness, &guids[..1]);

        let player = harness.player;
        let detail =
            read_detail::<RoguelikeDetailBin>(&harness.world, player, ActivityId(ROGUELIKE));
        let mut detail = detail.unwrap();
        stage_bin(&mut detail, 2).is_passed = true;
        write_detail(&mut harness.world, player, ActivityId(ROGUELIKE), &detail);

        assert_eq!(start(&mut harness, 3, &guids[..1]), Err(Retcode::FAIL));
    }

    #[test]
    fn entering_puts_the_stage_in_combat_with_its_team_and_rune_counts() {
        let (mut harness, guids) = harness();
        let player = harness.player;
        equip_runes(&mut harness.world, player, &[102, 101]).unwrap();
        let first = start(&mut harness, 1, &guids[..2]).unwrap();

        enter(&mut harness, &first);

        let stage = stage(&harness, 1);
        assert!(stage.is_in_combat && stage.is_explored);
        assert_eq!((stage.cur_level, stage.dungeon_id), (1, 3017));
        assert_eq!(stage.onstage_guids, [guids[0].0, guids[1].0]);
        assert_eq!(stage.avatar_count, 2);

        let runes: Vec<_> = stage
            .runes
            .iter()
            .map(|r| (r.rune_id, r.left_count, r.max_count))
            .collect();
        assert_eq!(runes, [(102, 2, 2), (101, 2, 2)]);
    }

    #[test]
    fn a_passed_stage_moves_the_avatar_num_watchers_its_team_fits() {
        let (mut harness, guids) = harness();
        let watch = |harness: &mut Harness, id: u32, params: [&str; 2]| {
            let mut trigger = TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::RogueFinishWithAvatarNumLessThan),
                params: Default::default(),
            };

            trigger.params[0] = params[0].into();
            trigger.params[1] = params[1].into();
            let id = WatcherId::new(WatcherKind::Activity, id);
            let config = WatcherConfig::new(&trigger, 1);
            watcher::add(&mut harness.world, harness.player, id, &config);

            id
        };

        let fits = watch(&mut harness, 1, ["2", "1"]);
        let too_many = watch(&mut harness, 2, ["1", "1"]);
        let other_stage = watch(&mut harness, 3, ["2", "3"]);

        let first = start(&mut harness, 1, &guids[..2]).unwrap();
        let run = enter(&mut harness, &first);
        settle(&mut harness, &run, LevelEnd::Won);
        let cur = |harness: &Harness, id| {
            let progress = watcher::progress(&harness.world, harness.player, id);
            progress.map_or(0, |progress| progress.cur)
        };

        assert_eq!(cur(&harness, fits), 0);
        let player = harness.player;
        let second = next_level_start(&mut harness.world, player)
            .unwrap()
            .unwrap();
        let run = enter(&mut harness, &second);
        settle(&mut harness, &run, LevelEnd::Won);

        let moved = [fits, too_many, other_stage].map(|id| cur(&harness, id));
        assert_eq!(moved, [1, 0, 0]);
    }

    #[test]
    fn a_passed_stage_reports_the_team_size_it_entered_with() {
        let (mut harness, guids) = harness();
        let mut trigger = TriggerConfig {
            trigger: TypeName::Known(WatcherTriggerType::RogueFinishWithAvatarNumLessThan),
            params: Default::default(),
        };

        trigger.params[0] = "1".into();
        trigger.params[1] = "1".into();

        let id = WatcherId::new(WatcherKind::Activity, 1);
        let config = WatcherConfig::new(&trigger, 1);
        let player = harness.player;
        watcher::add(&mut harness.world, player, id, &config);

        let first = start(&mut harness, 1, &guids[..2]).unwrap();
        let run = enter(&mut harness, &first);
        let activity = ActivityId(ROGUELIKE);
        let mut detail = read_detail::<RoguelikeDetailBin>(&harness.world, player, activity);
        let detail = detail.get_or_insert_default();
        stage_bin(detail, 1).onstage_guids.pop();
        write_detail(&mut harness.world, player, activity, detail);
        settle(&mut harness, &run, LevelEnd::Won);

        let second = next_level_start(&mut harness.world, player)
            .unwrap()
            .unwrap();
        let run = enter(&mut harness, &second);
        settle(&mut harness, &run, LevelEnd::Won);

        let progress = watcher::progress(&harness.world, player, id);
        assert_eq!(progress.map(|progress| progress.cur), Some(0));
    }

    /// The spring watcher's progress once stage 1 passes, its spring used on level 2 or not.
    fn spring_watcher_after_a_pass(used_spring: bool) -> u32 {
        let (mut harness, guids) = harness();
        let mut trigger = TriggerConfig {
            trigger: TypeName::Known(WatcherTriggerType::RogueFinishWithoutUsingSpringCell),
            params: Default::default(),
        };

        trigger.params[0] = "1".into();
        let id = WatcherId::new(WatcherKind::Activity, 1);
        let config = WatcherConfig::new(&trigger, 1);
        let player = harness.player;
        watcher::add(&mut harness.world, player, id, &config);

        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        let run = enter(&mut harness, &first);
        settle(&mut harness, &run, LevelEnd::Won);

        let second = next_level_start(&mut harness.world, player)
            .unwrap()
            .unwrap();
        let run = enter(&mut harness, &second);
        let activity = ActivityId(ROGUELIKE);
        let mut detail = read_detail::<RoguelikeDetailBin>(&harness.world, player, activity);
        let detail = detail.get_or_insert_default();
        stage_bin(detail, 1).is_used_spring = used_spring;
        write_detail(&mut harness.world, player, activity, detail);
        settle(&mut harness, &run, LevelEnd::Won);

        assert!(!stage(&harness, 1).is_used_spring);
        let progress = watcher::progress(&harness.world, player, id);

        progress.map_or(0, |progress| progress.cur)
    }

    #[test]
    fn a_stage_passed_without_a_spring_moves_the_spring_watcher() {
        assert_eq!(spring_watcher_after_a_pass(false), 1);
        assert_eq!(spring_watcher_after_a_pass(true), 0);
    }

    #[test]
    fn a_lost_stage_moves_no_avatar_num_watcher() {
        let (mut harness, guids) = harness();
        let mut trigger = TriggerConfig {
            trigger: TypeName::Known(WatcherTriggerType::RogueFinishWithAvatarNumLessThan),
            params: Default::default(),
        };

        trigger.params[0] = "4".into();
        trigger.params[1] = "1".into();

        let id = WatcherId::new(WatcherKind::Activity, 1);
        let config = WatcherConfig::new(&trigger, 1);
        let player = harness.player;
        watcher::add(&mut harness.world, player, id, &config);

        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        let run = enter(&mut harness, &first);
        settle(&mut harness, &run, LevelEnd::Lost);

        let progress = watcher::progress(&harness.world, player, id);
        assert_eq!(progress.map(|progress| progress.cur), Some(0));
    }

    fn watch(
        harness: &mut Harness,
        id: u32,
        kind: WatcherTriggerType,
        params: &[&str],
    ) -> WatcherId {
        let mut trigger = TriggerConfig {
            trigger: TypeName::Known(kind),
            params: Default::default(),
        };

        for (slot, param) in params.iter().enumerate() {
            trigger.params[slot] = (*param).into();
        }

        let id = WatcherId::new(WatcherKind::Activity, id);
        let config = WatcherConfig::new(&trigger, 99);
        watcher::add(&mut harness.world, harness.player, id, &config);

        id
    }

    fn cur(harness: &Harness, id: WatcherId) -> u32 {
        let progress = watcher::progress(&harness.world, harness.player, id);
        progress.map_or(0, |progress| progress.cur)
    }

    fn won_level(harness: &mut Harness, run: &RoguelikeRun) -> RoguelikeRun {
        settle(harness, run, LevelEnd::Won);
        let player = harness.player;
        let next = next_level_start(&mut harness.world, player)
            .unwrap()
            .unwrap();

        enter(harness, &next)
    }

    #[test]
    fn a_passed_stage_moves_the_element_num_watchers_its_team_fits() {
        let (mut harness, guids) = harness();
        let kind = WatcherTriggerType::RogueFinishWithAvatarElementTypeNumLessThan;
        let fits = watch(&mut harness, 1, kind, &["2", "1"]);
        let too_many = watch(&mut harness, 2, kind, &["1", "1"]);
        let other_stage = watch(&mut harness, 3, kind, &["2", "3"]);

        let first = start(&mut harness, 1, &guids[..2]).unwrap();
        let run = enter(&mut harness, &first);
        assert_eq!(stage(&harness, 1).avatar_element_count, 2);
        let run = won_level(&mut harness, &run);
        settle(&mut harness, &run, LevelEnd::Won);

        let moved = [fits, too_many, other_stage].map(|id| cur(&harness, id));
        assert_eq!(moved, [1, 0, 0]);
    }

    #[test]
    fn a_death_in_any_level_keeps_the_no_avatar_dead_watcher_still() {
        let kind = WatcherTriggerType::RogueFinishNoAvatarDead;
        let (mut clean, guids) = harness();
        let unhurt = watch(&mut clean, 1, kind, &["1"]);
        let other_stage = watch(&mut clean, 2, kind, &["3"]);
        let first = start(&mut clean, 1, &guids[..1]).unwrap();
        let run = enter(&mut clean, &first);
        let run = won_level(&mut clean, &run);
        settle(&mut clean, &run, LevelEnd::Won);
        assert_eq!([unhurt, other_stage].map(|id| cur(&clean, id)), [1, 0]);

        let (mut hurt, guids) = harness();
        let died = watch(&mut hurt, 1, kind, &["1"]);
        let first = start(&mut hurt, 1, &guids[..1]).unwrap();
        let run = enter(&mut hurt, &first);
        let player = hurt.player;
        avatar_died(&mut hurt.world, player, 1);
        assert!(stage(&hurt, 1).is_avatar_dead);

        let run = won_level(&mut hurt, &run);
        settle(&mut hurt, &run, LevelEnd::Won);

        assert_eq!(cur(&hurt, died), 0);
        assert!(!stage(&hurt, 1).is_avatar_dead);
    }

    #[test]
    fn the_all_challenge_cell_watcher_needs_every_levels_fights_finished() {
        let kind = WatcherTriggerType::RogueFinishAllChallengeCell;
        let fight = |state: RogueCellState| RoguelikeCellBin {
            cell_id: 1,
            cell_type: RogueCellType::Normal.code(),
            state: state.0 as u32,
            ..RoguelikeCellBin::default()
        };

        let pass_with_first_room = |state: RogueCellState| {
            let (mut harness, guids) = harness();
            let id = watch(&mut harness, 1, kind, &["1"]);
            let first = start(&mut harness, 1, &guids[..1]).unwrap();
            let run = enter(&mut harness, &first);
            let player = harness.player;
            let activity = ActivityId(ROGUELIKE);
            let mut detail = read_detail::<RoguelikeDetailBin>(&harness.world, player, activity);
            let detail = detail.get_or_insert_default();
            stage_bin(detail, 1).cells = vec![fight(state)];
            write_detail(&mut harness.world, player, activity, detail);

            let run = won_level(&mut harness, &run);
            settle(&mut harness, &run, LevelEnd::Won);

            cur(&harness, id)
        };

        assert_eq!(pass_with_first_room(RogueCellState::FINISH), 1);
        assert_eq!(pass_with_first_room(RogueCellState::SUCCESS), 0);
    }

    #[test]
    fn kill_watchers_add_each_kill_or_take_the_runs_count_at_its_end() {
        let (mut harness, guids) = harness();
        let kind = WatcherTriggerType::RogueKillMonsterNum;
        let each_kill = watch(&mut harness, 1, kind, &["0", "1"]);
        let run_count = watch(&mut harness, 2, kind, &["1", "0"]);
        let other_stage = watch(&mut harness, 3, kind, &["3", "1"]);
        let kills = |harness: &mut Harness, count| {
            let player = harness.player;
            for _ in 0..count {
                monster_died(&mut harness.world, player, 1);
            }
        };

        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        let run = enter(&mut harness, &first);

        kills(&mut harness, 3);

        let run = won_level(&mut harness, &run);

        assert_eq!([each_kill, run_count].map(|id| cur(&harness, id)), [3, 0]);
        kills(&mut harness, 1);
        settle(&mut harness, &run, LevelEnd::Won);
        kills(&mut harness, 2);

        let moved = [each_kill, run_count, other_stage].map(|id| cur(&harness, id));
        assert_eq!(moved, [4, 4, 0]);
        assert_eq!(stage(&harness, 1).kill_monster_num, 0);
    }

    #[test]
    fn a_lost_run_corrects_the_kill_watcher_to_its_count() {
        let (mut harness, guids) = harness();
        let kind = WatcherTriggerType::RogueKillMonsterNum;
        let run_count = watch(&mut harness, 1, kind, &["1", "0"]);
        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        let run = enter(&mut harness, &first);
        let player = harness.player;
        monster_died(&mut harness.world, player, 1);

        settle(&mut harness, &run, LevelEnd::Lost);

        assert_eq!(cur(&harness, run_count), 1);
    }

    #[test]
    fn a_won_level_leads_to_the_next_and_the_last_one_passes_the_stage() {
        let (mut harness, guids) = harness();
        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        let run = enter(&mut harness, &first);

        let info = settle(&mut harness, &run, LevelEnd::Won);
        assert_eq!(
            (info.stage_id, info.cur_level, info.is_final_level),
            (1, 1, false)
        );
        let between = stage(&harness, 1);
        assert!(between.is_in_combat && between.is_entering_next_level);
        assert_eq!((between.cur_level, between.max_passed_level), (2, 1));

        let player = harness.player;
        let second = next_level_start(&mut harness.world, player)
            .unwrap()
            .unwrap();
        assert_eq!(second.dungeon_id, DungeonId(3020));
        let run = enter(&mut harness, &second);
        assert_eq!((run.level, run.onstage.clone()), (2, guids[..1].to_vec()));

        let info = settle(&mut harness, &run, LevelEnd::Won);
        assert_eq!((info.cur_level, info.is_final_level), (2, true));

        let passed = stage(&harness, 1);
        assert!(passed.is_passed && !passed.is_in_combat);
        assert_eq!((passed.max_passed_level, passed.cur_level), (2, 0));
        assert!(passed.onstage_guids.is_empty());

        let detail =
            read_detail::<RoguelikeDetailBin>(&harness.world, player, ActivityId(ROGUELIKE));
        assert!(detail.unwrap().runes.contains(&UNLOCKED_RUNE));
        assert_eq!(next_level_start(&mut harness.world, player), Ok(None));
    }

    #[test]
    fn a_lost_level_ends_the_run_and_a_left_one_keeps_it_to_resume() {
        let (mut harness, guids) = harness();
        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        let run = enter(&mut harness, &first);

        let left = settle(&mut harness, &run, LevelEnd::Left);
        assert!(!left.is_final_level);
        let kept = stage(&harness, 1);
        assert!(kept.is_in_combat && kept.has_temp_leaved);

        settle(&mut harness, &run, LevelEnd::Lost);
        let lost = stage(&harness, 1);
        assert!(!lost.is_in_combat && !lost.is_passed);
        assert_eq!(lost.max_passed_level, 0);
        assert!(start(&mut harness, 1, &guids[..1]).is_ok());
    }

    #[test]
    fn starting_the_left_stage_resumes_its_level_and_keeps_the_runs_records() {
        let (mut harness, guids) = harness();
        let player = harness.player;
        equip_runes(&mut harness.world, player, &[101]).unwrap();

        let first = start(&mut harness, 1, &guids[..2]).unwrap();
        let run = enter(&mut harness, &first);

        trigger_rune(&mut harness.world, player, 101).unwrap();
        settle(&mut harness, &run, LevelEnd::Left);

        let resumed = start(&mut harness, 1, &guids[2..3]).unwrap();
        let run = enter(&mut harness, &resumed);

        assert_eq!(resumed.dungeon_id, DungeonId(3017));
        assert_eq!((run.level, run.onstage.clone()), (1, guids[..2].to_vec()));
        assert_eq!(rune_left(&harness.world, player, 101), 1);

        let kept = stage(&harness, 1);
        assert!(kept.is_in_combat && !kept.has_temp_leaved);

        settle(&mut harness, &run, LevelEnd::Won);
        let between = start(&mut harness, 1, &guids[..1]).unwrap();
        assert_eq!(between.dungeon_id, DungeonId(3020));
        let run = enter(&mut harness, &between);
        assert_eq!((run.level, run.onstage), (2, guids[..2].to_vec()));
    }

    #[test]
    fn a_player_inside_a_level_cannot_resume_its_stage() {
        let (mut harness, guids) = harness();
        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        enter(&mut harness, &first);

        let player = harness.player;
        harness.world.entity_mut(player).insert(InRoguelikeLevel);

        assert_eq!(start(&mut harness, 1, &guids[..1]), Err(Retcode::FAIL));
    }

    fn give_up_stage(harness: &mut Harness, stage_id: u32) -> Result<GiveUp, Retcode> {
        let player = harness.player;
        give_up(&mut harness.world, player, stage_id)
    }

    fn cache_coins(harness: &mut Harness, coin_b: u32, coin_c: u32) {
        let (player, activity) = (harness.player, ActivityId(ROGUELIKE));
        let mut detail = read_detail::<RoguelikeDetailBin>(&harness.world, player, activity);
        let detail = detail.get_or_insert_default();
        let stage = stage_bin(detail, 1);
        stage.cached_coin_b_num = coin_b;
        stage.cached_coin_c_num = coin_c;
        write_detail(&mut harness.world, player, activity, detail);
    }

    fn held_coins(harness: &Harness) -> (u32, u32) {
        let activity = ActivityId(ROGUELIKE);
        let detail = read_detail::<RoguelikeDetailBin>(&harness.world, harness.player, activity);
        let detail = detail.unwrap_or_default();

        (detail.coin_b, detail.coin_c)
    }

    fn earn_coin_c(harness: &mut Harness, team: &[Guid], coin_c: u32) {
        let first = start(harness, 1, team).unwrap();
        let run = enter(harness, &first);
        cache_coins(harness, 0, coin_c);
        settle(harness, &run, LevelEnd::Left);
        give_up_stage(harness, 1).unwrap();
    }

    fn pick_card(harness: &mut Harness) -> Retcode {
        let (player, activity) = (harness.player, ActivityId(ROGUELIKE));
        let picked = select_avatar_card(&mut harness.world, player, activity, FIVE_GEMS.0);
        harness.settle();

        picked
    }

    #[test]
    fn a_pick_priced_in_coin_c_pays_from_the_coin_c_runs_earned() {
        let (mut harness, guids) = harness();
        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        let record = activities.records.get_mut(&ActivityId(ROGUELIKE)).unwrap();
        record
            .conds
            .insert(ActivityCondId(PICK_COND), CondState::Met);
        earn_coin_c(&mut harness, &guids[..1], 40);

        let short = pick_card(&mut harness);

        earn_coin_c(&mut harness, &guids[..1], 60);

        let picked = pick_card(&mut harness);

        assert_eq!(short, Retcode::ITEM_COUNT_NOT_ENOUGH);
        assert_eq!(picked, Retcode::SUCC);
        assert_eq!(held_coins(&harness).1, 40);
        assert_eq!(harness.count(GEM), 5);
    }

    #[test]
    fn a_grant_of_coin_c_adds_to_the_open_roguelike_and_notifies_its_coins() {
        let (mut harness, _) = harness();
        let player = harness.player;
        let reason = ActionReasonType::QUEST_REWARD.into();
        let coins = [ItemCount { item: COIN_C, count: 30 }];
        let checked = item::check_grant(&mut harness.world, player, &coins, reason);

        harness.sent();

        item::grant(&mut harness.world, player, &coins, reason);

        let notified = harness.sent_of::<ActivityCoinInfoNotify>();

        assert_eq!(checked, Ok(()));
        assert_eq!(held_coins(&harness).1, 30);
        assert_eq!(harness.count(COIN_C), 30);
        assert_eq!(
            item::room_for(&harness.world, player, COIN_C),
            u32::MAX - 30
        );
        assert_eq!(notified.len(), 1);
        assert_eq!(notified[0].activity_coin_map.get(&COIN_C.0), Some(&30));
    }

    #[test]
    fn coin_c_is_refused_closed_while_no_roguelike_is_open() {
        let mut harness = Harness::new();
        let player = harness.player;
        let reason = ActionReasonType::QUEST_REWARD.into();
        let coins = [ItemCount { item: COIN_C, count: 30 }];

        let checked = item::check_grant(&mut harness.world, player, &coins, reason);
        let spend = check_coin(&harness.world, player, RoguelikeCoin::C, 1);

        assert_eq!(
            checked.map_err(|code| code.0),
            Err(Retcode::ACTIVITY_CLOSE.0)
        );
        assert_eq!(spend, Err(Retcode::ACTIVITY_CLOSE));
        assert_eq!(item::room_for(&harness.world, player, COIN_C), 0);
        assert_eq!(harness.count(COIN_C), 0);
    }

    fn coin_counts(harness: &Harness) -> (u32, u32) {
        (harness.count(COIN_A), harness.count(COIN_B))
    }

    #[test]
    fn grants_of_coins_a_and_b_add_to_the_open_roguelike_and_notify_its_coins() {
        let (mut harness, _) = harness();
        let player = harness.player;
        let reason = ActionReasonType::QUEST_REWARD.into();
        let coins = [
            ItemCount { item: COIN_A, count: 30 },
            ItemCount { item: COIN_B, count: 40 },
        ];
        let checked = item::check_grant(&mut harness.world, player, &coins, reason);

        harness.sent();

        item::grant(&mut harness.world, player, &coins, reason);

        let activity = ActivityId(ROGUELIKE);
        let detail = read_detail::<RoguelikeDetailBin>(&harness.world, player, activity);
        let detail = detail.unwrap_or_default();
        let notified = harness.sent_of::<ActivityCoinInfoNotify>();
        let last = &notified[notified.len() - 1].activity_coin_map;

        assert_eq!(checked, Ok(()));
        assert_eq!((detail.coin_a, detail.coin_b), (30, 40));
        assert_eq!(coin_counts(&harness), (30, 40));
        assert_eq!(
            item::room_for(&harness.world, player, COIN_B),
            u32::MAX - 40
        );
        assert_eq!(notified.len(), 2);
        assert_eq!(
            (last.get(&COIN_A.0), last.get(&COIN_B.0)),
            (Some(&30), Some(&40))
        );
    }

    #[test]
    fn coins_a_and_b_are_checked_short_and_paid_from_the_open_roguelike() {
        let (mut harness, _) = harness();
        let player = harness.player;
        let reason = ActionReasonType::QUEST_REWARD;
        let line = |item, count| ItemCount { item, count };
        item::grant(
            &mut harness.world,
            player,
            &[line(COIN_A, 30), line(COIN_B, 40)],
            reason.into(),
        );

        let short = |harness: &Harness, item, count| {
            let cost = Cost(vec![line(item, count)]);
            let checked = item::check_cost(&harness.world, harness.player, &cost, reason);

            checked.map(|_| ()).map_err(|code| code.0)
        };

        let short_a = short(&harness, COIN_A, 35);
        let enough_b = short(&harness, COIN_B, 35);
        let short_b = short(&harness, COIN_B, 41);
        let cost = Cost(vec![line(COIN_A, 10), line(COIN_B, 15)]);
        let token = item::check_cost(&harness.world, player, &cost, reason).unwrap();

        harness.sent();

        item::pay(&mut harness.world, token);

        assert_eq!(short_a, Err(Retcode::ROGUELIKE_COIN_A_NOT_ENOUGH.0));
        assert_eq!(enough_b, Ok(()));
        assert_eq!(short_b, Err(Retcode::ROGUELIKE_COIN_B_NOT_ENOUGH.0));
        assert_eq!(coin_counts(&harness), (20, 25));
        assert_eq!(harness.sent_of::<ActivityCoinInfoNotify>().len(), 2);
    }

    #[test]
    fn coins_a_and_b_are_refused_closed_while_no_roguelike_is_open() {
        let mut harness = Harness::new();
        let player = harness.player;
        let reason = ActionReasonType::QUEST_REWARD;
        let closed = Err(Retcode::ACTIVITY_CLOSE.0);
        for (item, coin) in [(COIN_A, RoguelikeCoin::A), (COIN_B, RoguelikeCoin::B)] {
            let coins = vec![ItemCount { item, count: 30 }];
            let checked = item::check_grant(&mut harness.world, player, &coins, reason.into());
            let cost = Cost(coins.clone());
            let spend = item::check_cost(&harness.world, player, &cost, reason).map(|_| ());

            let report = item::grant(&mut harness.world, player, &coins, reason.into());

            assert_eq!(checked.map_err(|code| code.0), closed);
            assert_eq!(spend.map_err(|code| code.0), closed);
            assert_eq!(
                check_coin(&harness.world, player, coin, 1),
                Err(Retcode::ACTIVITY_CLOSE)
            );
            assert_eq!(report.lost, coins);
            assert_eq!(item::room_for(&harness.world, player, item), 0);
            assert_eq!(harness.count(item), 0);
        }
    }

    #[test]
    fn giving_up_a_left_run_ends_it_and_flushes_its_coins() {
        let (mut harness, guids) = harness();
        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        let run = enter(&mut harness, &first);
        cache_coins(&mut harness, 30, 150);
        settle(&mut harness, &run, LevelEnd::Left);

        let Ok(GiveUp::Ended(info)) = give_up_stage(&mut harness, 1) else {
            panic!("a left run did not end");
        };

        assert_eq!((info.stage_id, info.cur_level), (1, 1));
        assert_eq!((info.total_coin_b_num, info.total_coin_c_num), (30, 150));
        assert!(info.is_coin_c_reach_limit && !info.is_final_level);
        assert_eq!(held_coins(&harness), (30, 100));

        let ended = stage(&harness, 1);
        assert!(!ended.is_in_combat && !ended.has_temp_leaved);
        assert_eq!(ended.cur_level, 0);
        assert!(start(&mut harness, 1, &guids[..1]).is_ok());
    }

    #[test]
    fn giving_up_between_two_levels_ends_the_run_at_the_next_level() {
        let (mut harness, guids) = harness();
        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        let run = enter(&mut harness, &first);
        settle(&mut harness, &run, LevelEnd::Won);

        let ended = give_up_stage(&mut harness, 1);

        let Ok(GiveUp::Ended(info)) = ended else {
            panic!("the run between two levels did not end");
        };

        assert_eq!(info.cur_level, 2);
        assert!(!stage(&harness, 1).is_in_combat);
        assert_eq!(stage(&harness, 1).max_passed_level, 1);
    }

    #[test]
    fn giving_up_inside_a_level_leaves_the_run_to_its_failed_settle() {
        let (mut harness, guids) = harness();
        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        enter(&mut harness, &first);
        let player = harness.player;
        harness.world.entity_mut(player).insert(InRoguelikeLevel);

        assert_eq!(give_up_stage(&mut harness, 3), Ok(GiveUp::SettleLevel));
        assert!(stage(&harness, 1).is_in_combat);
    }

    #[test]
    fn giving_up_needs_the_activity_and_a_run_of_the_stage() {
        let (mut harness, _) = harness();
        assert_eq!(give_up_stage(&mut harness, 1), Err(Retcode::FAIL));
        assert_eq!(give_up_stage(&mut harness, 9), Err(Retcode::FAIL));

        let mut closed = Harness::new();
        assert_eq!(give_up_stage(&mut closed, 1), Err(Retcode::ACTIVITY_CLOSE));
    }

    fn resume_one(harness: &mut Harness) -> Result<DungeonStart, Retcode> {
        let player = harness.player;
        resume_stage(&mut harness.world, player, 1)
    }

    #[test]
    fn resuming_picks_the_left_level_or_the_next_one_of_the_run() {
        let (mut harness, guids) = harness();
        assert_eq!(resume_one(&mut harness), Err(Retcode::FAIL));
        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        let run = enter(&mut harness, &first);
        settle(&mut harness, &run, LevelEnd::Left);

        let left = resume_one(&mut harness).unwrap();
        assert_eq!(left.dungeon_id, DungeonId(3017));

        let run = enter(&mut harness, &left);
        settle(&mut harness, &run, LevelEnd::Won);

        let next = resume_one(&mut harness).unwrap();
        assert_eq!(next.dungeon_id, DungeonId(3020));

        let ActivityDungeon::Roguelike(run) = next.context else {
            panic!("not a roguelike start");
        };

        assert_eq!((run.level, run.onstage), (2, guids[..1].to_vec()));
    }

    #[test]
    fn resuming_is_refused_inside_a_level_and_after_the_content_closed() {
        let (mut harness, guids) = harness();
        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        enter(&mut harness, &first);

        let player = harness.player;
        harness.world.entity_mut(player).insert(InRoguelikeLevel);
        assert_eq!(resume_one(&mut harness), Err(Retcode::FAIL));

        harness
            .world
            .entity_mut(player)
            .remove::<InRoguelikeLevel>();

        let (activity, mut detail) = roguelike_detail(&harness.world, player).unwrap();
        detail.is_content_closed = true;
        write_detail(&mut harness.world, player, activity, &detail);

        let closed = resume_one(&mut harness);
        assert_eq!(closed, Err(Retcode::ROGUELIKE_ACTIVITY_CONTENT_CLOSED));
    }

    #[test]
    fn a_stage_no_longer_open_cannot_resume() {
        let (mut harness, guids) = harness();
        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        let run = enter(&mut harness, &first);
        settle(&mut harness, &run, LevelEnd::Left);

        let player = harness.player;
        let (activity, mut detail) = roguelike_detail(&harness.world, player).unwrap();
        detail.open_stages.retain(|&stage_id| stage_id != 1);
        write_detail(&mut harness.world, player, activity, &detail);

        assert_eq!(resume_one(&mut harness), Err(Retcode::FAIL));
    }

    #[test]
    fn a_triggered_rune_loses_a_use_until_none_is_left() {
        let (mut harness, guids) = harness();
        let player = harness.player;
        assert_eq!(
            trigger_rune(&mut harness.world, player, 101),
            Err(Retcode::FAIL)
        );
        equip_runes(&mut harness.world, player, &[101]).unwrap();

        let first = start(&mut harness, 1, &guids[..1]).unwrap();
        enter(&mut harness, &first);

        assert_eq!(trigger_rune(&mut harness.world, player, 101), Ok(1));
        assert_eq!(trigger_rune(&mut harness.world, player, 101), Ok(0));

        let spent = trigger_rune(&mut harness.world, player, 101);
        assert_eq!(spent, Err(Retcode::ROGUELIKE_RUNE_COUNT_NOT_ENOUGH));
        assert_eq!(
            trigger_rune(&mut harness.world, player, 102),
            Err(Retcode::FAIL)
        );
        assert_eq!(rune_left(&harness.world, player, 101), 0);
        assert_eq!(rune_left(&harness.world, player, 102), 0);
    }
}
