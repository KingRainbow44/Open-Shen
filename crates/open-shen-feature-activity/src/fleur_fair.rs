//! Official `FleurFairActivity`: the dungeon unlock, its sections, the minigames and the detail.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{self, ActionReason, AppliedVirtual};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig, WatcherId, WatcherKind};
use open_shen_proto::game::ActionReasonType;
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::fleur_fair_minigame_info::Detail as MinigameDetail;
use open_shen_proto::game::{
    BalloonSettleInfo, FallSettleInfo, FleurFairActivityDetailInfo, FleurFairBalloonInfo,
    FleurFairBalloonSettleInfo, FleurFairBalloonSettleNotify, FleurFairChapterInfo,
    FleurFairDungeonSectionInfo, FleurFairFallInfo, FleurFairFallSettleInfo,
    FleurFairFallSettleNotify, FleurFairMinigameInfo, FleurFairMusicGameInfo,
    FleurFairMusicGameSettleReq, FleurFairMusicGameSettleRsp, FleurFairMusicRecord,
};
use open_shen_resources::{
    FleurFairChapterRow, FleurFairDungeonRow, FleurFairMiniGameRow, MusicGameBasicRow,
    MusicInfoRow, NewActivityType, Table, TypeName, WatcherTriggerType, reward,
};
use open_shen_types::{ConfigId, DungeonId, GroupId, Retcode, RewardId, Uid};
use tracing::debug;

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{FleurFairDetailBin, FleurFairMusicBin, FleurFairMusicRecordBin};
use crate::record::{Activities, read_detail, write_detail};
use crate::score::reward_item_limit;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_login,
    on_watcher_finished,
    detail,
    coins,
    listed_watchers: open_section_watchers,
    ..ActivityKind::base(NewActivityType::FleurFair)
};

/// The dungeon watcher kinds whose finish official counts as a dungeon mission.
const DUNGEON_MISSIONS: [WatcherTriggerType; 4] = [
    WatcherTriggerType::FleurFairDungeonFinishInLimitTime,
    WatcherTriggerType::FleurFairDungeonFinishKeepEnergy,
    WatcherTriggerType::FleurFairDungeonFinishWithGroupVariable,
    WatcherTriggerType::FleurFairDungeonFinishWithBuffNum,
];

const BALLOON: &str = "FLEUR_FAIR_MINI_GAME_BALLOON";
const FALL: &str = "FLEUR_FAIR_MINI_GAME_FALL";
const MUSIC: &str = "FLEUR_FAIR_MINI_GAME_MUSIC";

/// A fleur fair exec official's `execAction` override runs; the content close is the base's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FleurFairExec {
    UnlockDungeon,
    OpenSection(u32),
    OpenMinigame(u32),
}

/// The gallery minigames whose settle keeps a best score.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScoredMinigame {
    Balloon,
    Fall,
}

impl ScoredMinigame {
    const fn type_name(self) -> &'static str {
        match self {
            Self::Balloon => BALLOON,
            Self::Fall => FALL,
        }
    }
}

/// Official `GalleryBalloonSettleEvent` and `GalleryFallSettleEvent`, raised on the owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MinigameSettle {
    pub minigame: ScoredMinigame,
    pub gallery_id: u32,
    /// Official `is_single`; only a single player run can set the owner's best.
    pub single: bool,
    /// Every gallery player's final score.
    pub scores: BTreeMap<Uid, u32>,
}

/// Official `FleurFairDungeonFinishEvent`, as the four section watcher kinds read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DungeonFinish {
    pub success: bool,
    pub gallery_cost_s: u32,
    pub boss_cost_s: u32,
    pub min_energy: u32,
    pub gallery_ids: Vec<u32>,
    /// The play's uid values of the player, the scripts' `watcher_*` counters among them.
    pub uid_values: BTreeMap<String, i32>,
    pub buff_num: u32,
}

/// Official `FleurFairDungeonFinishEvent` on the player: its four section watcher kinds.
pub fn dungeon_finished(world: &mut World, player: Entity, finish: &DungeonFinish) {
    if !finish.success {
        return;
    }

    let kind = WatcherTriggerType::FleurFairDungeonFinishInLimitTime;
    watcher::report_with(world, player, kind, finish, in_limit_time_step);
    let kind = WatcherTriggerType::FleurFairDungeonFinishKeepEnergy;
    watcher::report_with(world, player, kind, finish, keep_energy_step);
    let kind = WatcherTriggerType::FleurFairDungeonFinishWithGroupVariable;
    watcher::report_with(world, player, kind, finish, group_variable_step);
    let kind = WatcherTriggerType::FleurFairDungeonFinishWithBuffNum;
    watcher::report_with(world, player, kind, finish, buff_num_step);
}

/// Official `FleurFairDungeonFinishInLimitTimeWatcher`: type 1 both stages, 2 the boss alone.
fn in_limit_time_step(config: &WatcherConfig, finish: &DungeonFinish) -> Option<Step> {
    let limit_s = config.param(1)?;
    let cost_s = match config.param(0)? {
        1 => finish.gallery_cost_s.saturating_add(finish.boss_cost_s),
        2 => finish.boss_cost_s,
        _ => return None,
    };

    (cost_s <= limit_s).then_some(Step::Add(1))
}

/// Official `FleurFairDungeonFinishKeepEnergyWatcher`: the least energy held, at least `param[0]`.
fn keep_energy_step(config: &WatcherConfig, finish: &DungeonFinish) -> Option<Step> {
    (finish.min_energy >= config.param(0)?).then_some(Step::Add(1))
}

/// Official `FleurFairDungeonFinishWithBuffNumWatcher`.
fn buff_num_step(config: &WatcherConfig, finish: &DungeonFinish) -> Option<Step> {
    (finish.buff_num >= config.param(0)?).then_some(Step::Add(1))
}

/// Official `FleurFairDungeonFinishWithGroupVariableWatcher`: `name:gallery`, target, ordering.
fn group_variable_step(config: &WatcherConfig, finish: &DungeonFinish) -> Option<Step> {
    let (name, gallery) = match config.params[0].rsplit_once(':') {
        Some((name, gallery)) => (name, gallery.trim().parse::<u32>().ok()?),
        None => (&*config.params[0], 0),
    };
    if gallery != 0 && !finish.gallery_ids.contains(&gallery) {
        return None;
    }
    let target: i32 = config.params[1].trim().parse().ok()?;
    let value = finish.uid_values.get(name).copied().unwrap_or(0);

    let meets = match config.param(2)? {
        0 => value < target,
        1 => value == target,
        2 => value > target,
        3 => value <= target,
        4 => value >= target,
        _ => false,
    };
    meets.then_some(Step::Add(1))
}

/// Official `onDungeonSettle`'s win: the section's success reward, with the fleur fair open.
pub fn dungeon_won(world: &mut World, player: Entity, reward_id: RewardId) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::FleurFair) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let items = match reward::items(&data, reward_id) {
        Ok(items) => items,
        Err(error) => return debug!("fleur fair success reward {reward_id:?}: {error}"),
    };

    let item_limit = reward_item_limit(&data, activity);
    let reason = ActionReason::limited(ActionReasonType::FLEUR_FAIR_DUNGEON_REWARD, item_limit);
    if let Err(code) = item::check_grant(world, player, &items, reason) {
        return debug!("fleur fair success reward {reward_id:?} refused: {code:?}");
    }
    if item::check_and_record_reward(world, player, reward_id, item_limit) {
        item::grant(world, player, &items, reason);
    }
}

