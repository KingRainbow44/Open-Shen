//! Official `ExpeditionActivity`'s paths: a daily draw onto map marks, sent out with avatars.

use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::expedition::AvatarExpedition;
use open_shen_player_core::avatar::{self, AvatarCore};
use open_shen_player_core::basic::daily::{DailyRules, last_boundary};
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_watcher::table::Cx;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::{
    ActionReasonType, ExpeditionPathInfo, ExpeditionStartReq, ExpeditionStartRsp, ExpeditionState,
};
use open_shen_resources::{ExpeditionPathRow, ResourcePack, WatcherTriggerType, reward};
use open_shen_types::{AvatarId, ElementType, ItemLimitType, Retcode, UnixMillis};
use tracing::{debug, warn};

use crate::expedition::opening_expedition;
use crate::ids::ActivityId;
use crate::info::{secs, send_info};
use crate::proto::{ExpeditionDetailBin, ExpeditionPathBin};
use crate::record::{read_detail, write_detail};
use crate::treasure_map::draw_distinct;

const DAILY_COUNT_LIMIT: &str = "CONST_VALUE_ACTIVITY_EXPEDITION_DAILY_COUNT_LIMIT";
const SUPER_ELEM_COEF: &str = "CONST_VALUE_ACTIVITY_EXPEDITION_SUPER_ELEM_COEF";
/// Slot 1 holds the reward level thresholds, official `getActivityExpeditionRewardLevelVec`.
const REWARD_LEVELS: &str = "CONST_VALUE_ACTIVITY_EXPEDITION_2_PARAMS";
/// Official only keeps a history for this difficulty, so its paths never come twice.
const FIRST_DIFFICULTY: u32 = 1;
const CHECK_EVERY: Duration = Duration::from_secs(3);
const HOUR_MS: u64 = 3_600_000;

/// Runtime only: the player's running path timer.
#[derive(Component)]
struct PathTimer(TimerId);

/// Official `ExpeditionStartReq`'s fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PathStart {
    pub path_id: u32,
    pub avatar_ids: Vec<AvatarId>,
    pub assist_uid: u32,
    pub assist_avatar_id: u32,
}

/// Official `tryRefresh`'s path half: a new reset day clears the waiting paths and draws again.
pub(crate) fn refresh(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<ExpeditionDetailBin>(world, player, activity) else {
        return;
    };
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    if detail.last_refresh_ms != 0 && same_day(UnixMillis(detail.last_refresh_ms), now, rules) {
        return;
    }

    detail.last_refresh_ms = now.0;
    detail.expedition_count = 0;
    detail.paths.retain(|path| {
        let waiting = [ExpeditionState::NONE.0, ExpeditionState::LOCKED.0].contains(&path.state);
        same_day(UnixMillis(path.refresh_ms), now, rules) || !waiting
    });
    draw_candidates(world, &mut detail);
    fetch(world, &mut detail);
    write_detail(world, player, activity, &detail);
}

/// Official `startExpeditionTimer`, once per player.
pub(crate) fn start_timer(world: &mut World, player: Entity) {
    if world.get::<PathTimer>(player).is_some() {
        return;
    }

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: CHECK_EVERY,
        repeat: Repeat::Every(CHECK_EVERY),
        owner: player,
        callback: on_timer,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            world.entity_mut(player).insert(PathTimer(id));
        }
        Err(error) => warn!("expedition path timer of {player} not started: {error}"),
    }
}

/// Official `onSettle`'s timer cancel, so a settled expedition finishes no more paths.
pub(crate) fn stop_timer(world: &mut World, player: Entity) {
    let Some(PathTimer(id)) = world.entity_mut(player).take::<PathTimer>() else {
        return;
    };

    cancel(world, id);
}

fn on_timer(world: &mut World, fired: Fired) {
    if let Some(activity) = opening_expedition(world, fired.owner) {
        finish_due(world, fired.owner, activity);
    }
}

/// Official `checkAndDealWithFinishedPath`: the info goes out once if any path finished.
pub(crate) fn finish_due(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<ExpeditionDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let now = world.resource::<WallClock>().now();

    let mut finished = false;
    let started = detail.paths.iter_mut();
    for path in started.filter(|path| path.state == ExpeditionState::STARTED.0) {
        let hours = need_hours(&data, path.path_id);
        if hours != 0 && now.0 >= path.start_ms + u64::from(hours) * HOUR_MS {
            debug!("expedition {activity:?}: path {} finished", path.path_id);
            path.state = ExpeditionState::FINISHED.0;
            detail.finish_count = detail.finish_count.saturating_add(1);
            finished = true;
        }
    }
    if !finished {
        return;
    }

    write_detail(world, player, activity, &detail);

    let count = detail.finish_count;
    let kind = WatcherTriggerType::ActivityExpeditionFinish;
    watcher::report_with(world, player, kind, &count, |_, count| {
        Some(Step::Set(*count))
    });
    send_info(world, player, activity);
}