/// Official `addVirtualItem`'s item 119: tokens obtained while a fleur fair is open.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemsObtained { items, .. } = &event.kind else {
        return;
    };
    let token = AppliedVirtual::FleurFairToken.item_id();
    let count = items
        .iter()
        .filter(|item| item.item_id == token)
        .fold(0, |sum: u32, item| sum.saturating_add(item.count));
    if count > 0 {
        add_tokens(world, event.player, count);
    }
}

/// Official `addToken`, after `addVirtualItem` cuts the count to what the latest section allows.
fn add_tokens(world: &mut World, player: Entity, count: u32) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::FleurFair) else {
        return debug!("{count} fleur fair tokens lost: no fleur fair is open");
    };
    let Some(mut saved) = read_detail::<FleurFairDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let latest = saved.open_sections.last().copied().unwrap_or(0);
    let row = section_row(&data.activity().fleur_fair_dungeons, activity, latest);
    let limit = row.map_or(0, |row| row.obtain_coin_limit);
    let added = count.min(limit.saturating_sub(saved.obtained_token));
    if added == 0 {
        return debug!("{count} fleur fair tokens lost: section {latest} reached its limit");
    }

    saved.token = saved.token.saturating_add(added);
    saved.obtained_token = saved.obtained_token.saturating_add(added);
    write_detail(world, player, activity, &saved);
    send_info(world, player, activity);
}

/// Official `fillActivityCoinInfo`'s token; the credit, item 118, is not built.
fn coins(world: &World, player: Entity, activity: ActivityId) -> BTreeMap<u32, u32> {
    let saved = read_detail::<FleurFairDetailBin>(world, player, activity);
    let tokens = saved.map_or(0, |saved| saved.token);

    BTreeMap::from([(AppliedVirtual::FleurFairToken.item_id().0, tokens)])
}

/// Official `unlockDungeon`, `openDungeonSection` and `openMinigame`, each resending the info.
pub(crate) fn run_exec(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    exec: FleurFairExec,
) {
    let Some(mut saved) = read_detail::<FleurFairDetailBin>(world, player, activity) else {
        return debug!("fleur fair {activity:?}: no record for {exec:?}");
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();

    match exec {
        FleurFairExec::UnlockDungeon => saved.dungeon_unlocked = true,
        FleurFairExec::OpenSection(section) => {
            if !saved.dungeon_unlocked {
                debug!("fleur fair {activity:?}: section {section} opens on a locked dungeon");
            }
            if section_row(&tables.fleur_fair_dungeons, activity, section).is_none() {
                return debug!("fleur fair {activity:?}: section {section} has no dungeon row");
            }
            insert_sorted(&mut saved.open_sections, section);
            write_detail(world, player, activity, &saved);
            let row = section_row(&tables.fleur_fair_dungeons, activity, section);
            for &id in row.map_or(&[][..], |row| &row.watcher_id_list) {
                add_section_watcher(world, player, activity, id);
            }
        }
        FleurFairExec::OpenMinigame(minigame) => {
            let Some(row) = tables.fleur_fair_minigames.get(minigame) else {
                return debug!("fleur fair {activity:?}: minigame {minigame} has no row");
            };
            insert_sorted(&mut saved.open_minigames, minigame);
            if row.mini_game_type == MUSIC {
                open_music(&mut saved, row, &tables.music_infos);
            }
        }
    }

    write_detail(world, player, activity, &saved);
    send_info(world, player, activity);
}

/// Official `FleurFairMusic::onGameOpen`: every level of its music, the first one unlocked.
fn open_music(
    saved: &mut FleurFairDetailBin,
    row: &FleurFairMiniGameRow,
    infos: &Table<MusicInfoRow>,
) {
    let levels = infos
        .get(row.config_id)
        .map_or(&[][..], |info| &info.level_id);
    let Some(&first) = levels.first() else {
        return debug!(
            "fleur fair music minigame {}: music {} has no levels",
            row.id, row.config_id
        );
    };

    let record = |level: u32| FleurFairMusicRecordBin {
        is_unlock: level == first,
        ..FleurFairMusicRecordBin::default()
    };
    let records = levels.iter().map(|&level| (level, record(level))).collect();
    let music = FleurFairMusicBin {
        records,
        ..FleurFairMusicBin::default()
    };
    saved.musics.insert(row.id, music);
}

/// What a music minigame settle reports to its client and watchers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct MusicSettle {
    music_basic_id: u32,
    score: u32,
    combo: u32,
}

/// The settle reply's two flags, which official sends whatever the retcode.
#[derive(Clone, Copy, Debug, Default)]
struct MusicOutcome {
    is_unlock_next_level: bool,
    is_new_record: bool,
}

/// Official `onFleurFairMusicGameSettleReq` and `onMusicGameSettle`.
pub(crate) fn on_music_game_settle(
    world: &mut World,
    ctx: &HandlerCtx,
    req: FleurFairMusicGameSettleReq,
) -> FleurFairMusicGameSettleRsp {
    let Some((activity, _)) = opening_of_type(world, ctx.player, NewActivityType::FleurFair) else {
        return FleurFairMusicGameSettleRsp {
            retcode: Retcode::ACTIVITY_CLOSE.0,
            ..FleurFairMusicGameSettleRsp::default()
        };
    };

    let settle = MusicSettle {
        music_basic_id: req.music_basic_id,
        score: req.score,
        combo: req.combo,
    };
    let mut outcome = MusicOutcome::default();
    let settled = music_game_settled(world, ctx.player, activity, settle, &mut outcome);
    if let Err(retcode) = settled {
        debug!("{} cannot settle {settle:?}: {retcode:?}", ctx.uid);
    }

    FleurFairMusicGameSettleRsp {
        music_basic_id: req.music_basic_id,
        retcode: settled.err().unwrap_or(Retcode::SUCC).0,
        is_new_record: outcome.is_new_record,
        is_unlock_next_level: outcome.is_unlock_next_level,
        ..FleurFairMusicGameSettleRsp::default()
    }
}

fn music_game_settled(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    settle: MusicSettle,
    outcome: &mut MusicOutcome,
) -> Result<(), Retcode> {
    let records = world.get::<Activities>(player);
    let record = records.and_then(|records| records.get(activity));
    if record.is_none_or(|record| record.content_closed) {
        return Err(Retcode::ACTIVITY_CLOSE);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let basic = tables.music_game_basics.get(settle.music_basic_id);
    let basic = basic.ok_or(Retcode::FAIL)?;
    let info = tables
        .music_infos
        .get(basic.music_id)
        .ok_or(Retcode::FAIL)?;
    let minigame = tables
        .fleur_fair_minigames
        .iter()
        .find(|row| row.mini_game_type == MUSIC && row.config_id == basic.music_id)
        .ok_or(Retcode::FAIL)?;
    let mut saved = read_detail::<FleurFairDetailBin>(world, player, activity).unwrap_or_default();
    if !saved.open_minigames.contains(&minigame.id) {
        return Err(Retcode::FLEUR_FAIR_MINIGAME_NOT_OPEN);
    }

    let music = saved.musics.entry(minigame.id).or_default();
    let kept = keep_music_record(music, basic, info, settle, outcome);
    write_detail(world, player, activity, &saved);
    kept?;

    let kind = WatcherTriggerType::FleurFairMusicGameReachScore;
    watcher::report_with(world, player, kind, &settle, music_score_step);
    send_info(world, player, activity);
    Ok(())
}

/// The record changes before official's later refusals, so a refused settle still keeps them.
fn keep_music_record(
    music: &mut FleurFairMusicBin,
    basic: &MusicGameBasicRow,
    info: &MusicInfoRow,
    settle: MusicSettle,
    outcome: &mut MusicOutcome,
) -> Result<(), Retcode> {
    let record = music.records.get_mut(&settle.music_basic_id);
    let record = record.ok_or(Retcode::FAIL)?;
    if !record.is_unlock {
        return Err(Retcode::FLEUR_FAIR_MUSIC_GAME_DIFFICULTY_NOT_UNLOCK);
    }
    if record.max_score < settle.score {
        outcome.is_new_record = true;
        record.max_score = settle.score;
    }
    // Official takes the larger of the best score and the combo, not of the two combos.
    record.max_combo = record.max_score.max(settle.combo);

    let first_score_level = basic.score_level_list.first().ok_or(Retcode::FAIL)?;
    if *first_score_level > settle.score {
        return Ok(());
    }
    // `musicLevel` counts from 1, so it indexes the next level; the last one reaches the 0 pad.
    let Some(next) = info.level_id.get(basic.music_level as usize) else {
        return Ok(());
    };
    let next = music.records.get_mut(next).ok_or(Retcode::FAIL)?;
    if !next.is_unlock {
        next.is_unlock = true;
        outcome.is_unlock_next_level = true;
    }

    Ok(())
}

/// Official `FleurFairMusicGameReachScoreWatcher`: `param[0]` the level, `param[1]` its score.
fn music_score_step(config: &WatcherConfig, settle: &MusicSettle) -> Option<Step> {
    let level = config.param(0) == Some(settle.music_basic_id);
    let reached = config.param(1).is_some_and(|score| settle.score >= score);
    (level && reached).then_some(Step::Add(1))
}

/// Official `onFleurFairReplayMiniGameReq` up to the jump: an open balloon or fall's revive point.
pub fn replay_point(
    world: &World,
    player: Entity,
    minigame_id: u32,
) -> Result<(GroupId, ConfigId), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::FleurFair);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = &world.resource::<GameData>().0;
    let row = data.activity().fleur_fair_minigames.get(minigame_id);
    let row = row.ok_or(Retcode::FAIL)?;
    if row.mini_game_type != BALLOON && row.mini_game_type != FALL {
        return Err(Retcode::FAIL);
    }
    let records = world.get::<Activities>(player);
    let record = records.and_then(|records| records.get(activity));
    let saved = read_detail::<FleurFairDetailBin>(world, player, activity).unwrap_or_default();
    let open = saved.open_minigames.contains(&minigame_id);
    if !open || record.is_none_or(|record| record.content_closed) {
        return Err(Retcode::FLEUR_FAIR_MINIGAME_NOT_OPEN);
    }

    let gallery = data.dungeon().galleries.get(row.config_id);
    let gallery = gallery.ok_or(Retcode::FAIL)?;
    Ok((
        gallery.revive_point_group_id,
        gallery.revive_point_config_id,
    ))
}

/// Official `getLastestDungeonSectionId` of the player's opening fleur fair; 0 without one.
pub fn latest_dungeon_section(world: &World, player: Entity) -> u32 {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::FleurFair) else {
        return 0;
    };
    let Some(state) = read_detail::<FleurFairDetailBin>(world, player, activity) else {
        return 0;
    };

    state.open_sections.last().copied().unwrap_or(0)
}

/// Official `checkEnterDungeon`: the cond execs' unlock, then the latest open section's dungeon.
pub(crate) fn check_enter_dungeon(
    world: &World,
    player: Entity,
    activity: ActivityId,
    dungeon_id: DungeonId,
) -> Result<(), Retcode> {
    let state = read_detail::<FleurFairDetailBin>(world, player, activity).ok_or(Retcode::FAIL)?;
    if !state.dungeon_unlocked {
        return Err(Retcode::FLEUR_FAIR_DUNGEON_LOCKED);
    }

    let latest = state.open_sections.last().copied().unwrap_or(0);
    let sections = &world
        .resource::<GameData>()
        .0
        .activity()
        .fleur_fair_dungeons;
    let row = section_row(sections, activity, latest).ok_or(Retcode::FAIL)?;
    if row.dungeon_id != dungeon_id {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// Official `onGalleryBalloonSettleEvent` and `onGalleryFallSettleEvent`, co-op runs included.
pub fn minigame_settled(world: &mut World, player: Entity, settle: &MinigameSettle) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::FleurFair) else {
        return;
    };
    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
    else {
        return;
    };
    let gallery_id = settle.gallery_id;
    if record.content_closed {
        return debug!("fleur fair {activity:?}: content closed, gallery {gallery_id} not kept");
    }
    let begin = record.begin;
    let Some(owner) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let minigames = &data.activity().fleur_fair_minigames;
    let minigame = settle.minigame;
    let row = minigames
        .iter()
        .find(|row| row.mini_game_type == minigame.type_name() && row.config_id == gallery_id);
    let Some(row) = row else {
        return debug!("fleur fair {activity:?}: no {minigame:?} minigame on gallery {gallery_id}");
    };
    let open_time = begin_secs_by_open_day(row.open_day, begin, *world.resource::<DailyRules>());
    let now_secs = world.resource::<WallClock>().now().0 / 1000;
    if now_secs < u64::from(open_time) {
        return debug!(
            "fleur fair {activity:?}: minigame {} is not open yet",
            row.id
        );
    }

    let new_record = settle.single && keep_best(world, player, activity, row.id, settle, owner);
    let is_new_record = |uid: Uid| new_record && uid == owner;
    let players = world.resource::<PlayerIndex>();
    let in_world = settle.scores.keys().copied();
    let in_world: Vec<Uid> = in_world.filter(|uid| players.get(*uid).is_some()).collect();
    let recipients = Recipient::Players(in_world);
    match minigame {
        ScoredMinigame::Balloon => {
            let notify = balloon_settle_notify(row.id, &settle.scores, is_new_record);
            send(world, recipients, notify);
        }
        ScoredMinigame::Fall => {
            let notify = fall_settle_notify(row.id, &settle.scores, is_new_record);
            send(world, recipients, notify);
        }
    }

    send_info(world, player, activity);
}

/// The owner's score kept when it beats the minigame's best; true when it did.
fn keep_best(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    minigame_id: u32,
    settle: &MinigameSettle,
    owner: Uid,
) -> bool {
    let Some(&score) = settle.scores.get(&owner) else {
        return false;
    };
    let mut saved = read_detail::<FleurFairDetailBin>(world, player, activity).unwrap_or_default();
    let best = saved.best_scores.entry(minigame_id).or_default();
    if score <= *best {
        return false;
    }

    *best = score;
    write_detail(world, player, activity, &saved);

    true
}