/// Official `ActivityExpeditionFinishWatcher::refreshProgressImpl`: the opening one's count.
pub(crate) fn finish_count_now(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    let activity = opening_expedition(cx.world, cx.player)?;
    let detail = read_detail::<ExpeditionDetailBin>(cx.world, cx.player, activity)?;

    Some(Step::Set(detail.finish_count))
}

/// Official `isAvatarInExpedition` on the opening expedition: any path lists the avatar.
pub(crate) fn holds_avatar(world: &World, player: Entity, avatar_id: AvatarId) -> bool {
    let activity = opening_expedition(world, player);
    let detail = activity.and_then(|activity| read_detail(world, player, activity));

    detail.is_some_and(|detail| on_path(&detail, avatar_id))
}

fn on_path(detail: &ExpeditionDetailBin, avatar_id: AvatarId) -> bool {
    let mut paths = detail.paths.iter();
    paths.any(|path| path.avatar_ids.contains(&avatar_id.0))
}

/// Official `unlockTopExpeditionPath`.
pub(crate) fn unlock_locked(detail: &mut ExpeditionDetailBin) {
    let paths = detail.paths.iter_mut();
    for path in paths.filter(|path| path.state == ExpeditionState::LOCKED.0) {
        path.state = ExpeditionState::NONE.0;
    }
}

pub(crate) fn path_infos(detail: &ExpeditionDetailBin) -> Vec<ExpeditionPathInfo> {
    let paths = detail.paths.iter();
    let infos = paths.map(|path| ExpeditionPathInfo {
        path_id: path.path_id,
        mark_id: path.mark_id,
        state: ExpeditionState(path.state),
        start_time: secs(UnixMillis(path.start_ms)),
        avatar_id_list: path.avatar_ids.clone(),
        bonus_probability: path.bonus_probability,
        challenge_id: path.challenge_id,
        ..ExpeditionPathInfo::default()
    });

    infos.collect()
}

pub(crate) fn on_start_req(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ExpeditionStartReq,
) -> ExpeditionStartRsp {
    let avatars: BTreeSet<u32> = req.avatar_id_list.iter().copied().collect();
    let request = PathStart {
        path_id: req.path_id,
        avatar_ids: req.avatar_id_list.iter().copied().map(AvatarId).collect(),
        assist_uid: req.assist_uid,
        assist_avatar_id: req.assist_avatar_id,
    };
    let started = start(world, ctx.player, &request);
    if let Err(retcode) = started {
        debug!(
            "{} cannot start expedition path {}: {retcode:?}",
            ctx.uid, req.path_id
        );
    }

    ExpeditionStartRsp {
        retcode: started.err().unwrap_or(Retcode::SUCC).0,
        path_id: req.path_id,
        avatar_id_list: avatars.into_iter().collect(),
        assist_uid: req.assist_uid,
        assist_avatar_id: req.assist_avatar_id,
        ..ExpeditionStartRsp::default()
    }
}