fn balloon_settle_notify(
    minigame_id: u32,
    scores: &BTreeMap<Uid, u32>,
    is_new_record: impl Fn(Uid) -> bool,
) -> FleurFairBalloonSettleNotify {
    let info = |(&uid, &final_score): (&Uid, &u32)| {
        let settle_info = BalloonSettleInfo {
            uid: uid.0,
            final_score,
            ..BalloonSettleInfo::default()
        };
        let info = FleurFairBalloonSettleInfo {
            settle_info: Some(settle_info),
            is_new_record: is_new_record(uid),
            ..FleurFairBalloonSettleInfo::default()
        };
        (uid.0, info)
    };

    FleurFairBalloonSettleNotify {
        settle_info_map: scores.iter().map(info).collect(),
        minigame_id,
        ..FleurFairBalloonSettleNotify::default()
    }
}

fn fall_settle_notify(
    minigame_id: u32,
    scores: &BTreeMap<Uid, u32>,
    is_new_record: impl Fn(Uid) -> bool,
) -> FleurFairFallSettleNotify {
    let info = |(&uid, &final_score): (&Uid, &u32)| {
        let settle_info = FallSettleInfo {
            uid: uid.0,
            final_score,
            ..FallSettleInfo::default()
        };
        let info = FleurFairFallSettleInfo {
            settle_info: Some(settle_info),
            is_new_record: is_new_record(uid),
            ..FleurFairFallSettleInfo::default()
        };
        (uid.0, info)
    };

    FleurFairFallSettleNotify {
        settle_info_map: scores.iter().map(info).collect(),
        minigame_id,
        ..FleurFairFallSettleNotify::default()
    }
}

fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    add_open_section_watchers(world, player, activity);
    open_missing_music_records(world, player, activity);
}

/// A save from before the music records gets the ones its minigame's open would have made.
fn open_missing_music_records(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut saved) = read_detail::<FleurFairDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let missing: Vec<&FleurFairMiniGameRow> = saved
        .open_minigames
        .iter()
        .filter(|id| !saved.musics.contains_key(id))
        .filter_map(|&id| tables.fleur_fair_minigames.get(id))
        .filter(|row| row.mini_game_type == MUSIC)
        .collect();
    if missing.is_empty() {
        return;
    }

    for row in missing {
        open_music(&mut saved, row, &tables.music_infos);
    }
    write_detail(world, player, activity, &saved);
}

/// Official keeps them across logins; this crate's watchers load dormant, so login adds them back.
fn add_open_section_watchers(world: &mut World, player: Entity, activity: ActivityId) {
    for id in open_section_watchers(world, player, activity) {
        add_section_watcher(world, player, activity, id);
    }
}

/// Official `addWatcherIdList`: a watcher with no row, finished, taken or held is skipped.
fn add_section_watcher(world: &mut World, player: Entity, activity: ActivityId, id: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().watchers.get(id) else {
        return debug!("fleur fair {activity:?}: section watcher {id} has no row");
    };
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    if record.is_none_or(|record| record.is_watcher_finished(id)) {
        return;
    }

    let config = WatcherConfig::new(&row.trigger_config, row.progress);
    watcher::add(
        world,
        player,
        WatcherId::new(WatcherKind::Activity, id),
        &config,
    );
}

/// Official `fillWatcherProtoList`: each open section's watchers, by section.
fn open_section_watchers(world: &World, player: Entity, activity: ActivityId) -> Vec<u32> {
    let Some(state) = read_detail::<FleurFairDetailBin>(world, player, activity) else {
        return Vec::new();
    };
    let sections = &world
        .resource::<GameData>()
        .0
        .activity()
        .fleur_fair_dungeons;
    let open = state
        .open_sections
        .iter()
        .filter_map(|&section| section_row(sections, activity, section));

    open.flat_map(|row| row.watcher_id_list.iter().copied())
        .collect()
}

/// Official `onWatcherFinish`: a finished dungeon watcher raises `FleurFairDungeonMissionFinish`.
fn on_watcher_finished(world: &mut World, player: Entity, _: ActivityId, watcher_id: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().watchers.get(watcher_id) else {
        return;
    };
    let TypeName::Known(trigger) = row.trigger_config.trigger else {
        return;
    };
    if !DUNGEON_MISSIONS.contains(&trigger) {
        return;
    }

    let kind = WatcherTriggerType::FleurFairDungeonMissionFinish;
    watcher::report_with(world, player, kind, &(), |_, _| Some(Step::Add(1)));
}

fn section_row(
    sections: &Table<FleurFairDungeonRow>,
    activity: ActivityId,
    section: u32,
) -> Option<&FleurFairDungeonRow> {
    sections
        .iter()
        .find(|row| row.activity_id == activity.0 && row.section_id == section)
}

fn insert_sorted(ids: &mut Vec<u32>, id: u32) {
    if let Err(at) = ids.binary_search(&id) {
        ids.insert(at, id);
    }
}

/// Official `toClient`.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let state = read_detail::<FleurFairDetailBin>(world, player, activity)?;
    let rules = *world.resource::<DailyRules>();
    let open_time = |open_day| begin_secs_by_open_day(open_day, record.begin, rules);
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();

    let chapter_info = |chapter: &FleurFairChapterRow| FleurFairChapterInfo {
        chapter_id: chapter.chapter_id,
        open_time: open_time(chapter.open_day),
        ..FleurFairChapterInfo::default()
    };
    let chapter_info_list = tables
        .fleur_fair_chapters
        .iter()
        .map(chapter_info)
        .collect();

    let minigame_info_map = tables
        .fleur_fair_minigames
        .iter()
        .map(|row| (row.id, minigame_info(row, &state, open_time(row.open_day))))
        .collect();

    let section_info = |row: &FleurFairDungeonRow| FleurFairDungeonSectionInfo {
        section_id: row.section_id,
        open_time: open_time(row.open_day),
        is_open: state.open_sections.contains(&row.section_id),
        ..FleurFairDungeonSectionInfo::default()
    };
    let dungeon_section_info_map = tables
        .fleur_fair_dungeons
        .iter()
        .filter(|row| row.activity_id == activity.0)
        .map(|row| (row.section_id, section_info(row)))
        .collect();

    let preview = tables.fleur_fair_previews.get(activity.0);
    let content_close_time = preview.map_or(0, |preview| open_time(preview.activity_stay_time));

    Some(Detail::FleurFairInfo(FleurFairActivityDetailInfo {
        chapter_info_list,
        is_content_closed: record.content_closed,
        content_close_time,
        minigame_info_map,
        dungeon_section_info_map,
        is_dungeon_unlocked: state.dungeon_unlocked,
        obtained_token: state.obtained_token,
        ..FleurFairActivityDetailInfo::default()
    }))
}

/// Official `FleurFairMinigame::toClient` with each type's `toDetailClient`.
fn minigame_info(
    row: &FleurFairMiniGameRow,
    state: &FleurFairDetailBin,
    open_time: u32,
) -> FleurFairMinigameInfo {
    let best_score = state.best_scores.get(&row.id).copied().unwrap_or(0);
    let detail = match row.mini_game_type.as_str() {
        BALLOON => Some(MinigameDetail::BalloonInfo(FleurFairBalloonInfo {
            best_score,
            ..FleurFairBalloonInfo::default()
        })),
        FALL => Some(MinigameDetail::FallInfo(FleurFairFallInfo {
            best_score,
            ..FleurFairFallInfo::default()
        })),
        MUSIC => Some(MinigameDetail::MusicInfo(music_info(
            state.musics.get(&row.id),
        ))),
        _ => None,
    };

    FleurFairMinigameInfo {
        minigame_id: row.id,
        open_time,
        is_open: state.open_minigames.contains(&row.id),
        detail,
        ..FleurFairMinigameInfo::default()
    }
}

/// Official `FleurFairMusic::toDetailClient`.
fn music_info(music: Option<&FleurFairMusicBin>) -> FleurFairMusicGameInfo {
    let records = music.into_iter().flat_map(|music| &music.records);
    let record = |record: &FleurFairMusicRecordBin| FleurFairMusicRecord {
        is_unlock: record.is_unlock,
        max_combo: record.max_combo,
        max_score: record.max_score,
        ..FleurFairMusicRecord::default()
    };

    FleurFairMusicGameInfo {
        music_record_map: records.map(|(&id, saved)| (id, record(saved))).collect(),
        ..FleurFairMusicGameInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::dungeon_context::check_enter_activity_dungeon;
    use crate::index::ActivityIndex;
    use crate::info::activity_info;
    use crate::testing::{
        BEGIN, DAY_MS, FLEUR_FAIR, FLEUR_FAIR_DUNGEON, FLEUR_FAIR_LATE_DUNGEON, FLEUR_FAIR_REVIVE,
        FLEUR_FAIR_TOKENS, FLEUR_LATE_SECTION_WATCHER, FLEUR_SECTION_WATCHER, Harness, NOW, UID,
    };

    const GUEST: Uid = Uid(10_002);
    /// Clear of the fixture's section watcher rows, which login adds.
    const FINISH_WATCHERS: u32 = 1_290_001;

    fn exec(harness: &mut Harness, exec: FleurFairExec) {
        let player = harness.player;
        run_exec(&mut harness.world, player, ActivityId(FLEUR_FAIR), exec);
        harness.settle();
    }

    fn settled_by(harness: &mut Harness, settle: &MinigameSettle) {
        let player = harness.player;
        minigame_settled(&mut harness.world, player, settle);
        harness.settle();
    }

    fn settled(harness: &mut Harness, minigame: ScoredMinigame, gallery_id: u32, score: u32) {
        let settle = MinigameSettle {
            minigame,
            gallery_id,
            single: true,
            scores: [(UID, score)].into(),
        };
        settled_by(harness, &settle);
    }

    fn saved(harness: &Harness) -> FleurFairDetailBin {
        let activity = ActivityId(FLEUR_FAIR);
        read_detail(&harness.world, harness.player, activity).unwrap()
    }

    fn info(harness: &Harness) -> FleurFairActivityDetailInfo {
        let activity = ActivityId(FLEUR_FAIR);
        match detail(&harness.world, harness.player, activity) {
            Some(Detail::FleurFairInfo(info)) => info,
            other => panic!("no fleur fair detail: {other:?}"),
        }
    }

    fn day_secs(day: u32) -> u32 {
        begin_secs_by_open_day(day, BEGIN, DailyRules::default())
    }

    fn listed(harness: &Harness) -> Vec<u32> {
        let activity = ActivityId(FLEUR_FAIR);
        let info = activity_info(&harness.world, harness.player, activity).unwrap();
        let watchers = info.watcher_info_list.iter();
        watchers.map(|watcher| watcher.watcher_id).collect()
    }

    fn holds(harness: &Harness, watcher_id: u32) -> bool {
        let id = WatcherId::new(WatcherKind::Activity, watcher_id);
        watcher::progress(&harness.world, harness.player, id).is_some()
    }

    fn balloon_notifies(harness: &mut Harness) -> Vec<(Recipient, FleurFairBalloonSettleNotify)> {
        let sent = harness.world.resource_mut::<Outbox>().take();
        let notify = |outbound: Outbound| {
            let notify = FleurFairBalloonSettleNotify::try_from(outbound.packet).ok()?;
            Some((outbound.to, notify))
        };
        sent.into_iter().filter_map(notify).collect()
    }

    #[test]
    fn the_packs_day_rows_open_nothing_the_cond_execs_have_not() {
        let mut harness = Harness::open(FLEUR_FAIR);

        harness.advance_to(UnixMillis(NOW.0 + 3 * DAY_MS));
        let entry =
            check_enter_activity_dungeon(&harness.world, harness.player, FLEUR_FAIR_DUNGEON);

        assert_eq!(entry, Err(Retcode::FLEUR_FAIR_DUNGEON_LOCKED));
        assert_eq!(latest_dungeon_section(&harness.world, harness.player), 0);
        let info = info(&harness);
        assert!(!info.is_dungeon_unlocked);
        assert!(
            info.dungeon_section_info_map
                .values()
                .all(|section| !section.is_open)
        );
    }

    #[test]
    fn the_execs_unlock_open_sections_and_minigames_and_resend_the_info() {
        let mut harness = Harness::open(FLEUR_FAIR);
        let before = saved(&harness);

        exec(&mut harness, FleurFairExec::UnlockDungeon);
        exec(&mut harness, FleurFairExec::OpenSection(2));
        exec(&mut harness, FleurFairExec::OpenMinigame(1001));
        let sent = harness.sent_of::<ActivityInfoNotify>().len();
        harness.relog();

        assert_eq!(before, FleurFairDetailBin::default());
        assert_eq!(sent, 3);
        let after = saved(&harness);
        assert!(after.dungeon_unlocked);
        assert_eq!(
            (after.open_sections, after.open_minigames),
            (vec![2], vec![1001])
        );
        assert_eq!(latest_dungeon_section(&harness.world, harness.player), 2);
    }

    #[test]
    fn the_latest_section_is_the_highest_open_one_whatever_the_order() {
        let mut harness = Harness::open(FLEUR_FAIR);

        exec(&mut harness, FleurFairExec::OpenSection(3));
        exec(&mut harness, FleurFairExec::OpenSection(1));
        exec(&mut harness, FleurFairExec::OpenSection(2));

        assert_eq!(saved(&harness).open_sections, [1, 2, 3]);
        assert_eq!(latest_dungeon_section(&harness.world, harness.player), 3);
    }

    #[test]
    fn a_section_or_minigame_without_a_row_opens_nothing() {
        let mut harness = Harness::open(FLEUR_FAIR);

        exec(&mut harness, FleurFairExec::OpenSection(9));
        exec(&mut harness, FleurFairExec::OpenMinigame(9));

        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        assert_eq!(saved(&harness), FleurFairDetailBin::default());
        let mut closed = Harness::new();
        exec(&mut closed, FleurFairExec::UnlockDungeon);
        assert!(closed.sent_of::<ActivityInfoNotify>().is_empty());
    }

    #[test]
    fn an_opened_section_adds_and_lists_its_own_watchers() {
        let mut harness = Harness::open(FLEUR_FAIR);
        let before = (listed(&harness), holds(&harness, FLEUR_SECTION_WATCHER));

        exec(&mut harness, FleurFairExec::OpenSection(1));

        assert_eq!(before, (Vec::new(), false));
        assert_eq!(listed(&harness), [FLEUR_SECTION_WATCHER]);
        assert!(holds(&harness, FLEUR_SECTION_WATCHER));
        assert!(!holds(&harness, FLEUR_LATE_SECTION_WATCHER));
    }

    #[test]
    fn every_section_watcher_belongs_to_its_fleur_fair() {
        let harness = Harness::open(FLEUR_FAIR);
        let index = harness.world.resource::<ActivityIndex>();

        let fleur_fair = Some(ActivityId(FLEUR_FAIR));
        assert_eq!(index.watcher(FLEUR_SECTION_WATCHER), fleur_fair);
        assert_eq!(index.watcher(FLEUR_LATE_SECTION_WATCHER), fleur_fair);
    }

    #[test]
    fn a_relog_adds_the_open_sections_unfinished_watchers_again() {
        let mut harness = Harness::open(FLEUR_FAIR);
        let player = harness.player;
        exec(&mut harness, FleurFairExec::OpenSection(1));
        exec(&mut harness, FleurFairExec::OpenSection(2));
        let late = WatcherId::new(WatcherKind::Activity, FLEUR_LATE_SECTION_WATCHER);
        watcher::finish(&mut harness.world, player, late);
        harness.settle();

        harness.relog();

        assert!(holds(&harness, FLEUR_SECTION_WATCHER));
        assert!(!holds(&harness, FLEUR_LATE_SECTION_WATCHER));
        assert_eq!(
            listed(&harness),
            [FLEUR_SECTION_WATCHER, FLEUR_LATE_SECTION_WATCHER]
        );
    }

    #[test]
    fn a_finished_section_watcher_moves_the_dungeon_mission_watchers() {
        let mut harness = Harness::open(FLEUR_FAIR);
        let player = harness.player;
        let mission = WatcherId::new(WatcherKind::BattlePass, 76_409);
        let config = WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::FleurFairDungeonMissionFinish),
            params: Default::default(),
            progress: 20,
        };
        watcher::add(&mut harness.world, player, mission, &config);
        exec(&mut harness, FleurFairExec::OpenSection(1));

        let section = WatcherId::new(WatcherKind::Activity, FLEUR_SECTION_WATCHER);
        watcher::finish(&mut harness.world, player, section);
        harness.settle();

        let progress = watcher::progress(&harness.world, player, mission);
        assert_eq!(progress.map(|progress| progress.cur), Some(1));
    }

    #[test]
    fn the_entry_needs_the_unlock_and_the_latest_sections_dungeon() {
        let mut harness = Harness::open(FLEUR_FAIR);
        let check = |harness: &Harness, dungeon| {
            check_enter_activity_dungeon(&harness.world, harness.player, dungeon)
        };
        let locked = check(&harness, FLEUR_FAIR_DUNGEON);

        exec(&mut harness, FleurFairExec::UnlockDungeon);
        let no_section = check(&harness, FLEUR_FAIR_DUNGEON);
        exec(&mut harness, FleurFairExec::OpenSection(1));
        let first = [FLEUR_FAIR_DUNGEON, FLEUR_FAIR_LATE_DUNGEON].map(|id| check(&harness, id));
        exec(&mut harness, FleurFairExec::OpenSection(3));
        let late = [FLEUR_FAIR_DUNGEON, FLEUR_FAIR_LATE_DUNGEON].map(|id| check(&harness, id));

        assert_eq!(locked, Err(Retcode::FLEUR_FAIR_DUNGEON_LOCKED));
        assert_eq!(no_section, Err(Retcode::FAIL));
        assert_eq!(first, [Ok(()), Err(Retcode::FAIL)]);
        assert_eq!(late, [Err(Retcode::FAIL), Ok(())]);
    }

    #[test]
    fn the_detail_lists_chapters_minigames_and_sections_with_their_open_times() {
        let mut harness = Harness::open(FLEUR_FAIR);

        exec(&mut harness, FleurFairExec::UnlockDungeon);
        exec(&mut harness, FleurFairExec::OpenSection(1));
        exec(&mut harness, FleurFairExec::OpenMinigame(1001));
        settled(&mut harness, ScoredMinigame::Balloon, 1001, 640);
        let info = info(&harness);

        let chapters: Vec<_> = info
            .chapter_info_list
            .iter()
            .map(|chapter| (chapter.chapter_id, chapter.open_time))
            .collect();
        assert_eq!(chapters, [(1, day_secs(1)), (2, day_secs(4))]);
        assert!(!info.is_content_closed && info.is_dungeon_unlocked);
        assert_eq!(info.content_close_time, day_secs(18));
        let balloon = &info.minigame_info_map[&1001];
        assert_eq!((balloon.open_time, balloon.is_open), (day_secs(1), true));
        let best = FleurFairBalloonInfo {
            best_score: 640,
            ..FleurFairBalloonInfo::default()
        };
        assert_eq!(balloon.detail, Some(MinigameDetail::BalloonInfo(best)));
        let late = &info.minigame_info_map[&1002];
        assert_eq!((late.open_time, late.is_open), (day_secs(4), false));
        let fall = &info.minigame_info_map[&2001].detail;
        assert!(matches!(fall, Some(MinigameDetail::FallInfo(_))));
        let music = &info.minigame_info_map[&3001].detail;
        assert!(matches!(music, Some(MinigameDetail::MusicInfo(_))));
        let sections: Vec<_> = (1..=3)
            .map(|id| {
                let section = &info.dungeon_section_info_map[&id];
                (section.section_id, section.open_time, section.is_open)
            })
            .collect();
        let expected = [
            (1, day_secs(1), true),
            (2, day_secs(4), false),
            (3, day_secs(7), false),
        ];
        assert_eq!(sections, expected);
    }

    #[test]
    fn a_single_owner_balloon_settle_keeps_the_best_score_of_its_minigame() {
        let mut harness = Harness::open(FLEUR_FAIR);

        settled(&mut harness, ScoredMinigame::Balloon, 1001, 500);
        settled(&mut harness, ScoredMinigame::Balloon, 1001, 300);
        settled(&mut harness, ScoredMinigame::Fall, 1001, 900);
        settled(&mut harness, ScoredMinigame::Balloon, 1003, 900);
        let sent = harness.sent_of::<ActivityInfoNotify>().len();

        assert_eq!(saved(&harness).best_scores, [(1001, 500)].into());
        assert_eq!(sent, 2);
        let mut closed = Harness::open(FLEUR_FAIR);
        let mut activities = closed.world.get_mut::<Activities>(closed.player).unwrap();
        let record = activities.records.get_mut(&ActivityId(FLEUR_FAIR)).unwrap();
        record.content_closed = true;
        settled(&mut closed, ScoredMinigame::Balloon, 1001, 500);
        assert!(saved(&closed).best_scores.is_empty());
    }

    #[test]
    fn a_settle_notify_marks_only_the_single_owners_new_best() {
        let mut harness = Harness::open(FLEUR_FAIR);
        settled(&mut harness, ScoredMinigame::Balloon, 1001, 500);
        harness.sent();

        settled(&mut harness, ScoredMinigame::Balloon, 1001, 700);
        let higher = balloon_notifies(&mut harness);
        settled(&mut harness, ScoredMinigame::Balloon, 1001, 600);
        let lower = balloon_notifies(&mut harness);

        let new_record = |sent: &[(Recipient, FleurFairBalloonSettleNotify)]| {
            let info = &sent[0].1.settle_info_map[&UID.0];
            let score = info.settle_info.as_ref().map(|settle| settle.final_score);
            (sent[0].1.minigame_id, score, info.is_new_record)
        };
        assert_eq!(new_record(&higher), (1001, Some(700), true));
        assert_eq!(new_record(&lower), (1001, Some(600), false));
    }

    #[test]
    fn a_co_op_settle_tells_every_player_in_the_world_and_keeps_no_best() {
        let mut harness = Harness::open(FLEUR_FAIR);
        let settle = MinigameSettle {
            minigame: ScoredMinigame::Balloon,
            gallery_id: 1001,
            single: false,
            scores: [(UID, 900), (GUEST, 400)].into(),
        };

        settled_by(&mut harness, &settle);
        let notifies = balloon_notifies(&mut harness);

        assert!(saved(&harness).best_scores.is_empty());
        assert_eq!(notifies.len(), 1);
        let (to, notify) = &notifies[0];
        assert_eq!(*to, Recipient::Players(vec![UID]));
        let players: Vec<_> = notify
            .settle_info_map
            .iter()
            .map(|(uid, info)| (*uid, info.is_new_record))
            .collect();
        assert_eq!(players, [(UID.0, false), (GUEST.0, false)]);
    }

    #[test]
    fn a_co_op_settle_still_resends_the_owners_info() {
        let mut harness = Harness::open(FLEUR_FAIR);
        let settle = MinigameSettle {
            minigame: ScoredMinigame::Fall,
            gallery_id: 2001,
            single: false,
            scores: [(UID, 900), (GUEST, 400)].into(),
        };

        settled_by(&mut harness, &settle);
        let sent = harness.sent();

        let count =
            |is: fn(Packet) -> bool| sent.iter().filter(|packet| is((*packet).clone())).count();
        let falls = count(|packet| FleurFairFallSettleNotify::try_from(packet).is_ok());
        let infos = count(|packet| ActivityInfoNotify::try_from(packet).is_ok());
        assert_eq!((falls, infos), (1, 1));
    }

    /// A section watcher of `kind` with `params`, each a pack row's shape; the ids are its index.
    fn section_watchers(harness: &mut Harness, rows: &[(WatcherTriggerType, [&str; 3])]) {
        let player = harness.player;
        for (index, (kind, params)) in rows.iter().enumerate() {
            let [a, b, c] = *params;
            let config = WatcherConfig {
                trigger: TypeName::Known(*kind),
                params: [a, b, c, "", ""].map(Box::from),
                progress: 1,
            };
            let id = WatcherId::new(WatcherKind::Activity, FINISH_WATCHERS + index as u32);
            watcher::add(&mut harness.world, player, id, &config);
        }
        harness.settle();
    }

    fn moved(harness: &Harness, count: usize) -> Vec<bool> {
        (0..count)
            .map(|index| {
                let id = WatcherId::new(WatcherKind::Activity, FINISH_WATCHERS + index as u32);
                let progress = watcher::progress(&harness.world, harness.player, id);
                progress.is_some_and(|progress| progress.cur == 1)
            })
            .collect()
    }

    #[test]
    fn a_won_finish_moves_each_section_watcher_whose_params_it_meets() {
        use WatcherTriggerType as T;
        let mut harness = Harness::open(FLEUR_FAIR);
        let var = T::FleurFairDungeonFinishWithGroupVariable;
        section_watchers(
            &mut harness,
            &[
                (T::FleurFairDungeonFinishInLimitTime, ["1", "480", ""]),
                (T::FleurFairDungeonFinishInLimitTime, ["1", "420", ""]),
                (T::FleurFairDungeonFinishInLimitTime, ["2", "180", ""]),
                (T::FleurFairDungeonFinishKeepEnergy, ["50", "", ""]),
                (T::FleurFairDungeonFinishKeepEnergy, ["80", "", ""]),
                (var, ["watcher_catch:6004", "10", "4"]),
                (var, ["watcher_catch:6004", "10", "2"]),
                (var, ["watcher_hit:6004", "0", "1"]),
                (var, ["watcher_hit:6007", "0", "1"]),
                (T::FleurFairDungeonFinishWithBuffNum, ["2", "", ""]),
                (T::FleurFairDungeonFinishWithBuffNum, ["3", "", ""]),
            ],
        );
        let finish = DungeonFinish {
            success: true,
            gallery_cost_s: 300,
            boss_cost_s: 150,
            min_energy: 60,
            gallery_ids: vec![6006, 6004, 6005],
            uid_values: BTreeMap::from([("watcher_catch".to_owned(), 10)]),
            buff_num: 2,
        };

        let player = harness.player;
        dungeon_finished(&mut harness.world, player, &finish);
        harness.settle();

        let expected = [
            true, false, true, true, false, true, false, true, false, true, false,
        ];
        assert_eq!(moved(&harness, expected.len()), expected);
    }

    #[test]
    fn a_lost_finish_moves_no_section_watcher() {
        use WatcherTriggerType as T;
        let mut harness = Harness::open(FLEUR_FAIR);
        section_watchers(
            &mut harness,
            &[
                (T::FleurFairDungeonFinishKeepEnergy, ["0", "", ""]),
                (T::FleurFairDungeonFinishWithBuffNum, ["0", "", ""]),
            ],
        );

        let player = harness.player;
        dungeon_finished(&mut harness.world, player, &DungeonFinish::default());
        harness.settle();

        assert_eq!(moved(&harness, 2), [false, false]);
    }

    #[test]
    fn a_won_dungeon_adds_its_tokens_up_to_the_latest_sections_limit() {
        let token = AppliedVirtual::FleurFairToken.item_id().0;
        let win = |harness: &mut Harness| {
            let player = harness.player;
            dungeon_won(&mut harness.world, player, FLEUR_FAIR_TOKENS);
            harness.settle();
            let saved = saved(harness);
            (saved.token, saved.obtained_token)
        };
        let mut harness = Harness::open(FLEUR_FAIR);
        exec(&mut harness, FleurFairExec::OpenSection(1));

        assert_eq!(win(&mut harness), (200, 200));
        assert_eq!(win(&mut harness), (300, 300));
        assert_eq!(win(&mut harness), (300, 300));
        exec(&mut harness, FleurFairExec::OpenSection(2));
        assert_eq!(win(&mut harness), (500, 500));

        let held = coins(&harness.world, harness.player, ActivityId(FLEUR_FAIR));
        assert_eq!(held, BTreeMap::from([(token, 500)]));
        assert_eq!(info(&harness).obtained_token, 500);
    }

    const MUSIC_MINIGAME: u32 = 3001;
    /// Battle pass, clear of the fixture's activity watchers.
    const MUSIC_WATCHER: u32 = 76_501;

    fn music_settle(
        harness: &mut Harness,
        music_basic_id: u32,
        score: u32,
        combo: u32,
    ) -> FleurFairMusicGameSettleRsp {
        let req = FleurFairMusicGameSettleReq {
            music_basic_id,
            score,
            combo,
            correct_hit: 9,
            ..FleurFairMusicGameSettleReq::default()
        };
        harness.request(req.into())
    }

    fn records(harness: &Harness) -> Vec<(u32, bool, u32, u32)> {
        let saved = saved(harness);
        let music = saved
            .musics
            .get(&MUSIC_MINIGAME)
            .cloned()
            .unwrap_or_default();
        let records = music.records.into_iter();
        let records =
            records.map(|(id, record)| (id, record.is_unlock, record.max_score, record.max_combo));
        records.collect()
    }

    fn answer(rsp: &FleurFairMusicGameSettleRsp) -> (i32, u32, bool, bool) {
        (
            rsp.retcode,
            rsp.music_basic_id,
            rsp.is_new_record,
            rsp.is_unlock_next_level,
        )
    }

    #[test]
    fn an_opened_music_minigame_unlocks_its_first_level_only() {
        let mut harness = Harness::open(FLEUR_FAIR);

        exec(&mut harness, FleurFairExec::OpenMinigame(MUSIC_MINIGAME));

        let expected = [
            (0, false, 0, 0),
            (1, true, 0, 0),
            (2, false, 0, 0),
            (3, false, 0, 0),
        ];
        assert_eq!(records(&harness), expected);
        let music = &info(&harness).minigame_info_map[&MUSIC_MINIGAME];
        let Some(MinigameDetail::MusicInfo(music)) = &music.detail else {
            panic!("no music detail");
        };
        let unlocked = music
            .music_record_map
            .iter()
            .filter(|(_, record)| record.is_unlock);
        let unlocked: Vec<u32> = unlocked.map(|(id, _)| *id).collect();
        assert_eq!(unlocked, [1]);
    }

    #[test]
    fn a_login_opens_the_records_of_a_music_minigame_opened_without_them() {
        let mut harness = Harness::open(FLEUR_FAIR);
        exec(&mut harness, FleurFairExec::OpenMinigame(MUSIC_MINIGAME));
        let opened = records(&harness);
        let mut older = saved(&harness);
        older.musics.clear();
        let (world, player) = (&mut harness.world, harness.player);
        write_detail(world, player, ActivityId(FLEUR_FAIR), &older);

        harness.relog();
        let settled = music_settle(&mut harness, 1, 90, 0);
        harness.relog();

        let records = records(&harness);
        assert_eq!(records[..2], [(0, false, 0, 0), (1, true, 90, 90)]);
        assert_eq!(records[2..], opened[2..]);
        assert_eq!(answer(&settled), (0, 1, true, false));
    }

    #[test]
    fn a_music_settle_keeps_the_best_and_unlocks_the_next_level_from_the_first_score_level() {
        let mut harness = Harness::open(FLEUR_FAIR);
        exec(&mut harness, FleurFairExec::OpenMinigame(MUSIC_MINIGAME));
        harness.sent();

        let low = music_settle(&mut harness, 1, 90, 12);
        let passed = music_settle(&mut harness, 1, 120, 30);
        let lower = music_settle(&mut harness, 1, 110, 400);

        assert_eq!(answer(&low), (0, 1, true, false));
        assert_eq!(answer(&passed), (0, 1, true, true));
        assert_eq!(answer(&lower), (0, 1, false, false));
        let level_one = records(&harness)[1];
        // Official keeps the larger of the best score and the combo.
        assert_eq!(level_one, (1, true, 120, 400));
        assert!(records(&harness)[2].1);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 3);
    }

    #[test]
    fn a_music_settle_of_a_level_without_score_levels_keeps_its_best_and_fails() {
        let mut harness = Harness::open(FLEUR_FAIR);
        exec(&mut harness, FleurFairExec::OpenMinigame(MUSIC_MINIGAME));
        music_settle(&mut harness, 1, 200, 0);
        music_settle(&mut harness, 2, 200, 0);
        harness.sent();

        let hard = music_settle(&mut harness, 3, 50, 5);

        assert_eq!(answer(&hard), (Retcode::FAIL.0, 3, true, false));
        assert_eq!(records(&harness)[3], (3, true, 50, 50));
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
    }

    #[test]
    fn a_music_settle_of_a_locked_level_a_closed_minigame_or_no_fleur_fair_is_refused() {
        let mut harness = Harness::open(FLEUR_FAIR);
        let not_open = music_settle(&mut harness, 1, 120, 0);
        exec(&mut harness, FleurFairExec::OpenMinigame(MUSIC_MINIGAME));
        let locked = music_settle(&mut harness, 2, 120, 0);
        let unknown = music_settle(&mut harness, 404, 120, 0);
        let mut closed = Harness::new();
        let no_fleur_fair = music_settle(&mut closed, 1, 120, 0);

        let not_open_code = Retcode::FLEUR_FAIR_MINIGAME_NOT_OPEN.0;
        assert_eq!(answer(&not_open), (not_open_code, 1, false, false));
        let locked_code = Retcode::FLEUR_FAIR_MUSIC_GAME_DIFFICULTY_NOT_UNLOCK.0;
        assert_eq!(answer(&locked), (locked_code, 2, false, false));
        assert_eq!(answer(&unknown), (Retcode::FAIL.0, 404, false, false));
        let close = Retcode::ACTIVITY_CLOSE.0;
        assert_eq!(answer(&no_fleur_fair), (close, 0, false, false));
        assert_eq!(records(&harness)[2], (2, false, 0, 0));
    }

    #[test]
    fn a_replay_finds_its_open_balloon_or_fall_gallerys_revive_point() {
        let mut harness = Harness::open(FLEUR_FAIR);
        let not_open = replay_point(&harness.world, harness.player, 1001);
        for minigame in [1001, 2001, MUSIC_MINIGAME] {
            exec(&mut harness, FleurFairExec::OpenMinigame(minigame));
        }

        let point = |minigame| replay_point(&harness.world, harness.player, minigame);
        assert_eq!(not_open, Err(Retcode::FLEUR_FAIR_MINIGAME_NOT_OPEN));
        assert_eq!(point(1001), Ok(FLEUR_FAIR_REVIVE));
        assert_eq!(point(2001), Err(Retcode::FAIL));
        assert_eq!(point(MUSIC_MINIGAME), Err(Retcode::FAIL));
        assert_eq!(point(404), Err(Retcode::FAIL));
    }

    #[test]
    fn a_replay_without_a_fleur_fair_or_with_its_content_closed_is_refused() {
        let closed = Harness::new();
        let mut harness = Harness::open(FLEUR_FAIR);
        exec(&mut harness, FleurFairExec::OpenMinigame(1001));
        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        let record = activities.records.get_mut(&ActivityId(FLEUR_FAIR)).unwrap();
        record.content_closed = true;

        let without = replay_point(&closed.world, closed.player, 1001);
        let content_closed = replay_point(&harness.world, harness.player, 1001);

        assert_eq!(without, Err(Retcode::ACTIVITY_CLOSE));
        assert_eq!(content_closed, Err(Retcode::FLEUR_FAIR_MINIGAME_NOT_OPEN));
    }

    #[test]
    fn a_music_score_reaching_its_watchers_level_score_moves_it() {
        let mut harness = Harness::open(FLEUR_FAIR);
        let player = harness.player;
        let config = WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::FleurFairMusicGameReachScore),
            params: ["1", "120", "", "", ""].map(Box::from),
            progress: 2,
        };
        let id = WatcherId::new(WatcherKind::BattlePass, MUSIC_WATCHER);
        watcher::add(&mut harness.world, player, id, &config);
        exec(&mut harness, FleurFairExec::OpenMinigame(MUSIC_MINIGAME));

        music_settle(&mut harness, 1, 110, 0);
        music_settle(&mut harness, 1, 120, 0);
        music_settle(&mut harness, 2, 500, 0);

        let progress = watcher::progress(&harness.world, player, id);
        assert_eq!(progress.map(|progress| progress.cur), Some(1));
    }
}