/// Official `startExpedition`; every refusal past the opening check is `FAIL`.
pub fn start(world: &mut World, player: Entity, start: &PathStart) -> Result<(), Retcode> {
    let activity = opening_expedition(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    let mut detail =
        read_detail::<ExpeditionDetailBin>(world, player, activity).unwrap_or_default();
    let own_uid = world.get::<PlayerUid>(player).map(|uid| uid.0.0);
    if detail.is_content_closed || own_uid == Some(start.assist_uid) {
        return Err(Retcode::FAIL);
    }
    let at = path_at(&detail, start.path_id).ok_or(Retcode::FAIL)?;
    if detail.paths[at].state != ExpeditionState::NONE.0 {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let limit = data.item().const_values.u32(DAILY_COUNT_LIMIT).unwrap_or(0);
    if detail.expedition_count >= limit {
        return Err(Retcode::FAIL);
    }
    let avatars: BTreeSet<AvatarId> = start.avatar_ids.iter().copied().collect();
    if avatars.len() != start.avatar_ids.len() {
        return Err(Retcode::FAIL);
    }
    let tables = data.activity();
    let row = tables.expedition_paths.get(start.path_id);
    let row = row.ok_or(Retcode::FAIL)?;
    let difficulty = tables.expedition_difficulties.get(row.difficulty_id);
    let difficulty = difficulty.ok_or(Retcode::FAIL)?;
    let size = u32::try_from(avatars.len()).unwrap_or(u32::MAX);
    if !(difficulty.min_player..=difficulty.max_player).contains(&size) {
        return Err(Retcode::FAIL);
    }
    let levels = team_levels(world, player, &detail, &avatars)?;
    if start.assist_uid != 0 && start.assist_avatar_id != 0 {
        debug!("expedition {activity:?}: assists need the friend's brief, which is not here");
        return Err(Retcode::FAIL);
    }

    let bonus = difficulty.coef * bonus_sum(&data, row, &levels);
    let now = world.resource::<WallClock>().now();
    let path = &mut detail.paths[at];
    path.state = ExpeditionState::STARTED.0;
    path.start_ms = now.0;
    path.avatar_ids = avatars.iter().map(|avatar_id| avatar_id.0).collect();
    path.bonus_probability = bonus;
    detail.expedition_count += 1;
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    Ok(())
}

/// Official `recallExpedition`: a start on today's reset day gives its count back.
pub fn recall(world: &mut World, player: Entity, path_id: u32) -> Result<(), Retcode> {
    let activity = opening_expedition(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    let mut detail =
        read_detail::<ExpeditionDetailBin>(world, player, activity).unwrap_or_default();
    if detail.is_content_closed {
        return Err(Retcode::FAIL);
    }
    let at = path_at(&detail, path_id).ok_or(Retcode::FAIL)?;
    if detail.paths[at].state != ExpeditionState::STARTED.0 {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    if data.activity().expedition_paths.get(path_id).is_none() {
        return Err(Retcode::FAIL);
    }

    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    if same_day(now, UnixMillis(detail.paths[at].start_ms), rules) {
        detail.expedition_count = detail.expedition_count.saturating_sub(1);
    }
    let path = &mut detail.paths[at];
    *path = ExpeditionPathBin {
        path_id: path.path_id,
        mark_id: path.mark_id,
        refresh_ms: path.refresh_ms,
        challenge_id: path.challenge_id,
        state: ExpeditionState::NONE.0,
        ..ExpeditionPathBin::default()
    };
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    Ok(())
}

/// Official `takeExpeditionReward`; the reward level paid.
pub fn take_reward(world: &mut World, player: Entity, path_id: u32) -> Result<u32, Retcode> {
    let activity = opening_expedition(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    let mut detail =
        read_detail::<ExpeditionDetailBin>(world, player, activity).unwrap_or_default();
    let at = path_at(&detail, path_id).ok_or(Retcode::FAIL)?;
    if detail.paths[at].state != ExpeditionState::FINISHED.0 {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().expedition_paths.get(path_id);
    let row = row.ok_or(Retcode::FAIL)?;

    let level = reward_level(
        &reward_thresholds(&data),
        detail.paths[at].bonus_probability,
    );
    if let Some(&reward_id) = row.level_reward_list.get(level as usize) {
        let items = reward::items(&data, reward_id).map_err(|error| {
            warn!("expedition path {path_id} has no reward {reward_id:?}: {error}");
            Retcode::FAIL
        })?;
        let reason = ActionReason::limited(
            ActionReasonType::EXPEDITION_REWARD,
            ItemLimitType::ACTIVITY_EXPEDITION_REWARD,
        );
        item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;
        item::grant(world, player, &items, reason);
    }

    detail.paths.remove(at);
    fetch(world, &mut detail);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    Ok(level)
}

/// Official `calcRewardLevel`: the thresholds the probability, in percent, reaches.
fn reward_level(thresholds: &[u32], probability: f32) -> u32 {
    let percent = (probability * 100.0).clamp(0.0, 100.0) as u32;
    let reached = thresholds
        .iter()
        .take_while(|&&threshold| percent >= threshold);

    u32::try_from(reached.count()).unwrap_or(u32::MAX)
}

/// Official `tryGenerateCandidatePathPool`, skipped once the content closed.
fn draw_candidates(world: &mut World, detail: &mut ExpeditionDetailBin) {
    if detail.is_content_closed {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let mut drawn = Vec::new();
    for difficulty in tables.expedition_difficulties.iter() {
        let paths = tables.expedition_paths.iter();
        let fresh = |path: &&ExpeditionPathRow| {
            difficulty.id != FIRST_DIFFICULTY || detail.history.binary_search(&path.id).is_err()
        };
        let source: Vec<u32> = paths
            .filter(|path| path.difficulty_id == difficulty.id)
            .filter(fresh)
            .map(|path| path.id)
            .collect();
        if source.is_empty() {
            debug!(
                "no expedition path left to draw of difficulty {}",
                difficulty.id
            );
            continue;
        }
        drawn.extend(draw(world, &source, difficulty.refresh_count));
    }

    for path_id in &drawn {
        if let Err(at) = detail.history.binary_search(path_id) {
            detail.history.insert(at, *path_id);
        }
    }
    let count = u32::try_from(drawn.len()).unwrap_or(u32::MAX);
    detail.candidates = draw(world, &drawn, count);
}

/// Official `tryFetchCandidatePath`: candidates onto the marks no path holds, until either ends.
fn fetch(world: &mut World, detail: &mut ExpeditionDetailBin) {
    if detail.is_content_closed || detail.candidates.is_empty() {
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let marks = tables.expedition_marks.iter().map(|mark| mark.id);
    let free: Vec<u32> = marks
        .filter(|mark| !detail.paths.iter().any(|path| path.mark_id == *mark))
        .collect();
    if free.is_empty() {
        return;
    }

    let count = u32::try_from(free.len()).unwrap_or(u32::MAX);
    let mut free = draw(world, &free, count);
    let challenge_done = detail
        .challenges
        .iter()
        .any(|held| held.id == detail.cur_challenge_id && held.is_finished);
    let now = world.resource::<WallClock>().now();
    let mut kept = Vec::new();
    for path_id in std::mem::take(&mut detail.candidates) {
        let held = path_at(detail, path_id).is_some();
        let mark = if held { None } else { free.pop() };
        let Some(mark_id) = mark else {
            kept.push(path_id);
            continue;
        };
        let mut path = ExpeditionPathBin {
            path_id,
            mark_id,
            refresh_ms: now.0,
            state: ExpeditionState::NONE.0,
            ..ExpeditionPathBin::default()
        };
        let row = tables.expedition_paths.get(path_id);
        if row.is_some_and(|row| row.difficulty_id == FIRST_DIFFICULTY) {
            if !challenge_done {
                path.state = ExpeditionState::LOCKED.0;
            }
            path.challenge_id = detail.cur_challenge_id;
        }
        let at = detail.paths.partition_point(|held| held.path_id < path_id);
        detail.paths.insert(at, path);
    }
    detail.candidates = kept;
}

/// Each avatar's level; refused when not owned, away on an avatar expedition or on a path.
fn team_levels(
    world: &World,
    player: Entity,
    detail: &ExpeditionDetailBin,
    avatars: &BTreeSet<AvatarId>,
) -> Result<Vec<(AvatarId, u32)>, Retcode> {
    let mut levels = Vec::new();
    for &avatar_id in avatars {
        let entity = avatar::by_id(world, player, avatar_id).ok_or(Retcode::FAIL)?;
        if world.get::<AvatarExpedition>(entity).is_some() || on_path(detail, avatar_id) {
            return Err(Retcode::FAIL);
        }
        let level = world.get::<AvatarCore>(entity).map_or(0, |core| core.level);
        levels.push((avatar_id, level));
    }

    Ok(levels)
}

/// Each avatar's level probability, times the super element coef when its element is the path's.
fn bonus_sum(data: &ResourcePack, path: &ExpeditionPathRow, levels: &[(AvatarId, u32)]) -> f32 {
    let consts = &data.item().const_values;
    let super_coef = consts.get(SUPER_ELEM_COEF).and_then(|value| value.first());
    let super_coef = super_coef.and_then(|text| text.parse().ok()).unwrap_or(1.0);
    let bonuses = data.activity().expedition_bonuses.iter();

    let weighed = levels.iter().map(|&(avatar_id, level)| {
        let reached = bonuses.clone().filter(|row| row.avatar_level <= level);
        let probability = reached
            .max_by_key(|row| row.avatar_level)
            .map_or(0.0, |row| row.probability);
        let element = init_element(data, avatar_id).code();
        let coef = if path.super_element.contains(&element) {
            super_coef
        } else {
            1.0
        };
        probability * coef
    });

    weighed.sum()
}

/// Official `getAvatarInitElemType`: the avatar row's depot's energy skill element.
fn init_element(data: &ResourcePack, avatar_id: AvatarId) -> ElementType {
    let tables = data.avatar();
    let depot = tables.avatars.get(avatar_id);
    let depot = depot.and_then(|row| tables.skill_depots.get(row.skill_depot_id));
    let skill = depot.and_then(|depot| tables.skills.get(depot.energy_skill));

    skill.map_or(ElementType::None, |skill| skill.cost_elem_type)
}

/// Official `getExpeditionNeedTime` in hours; 0 without the rows.
fn need_hours(data: &ResourcePack, path_id: u32) -> u32 {
    let tables = data.activity();
    let row = tables.expedition_paths.get(path_id);
    let difficulty = row.and_then(|row| tables.expedition_difficulties.get(row.difficulty_id));

    difficulty.map_or(0, |difficulty| difficulty.need_hours)
}

fn reward_thresholds(data: &ResourcePack) -> Vec<u32> {
    let value = data.item().const_values.get(REWARD_LEVELS);
    let list = value
        .and_then(|value| value.get(1))
        .map_or("", String::as_str);
    let parts = list.split(',').filter_map(|part| part.trim().parse().ok());

    parts.collect()
}

fn path_at(detail: &ExpeditionDetailBin, path_id: u32) -> Option<usize> {
    let paths = &detail.paths;
    paths
        .binary_search_by_key(&path_id, |path| path.path_id)
        .ok()
}

fn draw(world: &mut World, items: &[u32], count: u32) -> Vec<u32> {
    let mut rng = world.resource_mut::<WorldRng>();
    draw_distinct(items, count, &mut |bound| rng.below(bound))
}

fn same_day(left: UnixMillis, right: UnixMillis, rules: DailyRules) -> bool {
    last_boundary(left, rules) == last_boundary(right, rules)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_proto::game::activity_info::Detail;
    use open_shen_resources::{ExpeditionDifficultyRow, Table};

    use super::*;
    use crate::expedition::finish_challenge;
    use crate::info::activity_info;
    use crate::testing::*;

    const STARTED: i32 = ExpeditionState::STARTED.0;
    const FINISHED: i32 = ExpeditionState::FINISHED.0;
    const NONE: i32 = ExpeditionState::NONE.0;
    const LOCKED: i32 = ExpeditionState::LOCKED.0;

    fn state(harness: &Harness) -> ExpeditionDetailBin {
        read_detail(&harness.world, harness.player, ActivityId(EXPEDITION)).unwrap()
    }

    fn path(harness: &Harness, path_id: u32) -> ExpeditionPathBin {
        let mut paths = state(harness).paths.into_iter();
        paths.find(|path| path.path_id == path_id).unwrap()
    }

    /// The day's hard paths, both `NONE`.
    fn hard_paths(harness: &Harness) -> Vec<u32> {
        let paths = state(harness).paths.into_iter();
        let hard = paths.filter(|path| HARD_PATHS.contains(&path.path_id));
        hard.map(|path| path.path_id).collect()
    }

    fn easy_path(harness: &Harness) -> u32 {
        let paths = state(harness).paths.into_iter();
        let mut easy = paths.filter(|path| EASY_PATHS.contains(&path.path_id));
        easy.next().unwrap().path_id
    }

    /// `EXPEDITION` open with every avatar obtained at level 1.
    fn opened() -> Harness {
        opened_at([1; 6])
    }

    fn opened_at(levels: [u32; 6]) -> Harness {
        let mut harness = Harness::open(EXPEDITION);
        for (avatar_id, level) in EXPEDITION_AVATARS.into_iter().zip(levels) {
            harness.obtain_avatar(avatar_id, level);
        }
        harness
    }

    fn team(at: &[usize]) -> Vec<AvatarId> {
        at.iter().map(|&at| EXPEDITION_AVATARS[at]).collect()
    }

    fn send(harness: &mut Harness, path_id: u32, avatars: &[usize]) -> Result<(), Retcode> {
        let start_of = PathStart {
            path_id,
            avatar_ids: team(avatars),
            ..PathStart::default()
        };
        let player = harness.player;
        let started = start(&mut harness.world, player, &start_of);
        harness.settle();
        started
    }

    fn day(harness: &mut Harness, day: u64) {
        harness.advance_to(UnixMillis(BEGIN.0 + (day - 1) * DAY_MS + HOUR_MS));
    }

    fn after_hours(harness: &mut Harness, from: u64, hours: u64) {
        harness.advance_to(UnixMillis(from + hours * HOUR_MS));
    }

    #[test]
    fn opening_draws_the_days_paths_onto_free_marks() {
        let harness = opened();
        let saved = state(&harness);

        assert_eq!(saved.paths.len(), 3);
        let marks: BTreeSet<u32> = saved.paths.iter().map(|path| path.mark_id).collect();
        assert_eq!(marks, BTreeSet::from(EXPEDITION_MARKS));
        assert!(saved.candidates.is_empty());
        let drawn: Vec<u32> = saved.paths.iter().map(|path| path.path_id).collect();
        assert_eq!(saved.history, drawn);
        assert_eq!(hard_paths(&harness).len(), 2);
        assert!(saved.paths.iter().all(|path| path.refresh_ms == NOW.0));
        assert_eq!((saved.last_refresh_ms, saved.expedition_count), (NOW.0, 0));
    }

    #[test]
    fn a_difficulty_one_path_waits_for_the_days_challenge() {
        let mut harness = opened();
        let easy = easy_path(&harness);
        let locked = path(&harness, easy);
        assert_eq!((locked.state, locked.challenge_id), (LOCKED, 1));
        assert_eq!(path(&harness, hard_paths(&harness)[0]).challenge_id, 0);
        assert_eq!(send(&mut harness, easy, &[0, 1]), Err(Retcode::FAIL));

        let player = harness.player;
        let group = CHALLENGE_GROUPS[0];
        finish_challenge(&mut harness.world, player, ActivityId(EXPEDITION), group).unwrap();

        assert_eq!(path(&harness, easy).state, NONE);
        assert_eq!(send(&mut harness, easy, &[0, 1]), Ok(()));
    }

    #[test]
    fn a_new_day_keeps_started_paths_and_draws_again() {
        let mut harness = opened();
        let easy = easy_path(&harness);
        let kept = hard_paths(&harness)[0];
        send(&mut harness, kept, &[0, 1]).unwrap();

        day(&mut harness, 2);

        let saved = state(&harness);
        assert_eq!(saved.paths.len(), 3);
        assert_eq!(path(&harness, kept).refresh_ms, NOW.0);
        assert_ne!(path(&harness, kept).state, NONE);
        let today = UnixMillis(BEGIN.0 + DAY_MS + HOUR_MS);
        let mut fresh = saved.paths.iter().filter(|held| held.path_id != kept);
        assert!(fresh.all(|held| held.refresh_ms == today.0));
        let other_easy = EASY_PATHS.into_iter().find(|id| *id != easy).unwrap();
        assert!(saved.paths.iter().any(|held| held.path_id == other_easy));
        assert_eq!(saved.candidates.len(), 1);
        assert_eq!(saved.expedition_count, 0);
        assert!(EASY_PATHS.iter().all(|id| saved.history.contains(id)));

        day(&mut harness, 3);

        let paths = state(&harness).paths;
        assert!(!paths.iter().any(|held| EASY_PATHS.contains(&held.path_id)));
    }

    #[test]
    fn a_start_takes_the_avatars_and_counts_against_the_day() {
        let mut harness = opened();
        let hard = hard_paths(&harness)[0];

        let req = ExpeditionStartReq {
            path_id: hard,
            avatar_id_list: vec![EXPEDITION_AVATARS[1].0, EXPEDITION_AVATARS[0].0],
            ..ExpeditionStartReq::default()
        };
        let rsp: ExpeditionStartRsp = harness.request(req.into());

        assert_eq!((rsp.retcode, rsp.path_id), (0, hard));
        let ids = team(&[0, 1]).into_iter().map(|id| id.0);
        assert_eq!(rsp.avatar_id_list, ids.clone().collect::<Vec<_>>());
        let started = path(&harness, hard);
        assert_eq!((started.state, started.start_ms), (STARTED, NOW.0));
        assert_eq!(started.avatar_ids, ids.collect::<Vec<_>>());
        assert_eq!(state(&harness).expedition_count, 1);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
    }

    #[test]
    fn a_start_is_refused_in_official_order() {
        let mut harness = opened();
        let [first, second] = hard_paths(&harness)[..] else {
            panic!("two hard paths");
        };
        let refused = Err(Retcode::FAIL);

        assert_eq!(send(&mut harness, 99, &[0, 1]), refused);
        assert_eq!(send(&mut harness, first, &[0, 0]), refused);
        assert_eq!(send(&mut harness, first, &[0]), refused);
        assert_eq!(send(&mut harness, first, &[0, 1, 2, 3]), refused);
        let unknown = PathStart {
            path_id: first,
            avatar_ids: vec![EXPEDITION_AVATARS[0], AvatarId(10_000_099)],
            ..PathStart::default()
        };
        let player = harness.player;
        assert_eq!(start(&mut harness.world, player, &unknown), refused);
        let away = avatar::by_id(&harness.world, player, EXPEDITION_AVATARS[5]).unwrap();
        let expedition = AvatarExpedition {
            state: avatar::expedition::ExpeditionState::Doing,
            id: 1,
            hours: 4,
            started: NOW,
            shorten_ratio: 0.0,
        };
        harness.world.entity_mut(away).insert(expedition);
        assert_eq!(send(&mut harness, first, &[4, 5]), refused);
        let own_assist = PathStart {
            path_id: first,
            avatar_ids: team(&[0, 1]),
            assist_uid: UID.0,
            assist_avatar_id: 0,
        };
        assert_eq!(start(&mut harness.world, player, &own_assist), refused);
        let assisted = PathStart {
            assist_uid: UID.0 + 1,
            assist_avatar_id: EXPEDITION_AVATARS[2].0,
            ..own_assist
        };
        assert_eq!(start(&mut harness.world, player, &assisted), refused);
        assert_eq!(state(&harness).expedition_count, 0);

        assert_eq!(send(&mut harness, first, &[0, 1]), Ok(()));
        assert_eq!(send(&mut harness, first, &[2, 3]), refused);
        assert_eq!(send(&mut harness, second, &[1, 2]), refused);
        assert_eq!(send(&mut harness, second, &[2, 3]), Ok(()));

        let player = harness.player;
        let group = CHALLENGE_GROUPS[0];
        finish_challenge(&mut harness.world, player, ActivityId(EXPEDITION), group).unwrap();
        let easy = easy_path(&harness);
        assert_eq!(send(&mut harness, easy, &[4, 0]), refused);
        assert_eq!(state(&harness).expedition_count, EXPEDITION_DAILY_STARTS);

        day(&mut harness, EXPEDITION_DAYS + 1);
        assert_eq!(send(&mut harness, easy, &[4, 0]), refused);
        let mut closed = Harness::open(BANNER);
        let player = closed.player;
        let none = start(&mut closed.world, player, &PathStart::default());
        assert_eq!(none, Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn the_bonus_probability_weighs_level_and_element() {
        let mut harness = opened_at([41, 21, 20, 1, 1, 1]);
        let [hard, _] = hard_paths(&harness)[..] else {
            panic!("two hard paths");
        };

        send(&mut harness, hard, &[0, 1, 2]).unwrap();

        let expected = 0.5 * (0.5 + 0.4 * 2.0 + 0.2);
        let bonus = path(&harness, hard).bonus_probability;
        assert!((bonus - expected).abs() < 1e-6, "{bonus} != {expected}");
    }

    #[test]
    fn a_started_path_finishes_after_its_hours() {
        let mut harness = opened();
        let hard = hard_paths(&harness)[0];
        send(&mut harness, hard, &[0, 1]).unwrap();
        harness.sent();

        harness.advance_to(UnixMillis(NOW.0 + 10 * HOUR_MS - 4_000));

        assert_eq!(path(&harness, hard).state, STARTED);
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());

        after_hours(&mut harness, NOW.0, 10);

        assert_eq!(path(&harness, hard).state, FINISHED);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
    }

    #[test]
    fn each_finished_path_counts_and_moves_the_finish_watcher() {
        let mut harness = opened();
        let [first, second] = hard_paths(&harness)[..] else {
            panic!("two hard paths");
        };
        send(&mut harness, first, &[0, 1]).unwrap();
        send(&mut harness, second, &[2, 3]).unwrap();
        assert_eq!(harness.watcher_cur(EXPEDITION_FINISH_WATCHER), 0);

        after_hours(&mut harness, NOW.0, 10);
        harness.relog();

        assert_eq!(state(&harness).finish_count, 2);
        assert_eq!(harness.watcher_cur(EXPEDITION_FINISH_WATCHER), 2);
    }

    #[test]
    fn a_settled_expedition_stops_its_timer_and_finishes_no_path() {
        let mut harness = opened();
        let hard = hard_paths(&harness)[0];
        send(&mut harness, hard, &[0, 1]).unwrap();

        harness.apply_next(Vec::new());
        after_hours(&mut harness, NOW.0, 10);

        assert!(harness.world.get::<PathTimer>(harness.player).is_none());
        assert_eq!(path(&harness, hard).state, STARTED);
        assert_eq!(state(&harness).finish_count, 0);
    }

    #[test]
    fn an_avatar_on_any_path_is_held_until_the_path_lets_it_go() {
        let mut harness = opened();
        let hard = hard_paths(&harness)[0];
        send(&mut harness, hard, &[0, 1]).unwrap();
        let player = harness.player;
        let held = |harness: &Harness, at: usize| {
            holds_avatar(&harness.world, player, EXPEDITION_AVATARS[at])
        };

        assert!(held(&harness, 0) && held(&harness, 1));
        assert!(!held(&harness, 2));
        recall(&mut harness.world, player, hard).unwrap();
        assert!(!held(&harness, 0));
        let closed = Harness::open(BANNER);
        assert!(!holds_avatar(
            &closed.world,
            closed.player,
            EXPEDITION_AVATARS[0]
        ));
    }

    #[test]
    fn a_recall_frees_the_path_and_the_count() {
        let mut harness = opened();
        let hard = hard_paths(&harness)[0];
        send(&mut harness, hard, &[0, 1]).unwrap();
        let before = path(&harness, hard);
        let player = harness.player;

        assert_eq!(recall(&mut harness.world, player, hard), Ok(()));

        let recalled = path(&harness, hard);
        assert_eq!((recalled.state, recalled.start_ms), (NONE, 0));
        assert!(recalled.avatar_ids.is_empty());
        assert_eq!(recalled.bonus_probability, 0.0);
        assert_eq!(recalled.mark_id, before.mark_id);
        assert_eq!(state(&harness).expedition_count, 0);
        assert_eq!(recall(&mut harness.world, player, hard), Err(Retcode::FAIL));
        assert_eq!(send(&mut harness, hard, &[0, 1]), Ok(()));
    }

    #[test]
    fn the_reward_pays_the_level_and_fetches_a_new_path() {
        let mut tables = activity_tables();
        let rows = tables
            .expedition_difficulties
            .iter()
            .map(|row| ExpeditionDifficultyRow {
                refresh_count: 3,
                ..row.clone()
            });
        tables.expedition_difficulties = Table::from_rows("difficulties", rows.collect()).unwrap();
        let mut pack = test_pack();
        pack.set_activity(tables);
        let mut harness = Harness::open_in(EXPEDITION, pack);
        for avatar_id in EXPEDITION_AVATARS {
            harness.obtain_avatar(avatar_id, 1);
        }
        let saved = state(&harness);
        assert_eq!(saved.candidates.len(), 2);
        let hard = hard_paths(&harness).first().copied().unwrap();
        let mark = path(&harness, hard).mark_id;
        send(&mut harness, hard, &[0, 2]).unwrap();
        let player = harness.player;
        assert_eq!(
            take_reward(&mut harness.world, player, hard),
            Err(Retcode::FAIL)
        );
        after_hours(&mut harness, NOW.0, 10);
        harness.sent();

        assert_eq!(take_reward(&mut harness.world, player, hard), Ok(0));
        harness.settle();

        assert_eq!(harness.count(GEM), 5);
        let saved = state(&harness);
        assert!(!saved.paths.iter().any(|held| held.path_id == hard));
        assert_eq!(saved.paths.len(), 3);
        let refilled = saved
            .paths
            .iter()
            .find(|held| held.mark_id == mark)
            .unwrap();
        assert_eq!(
            refilled.state,
            if EASY_PATHS.contains(&refilled.path_id) {
                LOCKED
            } else {
                NONE
            }
        );
        assert_eq!(saved.candidates.len(), 1);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
        assert_eq!(
            take_reward(&mut harness.world, player, hard),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn a_candidate_already_a_path_stays_a_candidate_and_takes_no_mark() {
        let mut harness = opened();
        let held = ExpeditionPathBin {
            path_id: 11,
            mark_id: 1,
            state: STARTED,
            ..ExpeditionPathBin::default()
        };
        let mut detail = ExpeditionDetailBin {
            paths: vec![held],
            candidates: vec![11, 12, 13, 1],
            ..ExpeditionDetailBin::default()
        };

        fetch(&mut harness.world, &mut detail);

        let placed: Vec<(u32, u32)> = detail
            .paths
            .iter()
            .map(|path| (path.path_id, path.mark_id))
            .collect();
        assert_eq!(placed.len(), 3);
        assert_eq!(placed[0], (11, 1));
        let marks: BTreeSet<u32> = placed.iter().map(|(_, mark)| *mark).collect();
        assert_eq!(marks, BTreeSet::from(EXPEDITION_MARKS));
        assert_eq!(detail.candidates, [11, 1]);
    }

    #[test]
    fn the_reward_level_follows_the_thresholds() {
        let thresholds = [60, 80];

        let levels = [-0.1, 0.0, 0.59, 0.6, 0.79, 0.8, 1.5].map(|p| reward_level(&thresholds, p));

        assert_eq!(levels, [0, 0, 0, 1, 1, 2, 2]);
        assert_eq!(reward_level(&[], 0.9), 0);
    }

    #[test]
    fn the_detail_lists_the_paths_and_the_count() {
        let mut harness = opened();
        let hard = hard_paths(&harness)[0];
        send(&mut harness, hard, &[0, 1]).unwrap();

        let info = activity_info(&harness.world, harness.player, ActivityId(EXPEDITION));
        let Some(Detail::ExpeditionInfo(detail)) = info.unwrap().detail else {
            panic!("no expedition detail");
        };

        assert_eq!(detail.expedition_count, 1);
        assert_eq!(detail.path_info_list.len(), 3);
        let started = detail
            .path_info_list
            .iter()
            .find(|info| info.path_id == hard)
            .unwrap();
        let saved = path(&harness, hard);
        assert_eq!(started.state, ExpeditionState::STARTED);
        assert_eq!(
            (started.mark_id, started.start_time),
            (saved.mark_id, secs(NOW))
        );
        assert_eq!(started.avatar_id_list, saved.avatar_ids);
        assert_eq!(started.bonus_probability, saved.bonus_probability);
    }
}
