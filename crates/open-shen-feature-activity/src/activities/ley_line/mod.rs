//! Stygian Onslaught: the season, the team confirm's checks and the clear records.

pub(crate) mod pages;
pub mod rounds;
pub mod run;

use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::{avatar, basic};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    LeyLineChallengeAvailableReliquaryNotify, LeyLineChallengeConfirmTeamReq,
    LeyLineChallengeDetailInfo, LeyLineChallengePopularAvatarNotify, LeyLineChallengeRecord,
    LeyLineChallengeResidentInfo, LeyLineChallengeSetReliquaryReq, LeyLineChallengeSetReliquaryRsp,
    LeyLineChallengeTeam, LeyLineChallengeTeamRecord, ResinCostType,
};
use open_shen_protobuf::Message;
use open_shen_resources::{
    LeyLineDropItem, LeyLineFightRow, LeyLineLevelRow, LeyLineReliquaryDropRow, LeyLineScheduleRow,
    LeyLineTables, LocalTime, NewActivityType, Table, TypeName, WatcherTriggerType,
};
use open_shen_types::{
    AvatarId, DungeonId, ItemCount, LocalWindow, Retcode, Season, SeasonRow, TimeZone, UnixMillis,
    next_season,
};
use tracing::warn;

use crate::calendar::RawActivityEntry;
use crate::dungeon_context::{ActivityDungeon, DungeonStart, opening_of_type};
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{
    LeyLineClearBin, LeyLineClearsCompBin, LeyLineDetailBin, LeyLineRoundBin, LeyLineRunBin,
    LeyLineTeamBin,
};
use crate::record::{Activities, read_detail, write_detail};
use crate::send_to;
use rounds::Rounds;

pub(crate) const KIND: ActivityKind = ActivityKind {
    // 5027 waits for `send_changes`' info, which carries the detail the client picks from.
    on_start: send_popular_avatars,
    // Silent at login, where the burst sends them; this covers a calendar landing after it.
    on_login: send_page_with_detail,
    on_daily_refresh: refresh_page,
    detail,
    ..ActivityKind::base(NewActivityType::LeyLineChallenge)
};

const DAY: Duration = Duration::from_secs(86_400);

/// Runtime only, rebuilt on spawn: the last check's season and outbreak, the next edge's timer.
#[derive(Component, Clone, Copy, Debug)]
struct SeasonWatch {
    /// Its schedule id and how often that ran before.
    season: Option<(u32, u32)>,
    outbreak: bool,
    timer: Option<TimerId>,
}

/// Runtime only: the last won fight's artifact claim, one per clear, lost with a lost fight.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct ReliquaryBlossom {
    difficulty: u32,
    taken: bool,
}

/// The fight a confirmed team entered, kept on the dungeon's scene until it settles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeyLineFight {
    /// The record a new best resends, even once the activity closed.
    pub activity: ActivityId,
    pub schedule_id: u32,
    pub difficulty: u32,
    /// Each battlefield's team, or none before one was picked.
    pub teams: Vec<Vec<AvatarId>>,
    /// The level's `LeyLineLevelConfigExcelConfigData` ids, one battlefield each.
    pub bosses: Vec<u32>,
}

/// A season of the table, its row's dates moved along when it runs again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LeyLineSeason {
    pub(crate) row: LeyLineScheduleRow,
    pub(crate) repeat: u32,
}

/// End exclusive as the tower's, so a season's last listed second (09:59:59) is in no season.
pub(crate) fn season_at<'a>(
    rows: impl IntoIterator<Item = &'a LeyLineScheduleRow>,
    zone: TimeZone,
    now: UnixMillis,
) -> Option<LeyLineSeason> {
    let rows: Vec<_> = rows.into_iter().collect();
    let season = open_shen_types::current_season(season_rows(&rows), zone, now)?;

    moved(&rows, season, zone)
}

/// The next season to begin after `now`.
fn season_after<'a>(
    rows: impl IntoIterator<Item = &'a LeyLineScheduleRow>,
    zone: TimeZone,
    now: UnixMillis,
) -> Option<LeyLineSeason> {
    let rows: Vec<_> = rows.into_iter().collect();
    let season = next_season(season_rows(&rows), zone, now)?;

    moved(&rows, season, zone)
}

fn season_rows(rows: &[&LeyLineScheduleRow]) -> impl Iterator<Item = SeasonRow> {
    rows.iter().map(|row| {
        let window = LocalWindow { begin: row.begin_time.0, end: row.end_time.0 };

        SeasonRow { id: row.schedule_id, window: Some(window) }
    })
}

fn moved(rows: &[&LeyLineScheduleRow], season: Season, zone: TimeZone) -> Option<LeyLineSeason> {
    let row = rows.iter().find(|row| row.schedule_id == season.id)?;
    let row = LeyLineScheduleRow {
        begin_time: LocalTime(zone.to_local(season.begin)),
        end_time: LocalTime(zone.to_local(season.end)),
        ..(*row).clone()
    };

    Some(LeyLineSeason { row, repeat: season.repeat })
}

/// The running season and the next one, unless `held` stands for it.
///
/// An entry with the season's id or one begun inside its window does, so an operator's wins.
pub fn season_entries(
    tables: &LeyLineTables,
    zone: TimeZone,
    now: UnixMillis,
    held: &[RawActivityEntry],
) -> Vec<RawActivityEntry> {
    let Some(activity_id) = tables.consts.iter().next().map(|row| row.activity_id) else {
        return Vec::new();
    };

    let entry = |row: &LeyLineScheduleRow| RawActivityEntry {
        id: row.schedule_id,
        ref_id: activity_id,
        begin: row.begin_time.in_zone(zone),
        end: row.end_time.in_zone(zone),
        conditions: Vec::new(),
        payload: Vec::new(),
    };
    let held: Vec<_> = held
        .iter()
        .filter(|entry| entry.ref_id == activity_id)
        .collect();

    let schedules = &tables.schedules;
    let running = season_at(schedules.iter(), zone, now);
    let next = season_after(schedules.iter(), zone, now);

    running
        .into_iter()
        .chain(next)
        .filter_map(|season| beside(entry(&season.row), season.repeat, &held))
        .collect()
}

/// The season as it opens beside the activity's own entries, `None` when one stands for it.
///
/// An entry still running at its begin delays it: the later begin would close that entry.
fn beside(
    mut season: RawActivityEntry,
    repeat: u32,
    held: &[&RawActivityEntry],
) -> Option<RawActivityEntry> {
    for held in held {
        let is_own = repeat == 0 && held.id == season.id;
        let overlaps = held.begin < season.end && season.begin <= held.end;
        let begins_inside = held.begin >= season.begin;
        if is_own || overlaps && (begins_inside || held.end >= season.end) {
            return None;
        }

        if overlaps {
            season.begin = held.end.saturating_add(Duration::from_secs(1));
        }
    }

    Some(season)
}

/// The first begin, outbreak end or second after a listed end past `now`.
///
/// A handover fires once.
pub(crate) fn next_season_edge<'a>(
    rows: impl IntoIterator<Item = &'a LeyLineScheduleRow>,
    zone: TimeZone,
    now: UnixMillis,
) -> Option<UnixMillis> {
    let rows: Vec<_> = rows.into_iter().collect();
    let running = season_at(rows.iter().copied(), zone, now);
    let next = season_after(rows, zone, now);
    let edges = running.into_iter().chain(next).flat_map(|season| {
        let row = &season.row;
        let after_end = row
            .end_time
            .in_zone(zone)
            .saturating_add(Duration::from_secs(1));
        [
            row.begin_time.in_zone(zone),
            outbreak_end(row, zone),
            after_end,
        ]
    });
    edges.filter(|&at| at > now).min()
}

/// The wiki's "Disturbance Outbreak": the season's first `outbreak_days`, the artifact claim's.
pub(crate) fn outbreak_holds(
    schedule: &LeyLineScheduleRow,
    zone: TimeZone,
    now: UnixMillis,
) -> bool {
    schedule.begin_time.in_zone(zone) <= now && now < outbreak_end(schedule, zone)
}

fn outbreak_end(schedule: &LeyLineScheduleRow, zone: TimeZone) -> UnixMillis {
    let begin = schedule.begin_time.in_zone(zone);
    begin.saturating_add(DAY * schedule.outbreak_days)
}

/// The current season's outbreak holds the wall clock.
fn outbreak_now(world: &World) -> bool {
    let zone = world.resource::<DailyRules>().timezone;
    let now = world.resource::<WallClock>().now();

    current_season(world).is_some_and(|season| outbreak_holds(&season.row, zone, now))
}

/// The pack's season at the wall clock, in the daily reset's zone.
fn current_season(world: &World) -> Option<LeyLineSeason> {
    let tables = &world.resource::<GameData>().0.activity().ley_line;
    let zone = world.resource::<DailyRules>().timezone;
    let now = world.resource::<WallClock>().now();

    season_at(tables.schedules.iter(), zone, now)
}

/// The season's level of `difficulty`, by the level row's difficulty column.
pub(crate) fn level_for<'a>(
    schedule: &LeyLineScheduleRow,
    levels: &'a Table<LeyLineLevelRow>,
    difficulty: u32,
) -> Option<&'a LeyLineLevelRow> {
    let mut season = schedule
        .level_id_list
        .iter()
        .filter_map(|id| levels.get(*id));
    season.find(|level| level.difficulty == difficulty)
}

const MAX_TEAM_SIZE: usize = 4;
/// Every this much claimed resin brings one more artifact.
const EXTRA_ARTIFACT_RESIN: u32 = 120;

/// What a difficulty's level allows of the confirmed teams.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TeamRules {
    /// One team per battlefield, so the level's boss count.
    pub(crate) max_teams: usize,
    pub(crate) exclusive_avatars: bool,
}

/// One team per battlefield, each one to four owned avatars.
///
/// No team keeps the current one.
pub(crate) fn validate_teams(
    teams: &[Vec<AvatarId>],
    rules: TeamRules,
    owned: impl Fn(AvatarId) -> bool,
) -> Result<(), Retcode> {
    if teams.len() > rules.max_teams {
        return Err(Retcode::DUNGEON_TEAM_BUILDER_TEAM_NUMBER_INVALID);
    }

    let mut fielded = BTreeSet::new();
    for team in teams {
        if team.is_empty() {
            return Err(Retcode::LEY_LINE_CHALLENGE_PICK_UP_AVATAR_NUMBER_NOT_ENOUGH);
        }

        if team.len() > MAX_TEAM_SIZE {
            return Err(Retcode::DUNGEON_TEAM_BUILDER_AVATAR_NUM_EXCEED);
        }

        let mut seen = BTreeSet::new();
        for avatar_id in team {
            let repeated = !seen.insert(*avatar_id);
            let shared = rules.exclusive_avatars && fielded.contains(avatar_id);
            if repeated || shared {
                return Err(Retcode::DUNGEON_TEAM_BUILDER_AVATAR_REPEATED);
            }
        }

        fielded.extend(seen);
    }

    if fielded.into_iter().any(|avatar_id| !owned(avatar_id)) {
        return Err(Retcode::LEY_LINE_CHALLENGE_INVALID_TEAM);
    }

    Ok(())
}

/// Keeps the faster clear of its season and difficulty, true when `clear` is a new record.
pub(crate) fn record_clear(clears: &mut Vec<LeyLineClearBin>, clear: LeyLineClearBin) -> bool {
    let same = |kept: &&mut LeyLineClearBin| {
        kept.schedule_id == clear.schedule_id && kept.difficulty == clear.difficulty
    };
    match clears.iter_mut().find(same) {
        Some(kept) if kept.cost_time_s <= clear.cost_time_s => false,
        Some(kept) => {
            *kept = clear;
            true
        }
        None => {
            clears.push(clear);
            true
        }
    }
}

/// The detail's season records: its best clear per difficulty, ascending, and the hardest one.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SeasonRecords {
    pub(crate) best: Option<LeyLineChallengeRecord>,
    pub(crate) by_difficulty: Vec<LeyLineChallengeRecord>,
}

/// The 7.2 client finds a difficulty's record by difficulty alone, so only `schedule_id`'s go.
pub(crate) fn season_records(
    clears: &[LeyLineClearBin],
    schedule_id: u32,
    record_of: impl Fn(&LeyLineClearBin) -> LeyLineChallengeRecord,
) -> SeasonRecords {
    let mut season: Vec<&LeyLineClearBin> = clears
        .iter()
        .filter(|clear| clear.schedule_id == schedule_id)
        .collect();
    season.sort_by_key(|clear| clear.difficulty);
    let by_difficulty: Vec<LeyLineChallengeRecord> = season.into_iter().map(record_of).collect();
    SeasonRecords { best: by_difficulty.last().cloned(), by_difficulty }
}

fn clear_record(world: &World, player: Entity, clear: &LeyLineClearBin) -> LeyLineChallengeRecord {
    let tables = &world.resource::<GameData>().0.activity().ley_line;

    LeyLineChallengeRecord {
        difficulty: clear.difficulty,
        schedule_id: clear.schedule_id,
        team_record_list: clear_records(world, player, clear),
        is_higher_medal: earns_higher_medal(tables, clear),
        ..LeyLineChallengeRecord::default()
    }
}

/// Dire cleared within its level's time shows the second medal.
fn earns_higher_medal(tables: &LeyLineTables, clear: &LeyLineClearBin) -> bool {
    let schedule = tables.schedules.get(clear.schedule_id);
    let level = schedule.and_then(|schedule| level_for(schedule, &tables.levels, clear.difficulty));
    let limit = level.and_then(|level| level.medal_secs.iter().copied().max());

    limit.is_some_and(|limit| clear.cost_time_s <= limit)
}

/// Its battlefields, or the whole clear's time from before they were timed apart.
fn clear_records(
    world: &World,
    player: Entity,
    clear: &LeyLineClearBin,
) -> Vec<LeyLineChallengeTeamRecord> {
    if clear.rounds.is_empty() {
        return vec![LeyLineChallengeTeamRecord {
            is_finished: true,
            cost_time: clear.cost_time_s,
            ..LeyLineChallengeTeamRecord::default()
        }];
    }

    let rounds = Rounds::from_bins(clear.rounds.len(), &clear.rounds);

    run::team_records(world, player, &rounds)
}

/// Resident info 14: the hardest difficulty cleared, this season's clears included.
pub(crate) fn unlock_value(clears: &[LeyLineClearBin]) -> u32 {
    let cleared = clears.iter().map(|clear| clear.difficulty);
    cleared.max().unwrap_or(0)
}

/// Per player, not per record: a new season's schedule opens a fresh record and drops its detail.
#[derive(Component, Clone, Debug, Default, PartialEq)]
struct LeyLineClears {
    clears: Vec<LeyLineClearBin>,
    /// The current season's battlefields, one run per difficulty.
    runs: Vec<LeyLineRunBin>,
    /// How often the season of `repeated_schedule` ran before, 0 on its own dates.
    repeat: u32,
    repeated_schedule: u32,
}

/// A season running again: its last clears count as the season's before it.
///
/// The client finds a record by schedule id alone, so the id has to be free again.
fn archive_repeated(world: &mut World, player: Entity, schedule_id: u32, repeat: u32) {
    // A player without any clear is marked too, or its first win here would count as last season's.
    let mut kept = world
        .get::<LeyLineClears>(player)
        .cloned()
        .unwrap_or_default();
    if repeat == 0 || (kept.repeated_schedule, kept.repeat) == (schedule_id, repeat) {
        return;
    }

    let before = schedule_id.saturating_sub(1);
    let again: BTreeSet<u32> = kept
        .clears
        .iter()
        .filter(|clear| clear.schedule_id == schedule_id)
        .map(|clear| clear.difficulty)
        .collect();
    kept.clears
        .retain(|clear| clear.schedule_id != before || !again.contains(&clear.difficulty));
    for clear in &mut kept.clears {
        if clear.schedule_id == schedule_id {
            clear.schedule_id = before;
        }
    }

    kept.runs.clear();
    (kept.repeated_schedule, kept.repeat) = (schedule_id, repeat);
    world.entity_mut(player).insert(kept);
}

pub(crate) fn kept_clears(world: &World, player: Entity) -> Vec<LeyLineClearBin> {
    world
        .get::<LeyLineClears>(player)
        .map(|kept| kept.clears.clone())
        .unwrap_or_default()
}

/// A save from before `LeyLineClears` keeps them on its records, which a handover drops.
pub(crate) fn migrate_clears(world: &mut World, player: Entity) {
    if world.get::<LeyLineClears>(player).is_some() {
        return;
    }

    let Some(activities) = world.get::<Activities>(player) else {
        return;
    };

    let rows = &world.resource::<GameData>().0.activity().activities;
    let ley_line = TypeName::Known(NewActivityType::LeyLineChallenge);

    let mut clears = Vec::new();
    for (activity, _) in activities.iter() {
        let of_type = rows
            .get(activity.0)
            .is_some_and(|row| row.activity_type == ley_line);
        if of_type && let Some(detail) = read_detail::<LeyLineDetailBin>(world, player, *activity) {
            clears.extend(detail.best_clears);
        }
    }

    if !clears.is_empty() {
        let kept = LeyLineClears { clears, ..LeyLineClears::default() };
        world.entity_mut(player).insert(kept);
    }
}

/// What a friend's profile shows of the player's Stygian Onslaught (`SocialDetail` 37 to 39).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeyLineProfile {
    pub schedule_id: u32,
    pub difficulty: u32,
    pub best_time_s: u32,
}

/// The latest season's hardest clear.
///
/// The 7.2 client shows it only while that season is current.
pub(crate) fn profile_record<'a>(
    clears: impl IntoIterator<Item = &'a LeyLineClearBin>,
) -> Option<LeyLineProfile> {
    let latest = clears
        .into_iter()
        .max_by_key(|clear| (clear.schedule_id, clear.difficulty))?;
    Some(LeyLineProfile {
        schedule_id: latest.schedule_id,
        difficulty: latest.difficulty,
        best_time_s: latest.cost_time_s,
    })
}

pub fn ley_line_profile(world: &World, player: Entity) -> Option<LeyLineProfile> {
    profile_record(&kept_clears(world, player))
}

/// The team confirm's checks, then one of the season's arenas at the level's revise level.
pub fn start_ley_line(
    world: &World,
    player: Entity,
    req: &LeyLineChallengeConfirmTeamReq,
    rng: &mut WorldRng,
) -> Result<DungeonStart, Retcode> {
    let not_open = Retcode::LEY_LINE_CHALLENGE_PLAY_NOT_OPEN;
    let (activity, _) =
        opening_of_type(world, player, NewActivityType::LeyLineChallenge).ok_or(not_open)?;
    let tables = &world.resource::<GameData>().0.activity().ley_line;
    let schedule = &current_season(world).ok_or(not_open)?.row;

    if popular_is_stale(&req.popular_avatar_list, &season_popular(tables, schedule)) {
        return Err(Retcode::LEY_LINE_CHALLENGE_POPULAR_AVATAR_CHANGED);
    }

    let locked = Retcode::LEY_LINE_CHALLENGE_DIFFICULTY_NOT_OPEN;
    let level = level_for(schedule, &tables.levels, req.difficulty).ok_or(locked)?;

    if !has_fights(tables, schedule, req.difficulty) {
        warn!(
            "Stygian Onslaught season {} has no opponents in this pack, so nobody can enter",
            schedule.schedule_id
        );
        return Err(not_open);
    }

    let clears = kept_clears(world, player);
    if is_locked(tables, &clears, req.difficulty) {
        return Err(locked);
    }

    let teams = teams_of(&req.team_list);
    let rules = TeamRules {
        max_teams: level.level_config_ids.len(),
        exclusive_avatars: tables
            .difficulties
            .get(req.difficulty)
            .is_some_and(|row| row.exclusive_avatars),
    };

    let owned: BTreeSet<AvatarId> = avatar::ids(world, player).into_iter().collect();
    validate_teams(&teams, rules, |avatar_id| owned.contains(&avatar_id))?;
    let dungeon_id =
        dungeon_for(tables, schedule, req.difficulty, rng).ok_or(Retcode::NOT_FOUND_CONFIG)?;

    let fight = LeyLineFight {
        activity,
        schedule_id: schedule.schedule_id,
        difficulty: req.difficulty,
        teams,
        bosses: level.level_config_ids.clone(),
    };

    Ok(DungeonStart {
        dungeon_id,
        context: ActivityDungeon::LeyLine(fight),
        revise_level: Some(level.revise_level),
    })
}

/// Below the difficulty row's threshold, or without a row, as the 7.2 client locks it.
fn is_locked(tables: &LeyLineTables, clears: &[LeyLineClearBin], difficulty: u32) -> bool {
    let Some(row) = tables.difficulties.get(difficulty) else {
        return true;
    };
    unlock_value(clears) < row.unlock_threshold
}

/// The season's popular characters from the pack, empty without its row.
fn season_popular(tables: &LeyLineTables, schedule: &LeyLineScheduleRow) -> Vec<AvatarId> {
    let row = tables.popular_avatars.get(schedule.schedule_id);
    row.map(|row| row.avatar_ids.clone()).unwrap_or_default()
}

/// An empty list passes: the client may read it from the resident info, sent without one.
pub(crate) fn popular_is_stale(sent: &[u32], current: &[AvatarId]) -> bool {
    let sent: BTreeSet<AvatarId> = sent.iter().copied().map(AvatarId).collect();
    let current: BTreeSet<AvatarId> = current.iter().copied().collect();

    !sent.is_empty() && sent != current
}

/// Avatar id 0 is an empty slot and dropped.
pub fn teams_of(teams: &[LeyLineChallengeTeam]) -> Vec<Vec<AvatarId>> {
    let team = |team: &LeyLineChallengeTeam| {
        let slots = team.slot_list.iter().filter(|slot| slot.avatar_id != 0);
        slots.map(|slot| AvatarId(slot.avatar_id)).collect()
    };
    teams.iter().map(team).collect()
}

/// One of the season's arenas at random, else the one the difficulty's row names.
pub(crate) fn dungeon_for(
    tables: &LeyLineTables,
    schedule: &LeyLineScheduleRow,
    difficulty: u32,
    rng: &mut WorldRng,
) -> Option<DungeonId> {
    let arenas: Vec<(DungeonId, u32)> = schedule
        .dungeon_list
        .iter()
        .filter_map(|id| tables.dungeons.get(*id))
        .map(|row| (row.dungeon_id, 1))
        .collect();
    let named = || tables.difficulties.get(difficulty)?.dungeon_id;

    rng.pick_weighted(&arenas).copied().or_else(named)
}

/// A pack older than the season has no row for it, and its arena would stand empty.
fn has_fights(tables: &LeyLineTables, schedule: &LeyLineScheduleRow, difficulty: u32) -> bool {
    season_fights(tables, schedule, difficulty).next().is_some()
}

fn season_fights<'a>(
    tables: &'a LeyLineTables,
    schedule: &LeyLineScheduleRow,
    difficulty: u32,
) -> impl Iterator<Item = &'a LeyLineFightRow> {
    let schedule_id = schedule.schedule_id;

    tables
        .fights
        .iter()
        .filter(move |fight| (fight.schedule_id, fight.difficulty_id) == (schedule_id, difficulty))
}

/// Kept even once the fight's activity closed, true on a new record.
fn keep_clear(
    world: &mut World,
    player: Entity,
    fight: &LeyLineFight,
    cost_time_s: u32,
    rounds: &Rounds,
) -> bool {
    let bins = rounds.to_bins();
    let team_bin = |round: &LeyLineRoundBin| LeyLineTeamBin {
        avatar_ids: round.avatar_ids.clone(),
        ..LeyLineTeamBin::default()
    };

    let clear = LeyLineClearBin {
        schedule_id: fight.schedule_id,
        difficulty: fight.difficulty,
        cost_time_s,
        teams: bins.iter().map(team_bin).collect(),
        cleared_at_ms: world.resource::<WallClock>().now().0,
        rounds: bins,
        ..LeyLineClearBin::default()
    };

    let mut kept = world
        .get::<LeyLineClears>(player)
        .cloned()
        .unwrap_or_default();
    let is_new_record = record_clear(&mut kept.clears, clear);
    if is_new_record {
        world.entity_mut(player).insert(kept);
    }

    is_new_record
}

/// Param 0 or harder (a harder clear pays the easier rewards), within param 1 s when set.
fn cleared(config: &WatcherConfig, &(difficulty, cost_time_s): &(u32, u32)) -> Option<Step> {
    let at_least = config.param(0)?;
    let limit = config.param(1).unwrap_or(0);
    let in_time = limit == 0 || cost_time_s <= limit;

    (difficulty >= at_least && in_time).then_some(Step::Add(1))
}

/// Original resin's worth of a season's artifact claims.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClaimedResin {
    pub total: u32,
}

impl ClaimedResin {
    /// The part of it that gave its extra artifacts.
    pub const fn rewarded(self) -> u32 {
        self.total - self.total % EXTRA_ARTIFACT_RESIN
    }

    /// How many extra artifacts a claim of `resin` more brings.
    pub const fn extras(self, resin: u32) -> u32 {
        (self.total - self.rewarded() + resin) / EXTRA_ARTIFACT_RESIN
    }
}

pub fn claimed_resin(world: &World, player: Entity) -> ClaimedResin {
    let opening = opening_of_type(world, player, NewActivityType::LeyLineChallenge);
    let saved =
        opening.and_then(|(activity, _)| read_detail::<LeyLineDetailBin>(world, player, activity));

    ClaimedResin {
        total: saved.map_or(0, |saved| saved.claimed_resin),
    }
}

/// A paid claim takes its clear's blossom.
///
/// Its resin, original resin's worth, moves the watcher and the season's count.
pub fn claim_paid(world: &mut World, player: Entity, resin: u32) {
    count_resin(world, player, resin);
    if let Some(mut blossom) = world.get_mut::<ReliquaryBlossom>(player) {
        blossom.taken = true;
    }
    let kind = WatcherTriggerType::LeyLineChallengeConsumeResin;
    watcher::report(world, player, kind, 0, resin);
}

fn count_resin(world: &mut World, player: Entity, resin: u32) {
    let opening = opening_of_type(world, player, NewActivityType::LeyLineChallenge);
    let Some((activity, _)) = opening else {
        return;
    };

    let mut saved = read_detail::<LeyLineDetailBin>(world, player, activity).unwrap_or_default();
    saved.claimed_resin = saved.claimed_resin.saturating_add(resin);
    write_detail(world, player, activity, &saved);
    send_info(world, player, activity);
}

/// The claim is the fight scene's: 14272 once the player left it or confirmed another fight.
pub fn end_reliquary_claim(world: &mut World, player: Entity) {
    world.entity_mut(player).remove::<ReliquaryBlossom>();
}

/// 7624: the artifact domain the claim pays from, kept on the record and resent in the detail.
pub(crate) fn on_set_reliquary(
    world: &mut World,
    ctx: &HandlerCtx,
    req: LeyLineChallengeSetReliquaryReq,
) -> LeyLineChallengeSetReliquaryRsp {
    let retcode = match set_reliquary(world, ctx.player, req.reliquary_id) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };

    LeyLineChallengeSetReliquaryRsp {
        retcode: retcode.0,
        ..LeyLineChallengeSetReliquaryRsp::default()
    }
}

/// Every `LeyLineReliquary` row counts as open: the 7.2 client gets the open list from 5027.
fn set_reliquary(world: &mut World, player: Entity, reliquary_id: u32) -> Result<(), Retcode> {
    let not_open = Retcode::LEY_LINE_CHALLENGE_PLAY_NOT_OPEN;
    let (activity, _) =
        opening_of_type(world, player, NewActivityType::LeyLineChallenge).ok_or(not_open)?;
    let tables = &world.resource::<GameData>().0.activity().ley_line;
    if tables.reliquaries.get(reliquary_id).is_none() {
        return Err(Retcode::LEY_LINE_CHALLENGE_PARAM_ERROR);
    }

    let mut detail = read_detail::<LeyLineDetailBin>(world, player, activity).unwrap_or_default();
    detail.reliquary_id = reliquary_id;
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    Ok(())
}

/// What a 22026 claim pays from: the picked domain's dungeon and its drop row, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReliquaryClaim {
    pub dungeon_id: DungeonId,
    /// `None` without a pack row, so the claim pays the domain statue's drop.
    pub drops: Option<LeyLineReliquaryDropRow>,
}

/// The claim's checks before its resin (the outbreak, the clear, then the pick) and its row.
pub fn reliquary_claim(
    world: &World,
    player: Entity,
    cost_type: ResinCostType,
) -> Result<ReliquaryClaim, Retcode> {
    let not_active = Retcode::LEY_LINE_CHALLENGE_LEY_LINE_NOT_ACTIVE;
    let (activity, _) =
        opening_of_type(world, player, NewActivityType::LeyLineChallenge).ok_or(not_active)?;
    claimable(world, player, activity)?;
    let saved = read_detail::<LeyLineDetailBin>(world, player, activity).unwrap_or_default();
    let tables = &world.resource::<GameData>().0.activity().ley_line;

    // 0 has no row, so no pick and a pick the pack has since dropped refuse alike.
    let no_pick = Retcode::LEY_LINE_CHALLENGE_PARAM_ERROR;
    let reliquary = tables.reliquaries.get(saved.reliquary_id).ok_or(no_pick)?;
    let cost_key =
        u32::try_from(cost_type.0).map_err(|_| Retcode::LEY_LINE_CHALLENGE_PARAM_ERROR)?;
    let drops = tables.reliquary_drops.get((saved.reliquary_id, cost_key));

    Ok(ReliquaryClaim {
        dungeon_id: reliquary.dungeon_id,
        drops: drops.cloned(),
    })
}

/// Does the last win still owe its artifacts?
pub fn owes_claim(world: &World, player: Entity) -> bool {
    opening_of_type(world, player, NewActivityType::LeyLineChallenge)
        .is_some_and(|(activity, _)| claimable(world, player, activity).is_ok())
}

/// The wiki's rules: during the outbreak, at the claim's level, once per clear from Hard up.
fn claimable(world: &World, player: Entity, activity: ActivityId) -> Result<(), Retcode> {
    if !outbreak_now(world) {
        return Err(Retcode::LEY_LINE_CHALLENGE_LEY_LINE_NOT_ACTIVE);
    }

    let tables = &world.resource::<GameData>().0.activity().ley_line;
    let level = tables.consts.get(activity.0);
    let level = level.map_or(0, |row| row.reliquary_player_level);
    if basic::level(world, player) < level {
        return Err(Retcode::LEY_LINE_CHALLENGE_PLAYER_LEVEL_NOT_ENOUGH);
    }

    let blossom = world.get::<ReliquaryBlossom>(player);
    let blossom = blossom.ok_or(Retcode::NOT_IN_LEY_LINE_CHALLENGE)?;
    if blossom.taken {
        return Err(Retcode::LEY_LINE_CHALLENGE_RELIQUARY_REWARD_ALREADY_TAKEN);
    }

    let row = tables.difficulties.get(blossom.difficulty);
    if !row.is_some_and(|row| row.pays_reliquary) {
        return Err(Retcode::LEY_LINE_CHALLENGE_DIFFICULTY_CANNOT_REWARD_RELIQUARY);
    }

    Ok(())
}

/// Each item lands with `weight` in `claims` odds.
///
/// `below(n)` is uniform in `0..n`.
pub fn roll_reliquary_items(
    drops: &LeyLineReliquaryDropRow,
    mut below: impl FnMut(u32) -> u32,
) -> Vec<ItemCount> {
    if drops.claims == 0 {
        return Vec::new();
    }

    let landed = drops
        .items
        .iter()
        .filter(|item| below(drops.claims) < item.weight);
    let line = |item: &LeyLineDropItem| ItemCount { item: item.item_id, count: item.count };

    landed.map(line).collect()
}

/// From the burst: the 7.2 client drops these from the login hook, sent before `PlayerDataNotify`.
pub(crate) fn notify_page_lists(world: &mut World, player: Entity) {
    if let Some((activity, _)) = opening_of_type(world, player, NewActivityType::LeyLineChallenge) {
        send_page_lists(world, player, activity);
    }
}

/// 5027 keeps no request state on the 7.2 client, so the open list goes out unasked with 8055.
fn send_page_lists(world: &mut World, player: Entity, activity: ActivityId) {
    send_popular_avatars(world, player, activity);
    send_available_reliquaries(world, player);
}

/// A calendar landing sends no info for a held record, so the detail goes before 5027.
fn send_page_with_detail(world: &mut World, player: Entity, activity: ActivityId) {
    send_popular_avatars(world, player, activity);
    send_info(world, player, activity);
    send_available_reliquaries(world, player);
}

/// A new day resends the detail too, so a season handed over since drops its records.
fn refresh_page(world: &mut World, player: Entity, activity: ActivityId) {
    send_popular_avatars(world, player, activity);
    send_info(world, player, activity);
}

/// After an info reply or notify: the 7.2 client auto-picks from 5027 once it holds the detail.
pub(crate) fn notify_reliquaries_after_info(
    world: &mut World,
    player: Entity,
    informed: &[ActivityId],
) {
    let opening = opening_of_type(world, player, NewActivityType::LeyLineChallenge);
    if opening.is_some_and(|(activity, _)| informed.contains(&activity)) {
        send_available_reliquaries(world, player);
    }
}

fn send_available_reliquaries(world: &mut World, player: Entity) {
    let notify = available_reliquaries(world);
    send_to(world, player, notify);
}

/// Every `LeyLineReliquary` row, the set 7624 accepts.
///
/// The 7.2 client sorts the list itself.
fn available_reliquaries(world: &World) -> LeyLineChallengeAvailableReliquaryNotify {
    let tables = &world.resource::<GameData>().0.activity().ley_line;

    LeyLineChallengeAvailableReliquaryNotify {
        reliquary_id_list: tables.reliquaries.iter().map(|row| row.id).collect(),
        ..LeyLineChallengeAvailableReliquaryNotify::default()
    }
}

/// The current season's list from the pack.
///
/// Empty without one, as this server pools no clears.
fn send_popular_avatars(world: &mut World, player: Entity, _: ActivityId) {
    let notify = LeyLineChallengePopularAvatarNotify {
        popular_avatar_list: run::popular_avatars(world),
        ..LeyLineChallengePopularAvatarNotify::default()
    };
    send_to(world, player, notify);
}

/// The admin offset moved either way: the season may differ, and a rewind leaves the timer early.
pub(crate) fn on_clock_shifted(world: &mut World, _: &WallClockShifted) {
    let mut watched = world.query_filtered::<Entity, With<SeasonWatch>>();
    let players: Vec<Entity> = watched.iter(world).collect();
    for player in players {
        check_season(world, player);
    }
}

/// The timer outlives a leave otherwise: `fire_due` drops it only at its edge, weeks away.
pub(crate) fn on_leaving(world: &mut World, player: Entity) {
    let timer = world
        .get::<SeasonWatch>(player)
        .and_then(|watch| watch.timer);
    if let Some(timer) = timer {
        cancel(world, timer);
    }
}

fn season_edge(world: &mut World, fired: Fired) {
    check_season(world, fired.owner);
}

/// A season handed over or an outbreak ended: 8055 and the detail again, so the page follows.
fn check_season(world: &mut World, player: Entity) {
    let Some(watch) = world.get::<SeasonWatch>(player).copied() else {
        return;
    };

    let season = current_season(world).map(|season| (season.row.schedule_id, season.repeat));
    let changed = season != watch.season || outbreak_now(world) != watch.outbreak;
    if let Some((schedule_id, repeat)) = season {
        archive_repeated(world, player, schedule_id, repeat);
    }

    if changed
        && let Some((activity, _)) =
            opening_of_type(world, player, NewActivityType::LeyLineChallenge)
    {
        refresh_page(world, player, activity);
    }

    watch_season(world, player);
}

/// Keeps the current season on the player and a wall timer at its next edge, if any.
pub(crate) fn watch_season(world: &mut World, player: Entity) {
    let old = world
        .get::<SeasonWatch>(player)
        .and_then(|watch| watch.timer);
    if let Some(old) = old {
        cancel(world, old);
    }

    let data = world.resource::<GameData>().0.clone();
    let schedules = &data.activity().ley_line.schedules;
    let zone = world.resource::<DailyRules>().timezone;
    let now = world.resource::<WallClock>().now();
    let current = season_at(schedules.iter(), zone, now);
    let season = current
        .as_ref()
        .map(|season| (season.row.schedule_id, season.repeat));
    let outbreak = current.is_some_and(|season| outbreak_holds(&season.row, zone, now));
    if let Some((schedule_id, repeat)) = season {
        archive_repeated(world, player, schedule_id, repeat);
    }

    let timer = next_season_edge(schedules.iter(), zone, now).and_then(|at| {
        let spec = TimerSpec {
            clock: Clock::Wall,
            delay: at.saturating_since(now),
            repeat: Repeat::Once,
            owner: player,
            callback: season_edge,
            payload: 0,
        };
        schedule(world, spec)
            .inspect_err(|error| warn!("Stygian Onslaught season timer not set: {error}"))
            .ok()
    });

    let watch = SeasonWatch { season, outbreak, timer };
    world.entity_mut(player).insert(watch);
}

fn resident_info(
    world: &World,
    player: Entity,
    activity: ActivityId,
) -> LeyLineChallengeResidentInfo {
    let saved = read_detail::<LeyLineDetailBin>(world, player, activity).unwrap_or_default();

    LeyLineChallengeResidentInfo {
        reliquary_id: saved.reliquary_id,
        unlock_value: unlock_value(&kept_clears(world, player)),
        ..LeyLineChallengeResidentInfo::default()
    }
}

/// The picked domain, the claim switch and the current season's records.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let clears = kept_clears(world, player);
    let season = current_season(world).map(|season| season.row.schedule_id);
    let opening = opening_of_type(world, player, NewActivityType::LeyLineChallenge);

    let records = season
        .map(|season| season_records(&clears, season, |clear| clear_record(world, player, clear)))
        .unwrap_or_default();

    let saved = read_detail::<LeyLineDetailBin>(world, player, activity).unwrap_or_default();
    let claimed = ClaimedResin { total: saved.claimed_resin };

    // The 7.2 client hides the page's whole artifact domain group while this is false.
    let detail = LeyLineChallengeDetailInfo {
        cost_resin_count: claimed.total,
        rewarded_resin_count: claimed.rewarded(),
        // Always sent: without one the 7.2 client locks every difficulty, Normal included.
        resident_info: Some(resident_info(world, player, activity)),
        is_reliquary_reward_open: opening.is_some_and(|(open, _)| open == activity)
            && outbreak_now(world),
        best_record: records.best,
        difficulty_record_list: records.by_difficulty,
        ..LeyLineChallengeDetailInfo::default()
    };

    Some(Detail::LeyLineChallengeDetailInfo(detail))
}

pub(crate) const LEY_LINE_CLEARS: PersistEntry = PersistEntry {
    tag: "feature-activity/ley-line-clears",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<LeyLineClears>(cx),
    save,
    load,
};

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let kept = cx
        .root()
        .get::<LeyLineClears>()
        .cloned()
        .unwrap_or_default();
    let bin = LeyLineClearsCompBin {
        clears: kept.clears,
        runs: kept.runs,
        repeat: kept.repeat,
        repeated_schedule_id: kept.repeated_schedule,
        ..LeyLineClearsCompBin::default()
    };
    bin.encode(out);

    Ok(())
}

/// No clear kept here leaves the store out, so the spawn moves a save's older details in.
fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = LeyLineClearsCompBin::decode(bytes)?;
    if !bin.clears.is_empty() || !bin.runs.is_empty() {
        let kept = LeyLineClears {
            clears: bin.clears,
            runs: bin.runs,
            repeat: bin.repeat,
            repeated_schedule: bin.repeated_schedule_id,
        };
        cx.world().entity_mut(root).insert(kept);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        ActivityInfoNotify, GetActivityInfoReq, LeyLineChallengeGetAvailableReliquaryReq,
        LeyLineChallengeGetPopularAvatarReq, LeyLineChallengeGetPopularAvatarRsp,
        LeyLineChallengeGetResidentInfoReq, LeyLineChallengeGetResidentInfoRsp,
        LeyLineChallengeSettleNotify, LeyLineChallengeTeamSlot,
    };
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_resources::{LeyLineDungeonRow, LeyLinePopularAvatarRow, LocalTime};
    use open_shen_types::ItemId;

    use super::rounds::RoundRecord;
    use super::run::{round_lost, round_won};
    use super::*;
    use crate::testing::*;

    fn season(schedule_id: u32, begin: &str, end: &str) -> LeyLineScheduleRow {
        LeyLineScheduleRow {
            schedule_id,
            begin_time: LocalTime::parse(begin).unwrap(),
            end_time: LocalTime::parse(end).unwrap(),
            ..LeyLineScheduleRow::default()
        }
    }

    fn current_id(now: &str) -> Option<u32> {
        let rows = [
            season(5_269_012, "2026-09-30 10:00:00", "2026-11-11 09:59:59"),
            season(5_269_013, "2026-11-11 10:00:00", "2026-12-23 09:59:59"),
        ];
        let now = LocalTime::parse(now).unwrap().in_zone(TimeZone::default());

        season_at(&rows, TimeZone::default(), now).map(|season| season.row.schedule_id)
    }

    #[test]
    fn the_season_whose_window_holds_now_is_current() {
        assert_eq!(current_id("2026-11-28 12:00:00"), Some(5_269_013));
        assert_eq!(current_id("2026-10-15 00:00:00"), Some(5_269_012));
    }

    #[test]
    fn no_season_is_current_before_the_first_or_in_the_second_between_two() {
        assert_eq!(current_id("2026-09-30 09:59:59"), None);
        assert_eq!(current_id("2026-12-23 09:59:59"), None);
    }

    #[test]
    fn a_season_opens_on_its_begin_second_and_hands_over_on_the_next() {
        assert_eq!(current_id("2026-11-11 10:00:00"), Some(5_269_013));
        assert_eq!(current_id("2026-11-11 09:59:58"), Some(5_269_012));
        assert_eq!(current_id("2026-11-11 09:59:59"), None);
    }

    fn at(local: &str) -> UnixMillis {
        LocalTime::parse(local)
            .unwrap()
            .in_zone(TimeZone::default())
    }

    #[test]
    fn the_next_season_edge_is_a_begin_or_the_second_after_a_listed_end() {
        let rows = [
            season(5_269_012, "2026-09-30 10:00:00", "2026-11-11 09:59:59"),
            season(5_269_013, "2026-11-11 10:00:00", "2026-12-23 09:59:59"),
        ];
        let edge = |now| next_season_edge(&rows, TimeZone::default(), at(now));

        assert_eq!(edge("2026-01-01 00:00:00"), Some(at("2026-09-30 10:00:00")));
        assert_eq!(edge("2026-11-01 00:00:00"), Some(at("2026-11-11 10:00:00")));
        assert_eq!(edge("2026-11-11 09:59:59"), Some(at("2026-11-11 10:00:00")));
        assert_eq!(edge("2026-12-23 09:59:59"), Some(at("2026-12-23 10:00:00")));
        assert_eq!(edge("2026-12-23 10:00:00"), Some(at("2027-02-03 10:00:00")));

        let outbreak = LeyLineScheduleRow { outbreak_days: 10, ..rows[1].clone() };
        let edge = |now| next_season_edge([&outbreak], TimeZone::default(), at(now));
        assert_eq!(edge("2026-11-12 00:00:00"), Some(at("2026-11-21 10:00:00")));
        assert_eq!(edge("2026-11-21 10:00:00"), Some(at("2026-12-23 10:00:00")));
    }

    fn calendar_entry(id: u32, ref_id: u32, begin: &str, end: &str) -> RawActivityEntry {
        RawActivityEntry {
            id,
            ref_id,
            begin: at(begin),
            end: at(end),
            conditions: Vec::new(),
            payload: Vec::new(),
        }
    }

    fn season_tables() -> LeyLineTables {
        let seasons = vec![
            season(5_269_012, "2026-09-30 10:00:00", "2026-11-11 09:59:59"),
            season(5_269_013, "2026-11-11 10:00:00", "2026-12-23 09:59:59"),
            season(5_269_014, "2026-12-23 10:00:00", "2027-02-03 09:59:59"),
        ];

        LeyLineTables {
            schedules: Table::from_rows("seasons", seasons).unwrap(),
            ..ley_line_tables()
        }
    }

    fn missing_seasons(now: &str, held: &[RawActivityEntry]) -> Vec<RawActivityEntry> {
        season_entries(&season_tables(), TimeZone::default(), at(now), held)
    }

    #[test]
    fn the_seasons_the_calendar_leaves_out_open_on_their_table_windows() {
        let missing = missing_seasons("2026-11-28 12:00:00", &[]);

        let thirteenth = calendar_entry(
            5_269_013,
            LEY_LINE,
            "2026-11-11 10:00:00",
            "2026-12-23 09:59:59",
        );
        let fourteenth = calendar_entry(
            5_269_014,
            LEY_LINE,
            "2026-12-23 10:00:00",
            "2027-02-03 09:59:59",
        );
        assert_eq!(missing, [thirteenth, fourteenth]);
    }

    #[test]
    fn past_the_table_the_last_season_runs_again_whatever_ended_entry_has_its_id() {
        let ended = calendar_entry(
            5_269_014,
            LEY_LINE,
            "2026-12-23 10:00:00",
            "2027-02-03 09:59:59",
        );

        let missing = missing_seasons("2027-02-10 12:00:00", &[ended]);

        let again = |begin, end| calendar_entry(5_269_014, LEY_LINE, begin, end);
        let repeats = [
            again("2027-02-03 10:00:00", "2027-03-17 09:59:59"),
            again("2027-03-17 10:00:00", "2027-04-28 09:59:59"),
        ];
        assert_eq!(missing, repeats);
    }

    #[test]
    fn a_calendar_entry_of_the_season_or_inside_its_window_stands_for_it() {
        let ended = calendar_entry(
            5_269_013,
            LEY_LINE,
            "2026-11-11 10:00:00",
            "2026-11-12 10:00:00",
        );
        let own_id = calendar_entry(1, LEY_LINE, "2027-01-01 00:00:00", "2027-01-02 00:00:00");
        let other = calendar_entry(2, 5072, "2026-11-11 10:00:00", "2027-02-03 09:59:59");
        let ids = |held: &[RawActivityEntry]| {
            let missing = missing_seasons("2026-11-28 12:00:00", held);
            missing.iter().map(|entry| entry.id).collect::<Vec<_>>()
        };

        assert_eq!(ids(std::slice::from_ref(&ended)), [5_269_014]);
        assert_eq!(ids(&[own_id]), [5_269_013]);
        assert_eq!(ids(&[other]), [5_269_013, 5_269_014]);
    }

    #[test]
    fn a_season_opens_the_second_after_an_entry_that_still_runs_at_its_begin() {
        // The pack's own row, dated for a server five hours behind this one.
        let held = calendar_entry(
            5_269_014,
            LEY_LINE,
            "2026-12-23 15:00:00",
            "2027-02-03 14:59:59",
        );
        let missing = |now: &str| missing_seasons(now, std::slice::from_ref(&held));

        let again = |begin, end| calendar_entry(5_269_014, LEY_LINE, begin, end);
        let delayed = again("2027-02-03 15:00:00", "2027-03-17 09:59:59");
        let after = again("2027-03-17 10:00:00", "2027-04-28 09:59:59");
        assert_eq!(
            missing("2027-01-10 12:00:00"),
            std::slice::from_ref(&delayed)
        );
        assert_eq!(
            missing("2027-02-03 12:00:00"),
            [delayed.clone(), after.clone()]
        );
        assert_eq!(missing("2027-02-10 12:00:00"), [delayed, after]);
    }

    #[test]
    fn the_outbreak_holds_for_the_season_first_days() {
        let schedule = LeyLineScheduleRow {
            outbreak_days: 10,
            ..season(5_269_013, "2026-11-11 10:00:00", "2026-12-23 09:59:59")
        };

        let holds = |now| outbreak_holds(&schedule, TimeZone::default(), at(now));

        assert!(!holds("2026-11-11 09:59:59"));
        assert!(holds("2026-11-11 10:00:00"));
        assert!(holds("2026-11-21 09:59:59"));
        assert!(!holds("2026-11-21 10:00:00"));
    }

    #[test]
    fn a_level_is_found_by_its_difficulty_among_the_season_levels() {
        let level = |id, difficulty| LeyLineLevelRow {
            id,
            difficulty,
            revise_level: 39,
            ..LeyLineLevelRow::default()
        };

        let levels = Table::from_rows(
            "levels",
            vec![level(101_301, 1), level(101_306, 6), level(100_102, 2)],
        )
        .unwrap();
        let schedule = LeyLineScheduleRow {
            level_id_list: vec![101_301, 101_306],
            ..LeyLineScheduleRow::default()
        };

        let id = |difficulty| level_for(&schedule, &levels, difficulty).map(|level| level.id);
        assert_eq!(id(1), Some(101_301));
        assert_eq!(id(6), Some(101_306));
        assert_eq!(id(2), None);
        assert_eq!(id(7), None);
    }

    fn team(ids: &[u32]) -> Vec<AvatarId> {
        ids.iter().copied().map(AvatarId).collect()
    }

    #[test]
    fn owned_unrepeated_teams_pass_and_no_team_keeps_the_current_one() {
        let owned = |id: AvatarId| id.0 < 20;
        let validate_teams = |teams: &[Vec<AvatarId>]| validate_teams(teams, SHARED, owned);
        assert_eq!(validate_teams(&[team(&[1, 2]), team(&[1, 3])]), Ok(()));
        assert_eq!(validate_teams(&[]), Ok(()));
    }

    const SHARED: TeamRules = TeamRules { max_teams: 3, exclusive_avatars: false };

    #[test]
    fn more_teams_than_battlefields_are_refused() {
        let owned = |id: AvatarId| id.0 < 20;
        let teams = [team(&[1]), team(&[2]), team(&[3]), team(&[4])];

        let refused = validate_teams(&teams, SHARED, owned);
        let three = validate_teams(&teams[..3], SHARED, owned);

        assert_eq!(
            refused,
            Err(Retcode::DUNGEON_TEAM_BUILDER_TEAM_NUMBER_INVALID)
        );
        assert_eq!(three, Ok(()));
    }

    #[test]
    fn an_exclusive_difficulty_refuses_a_character_in_two_teams() {
        let owned = |id: AvatarId| id.0 < 20;
        let exclusive = TeamRules { exclusive_avatars: true, ..SHARED };
        let teams = [team(&[1, 2]), team(&[3, 1])];

        let refused = validate_teams(&teams, exclusive, owned);
        let apart = validate_teams(&[team(&[1, 2]), team(&[3, 4])], exclusive, owned);

        assert_eq!(refused, Err(Retcode::DUNGEON_TEAM_BUILDER_AVATAR_REPEATED));
        assert_eq!(apart, Ok(()));
    }

    #[test]
    fn a_repeated_unowned_empty_or_oversized_team_is_refused() {
        let owned = |id: AvatarId| id.0 < 20;
        let validate_teams = |teams: &[Vec<AvatarId>]| validate_teams(teams, SHARED, owned);

        let repeated = validate_teams(&[team(&[1, 2, 1])]);
        assert_eq!(repeated, Err(Retcode::DUNGEON_TEAM_BUILDER_AVATAR_REPEATED));

        let unowned = validate_teams(&[team(&[1, 21])]);
        assert_eq!(unowned, Err(Retcode::LEY_LINE_CHALLENGE_INVALID_TEAM));

        let short = validate_teams(&[team(&[1]), team(&[])]);
        assert_eq!(
            short,
            Err(Retcode::LEY_LINE_CHALLENGE_PICK_UP_AVATAR_NUMBER_NOT_ENOUGH)
        );

        let oversized = validate_teams(&[team(&[1, 2, 3, 4, 5])]);
        assert_eq!(
            oversized,
            Err(Retcode::DUNGEON_TEAM_BUILDER_AVATAR_NUM_EXCEED)
        );
        assert_eq!(validate_teams(&[team(&[1, 2, 3, 4])]), Ok(()));
    }

    fn clear(schedule_id: u32, difficulty: u32, cost_time_s: u32) -> LeyLineClearBin {
        LeyLineClearBin {
            schedule_id,
            difficulty,
            cost_time_s,
            ..LeyLineClearBin::default()
        }
    }

    fn best(clears: &[LeyLineClearBin]) -> Vec<(u32, u32, u32)> {
        let row =
            |clear: &LeyLineClearBin| (clear.schedule_id, clear.difficulty, clear.cost_time_s);
        clears.iter().map(row).collect()
    }

    #[test]
    fn the_first_and_any_faster_clear_are_new_records_and_a_slower_one_is_not() {
        let mut clears = Vec::new();

        assert!(record_clear(&mut clears, clear(13, 1, 90)));
        assert!(!record_clear(&mut clears, clear(13, 1, 120)));
        assert!(!record_clear(&mut clears, clear(13, 1, 90)));
        assert!(record_clear(&mut clears, clear(13, 1, 60)));

        assert_eq!(best(&clears), [(13, 1, 60)]);
    }

    #[test]
    fn another_difficulty_or_season_keeps_its_own_record() {
        let mut clears = Vec::new();

        record_clear(&mut clears, clear(13, 1, 60));
        assert!(record_clear(&mut clears, clear(13, 2, 120)));
        assert!(record_clear(&mut clears, clear(12, 1, 150)));

        assert_eq!(best(&clears), [(13, 1, 60), (13, 2, 120), (12, 1, 150)]);
    }

    fn record(difficulty: u32, cost_time: u32) -> LeyLineChallengeRecord {
        let team_record = LeyLineChallengeTeamRecord {
            is_finished: true,
            cost_time,
            ..LeyLineChallengeTeamRecord::default()
        };
        LeyLineChallengeRecord {
            difficulty,
            schedule_id: 13,
            team_record_list: vec![team_record],
            ..LeyLineChallengeRecord::default()
        }
    }

    fn whole_time(clear: &LeyLineClearBin) -> LeyLineChallengeRecord {
        record(clear.difficulty, clear.cost_time_s)
    }

    #[test]
    fn only_a_clear_within_its_level_s_time_earns_the_second_medal() {
        let level = |id, difficulty, medal_secs| LeyLineLevelRow {
            id,
            difficulty,
            medal_secs: vec![medal_secs],
            ..LeyLineLevelRow::default()
        };
        let schedule = LeyLineScheduleRow {
            schedule_id: 13,
            level_id_list: vec![5, 6],
            ..LeyLineScheduleRow::default()
        };
        let tables = LeyLineTables {
            schedules: Table::from_rows("seasons", vec![schedule]).unwrap(),
            levels: Table::from_rows("levels", vec![level(5, 5, 0), level(6, 6, 180)]).unwrap(),
            ..LeyLineTables::default()
        };

        assert!(earns_higher_medal(&tables, &clear(13, 6, 180)));
        assert!(!earns_higher_medal(&tables, &clear(13, 6, 181)));
        assert!(!earns_higher_medal(&tables, &clear(13, 5, 60)));
        assert!(!earns_higher_medal(&tables, &clear(12, 6, 60)));
    }

    #[test]
    fn the_season_records_list_each_difficulty_and_the_hardest_of_that_season() {
        let clears = [clear(13, 3, 150), clear(12, 6, 50), clear(13, 1, 90)];
        let records = season_records(&clears, 13, whole_time);
        let expected = SeasonRecords {
            best: Some(record(3, 150)),
            by_difficulty: vec![record(1, 90), record(3, 150)],
        };
        assert_eq!(records, expected);
    }

    #[test]
    fn a_season_without_a_clear_has_no_record() {
        assert_eq!(
            season_records(&[clear(12, 6, 50)], 13, whole_time),
            SeasonRecords::default()
        );
    }

    #[test]
    fn the_unlock_value_is_the_hardest_difficulty_cleared_in_any_season() {
        let clears = [clear(13, 2, 90), clear(12, 5, 60), clear(13, 3, 150)];

        assert_eq!(unlock_value(&clears), 5);
        assert_eq!(unlock_value(&clears[..1]), 2);
        assert_eq!(unlock_value(&[]), 0);
    }

    #[test]
    fn the_profile_shows_the_latest_season_hardest_clear_with_its_time() {
        let clears = [
            clear(12, 6, 70),
            clear(13, 2, 120),
            clear(13, 4, 150),
            clear(13, 1, 60),
        ];
        let profile = profile_record(&clears);
        let expected = LeyLineProfile { schedule_id: 13, difficulty: 4, best_time_s: 150 };
        assert_eq!(profile, Some(expected));
    }

    #[test]
    fn no_clear_shows_no_profile_record() {
        assert_eq!(profile_record(&[]), None);
    }

    fn confirm(
        difficulty: u32,
        teams: &[&[u32]],
        popular: &[u32],
    ) -> LeyLineChallengeConfirmTeamReq {
        let slot = |avatar_id: &u32| LeyLineChallengeTeamSlot {
            avatar_id: *avatar_id,
            ..LeyLineChallengeTeamSlot::default()
        };
        let team = |ids: &&[u32]| LeyLineChallengeTeam {
            slot_list: ids.iter().map(slot).collect(),
            ..LeyLineChallengeTeam::default()
        };
        LeyLineChallengeConfirmTeamReq {
            popular_avatar_list: popular.to_vec(),
            difficulty,
            team_list: teams.iter().map(team).collect(),
            ..LeyLineChallengeConfirmTeamReq::default()
        }
    }

    fn start(
        harness: &Harness,
        req: &LeyLineChallengeConfirmTeamReq,
    ) -> Result<DungeonStart, Retcode> {
        let mut rng = WorldRng::from_seed(1);

        start_ley_line(&harness.world, harness.player, req, &mut rng)
    }

    /// `LEY_LINE` open with `tables` in place of the fixture's, everything sent so far dropped.
    fn opened_with(tables: LeyLineTables) -> Harness {
        let mut harness = Harness::with_ley_line(tables);
        harness.apply_next(vec![month(1, LEY_LINE)]);
        harness.sent();

        harness
    }

    #[test]
    fn a_confirm_enters_the_season_dungeon_at_the_level_revise_level() {
        let harness = Harness::open(LEY_LINE);

        let start = start(&harness, &confirm(6, &[], &[])).unwrap();

        assert_eq!(start.dungeon_id, LEY_LINE_DUNGEON);
        assert_eq!(start.revise_level, Some(109));
        let fight = LeyLineFight {
            activity: ActivityId(LEY_LINE),
            schedule_id: LEY_LINE_SEASON,
            difficulty: 6,
            teams: Vec::new(),
            bosses: vec![1_013_041, 1_006_043, 1_008_041],
        };

        assert_eq!(start.context, ActivityDungeon::LeyLine(fight));
    }

    #[test]
    fn a_season_without_arenas_enters_the_dungeon_the_difficulty_row_names() {
        let mut tables = ley_line_tables();
        tables.dungeons = Table::default();
        let harness = opened_with(tables);

        let start = start(&harness, &confirm(1, &[], &[])).unwrap();
        assert_eq!(start.dungeon_id, LEY_LINE_DIFFICULTY_DUNGEON);
        assert_eq!(start.revise_level, Some(39));
    }

    #[test]
    fn empty_slots_are_dropped_before_the_team_checks() {
        let harness = Harness::open(LEY_LINE);
        let refused = start(&harness, &confirm(1, &[&[0, 0]], &[])).unwrap_err();
        assert_eq!(
            refused,
            Retcode::LEY_LINE_CHALLENGE_PICK_UP_AVATAR_NUMBER_NOT_ENOUGH
        );
    }

    #[test]
    fn a_confirm_is_refused_while_the_activity_is_open_but_no_season_holds_now() {
        let mut tables = ley_line_tables();
        let later = season(
            LEY_LINE_SEASON,
            "2027-01-06 10:00:00",
            "2027-02-17 09:59:59",
        );
        tables.schedules = Table::from_rows("ley line schedules", vec![later]).unwrap();
        let harness = opened_with(tables);

        let refused = start(&harness, &confirm(1, &[], &[])).unwrap_err();

        assert_eq!(refused, Retcode::LEY_LINE_CHALLENGE_PLAY_NOT_OPEN);
    }

    #[test]
    fn a_confirm_is_refused_as_not_open_without_a_fight_for_the_season() {
        let mut tables = ley_line_tables();
        let last_season = LeyLineFightRow {
            schedule_id: LEY_LINE_SEASON - 1,
            difficulty_id: 1,
            ..LeyLineFightRow::default()
        };
        tables.fights = Table::from_rows("ley line fights", vec![last_season]).unwrap();
        let harness = opened_with(tables);

        let refused = start(&harness, &confirm(1, &[], &[])).unwrap_err();

        assert_eq!(refused, Retcode::LEY_LINE_CHALLENGE_PLAY_NOT_OPEN);
    }

    #[test]
    fn a_confirm_at_a_difficulty_without_its_row_is_refused_as_the_client_locks_it() {
        let mut tables = ley_line_tables();
        tables.difficulties = Table::default();
        let harness = opened_with(tables);

        let refused = start(&harness, &confirm(6, &[], &[])).unwrap_err();

        assert_eq!(refused, Retcode::LEY_LINE_CHALLENGE_DIFFICULTY_NOT_OPEN);
    }

    #[test]
    fn a_confirm_with_no_dungeon_configured_is_refused_last() {
        let mut tables = ley_line_tables();
        tables.dungeons = Table::default();
        let harness = opened_with(tables);

        let no_dungeon = start(&harness, &confirm(6, &[], &[])).unwrap_err();
        let unowned = start(&harness, &confirm(6, &[&[10_000_099]], &[])).unwrap_err();

        assert_eq!(no_dungeon, Retcode::NOT_FOUND_CONFIG);
        assert_eq!(unowned, Retcode::LEY_LINE_CHALLENGE_INVALID_TEAM);
    }

    #[test]
    fn the_first_refusal_in_plan_order_wins() {
        let harness = Harness::open(LEY_LINE);
        let closed = Harness::open(BANNER);

        let refused = |harness: &Harness, req| start(harness, &req).unwrap_err();
        let stale = [10_000_089];
        let unowned: &[&[u32]] = &[&[10_000_099]];
        assert_eq!(
            refused(&closed, confirm(3, unowned, &stale)),
            Retcode::LEY_LINE_CHALLENGE_PLAY_NOT_OPEN
        );
        assert_eq!(
            refused(&harness, confirm(3, unowned, &stale)),
            Retcode::LEY_LINE_CHALLENGE_POPULAR_AVATAR_CHANGED
        );
        assert_eq!(
            refused(&harness, confirm(3, unowned, &[])),
            Retcode::LEY_LINE_CHALLENGE_DIFFICULTY_NOT_OPEN
        );
    }

    #[test]
    fn a_confirm_is_refused_when_closed_stale_or_at_a_missing_difficulty() {
        let harness = Harness::open(LEY_LINE);
        let closed = Harness::open(BANNER);

        let refused = |harness: &Harness, req| start(harness, &req).unwrap_err();
        assert_eq!(
            refused(&closed, confirm(1, &[], &[])),
            Retcode::LEY_LINE_CHALLENGE_PLAY_NOT_OPEN
        );
        assert_eq!(
            refused(&harness, confirm(1, &[], &[10_000_089])),
            Retcode::LEY_LINE_CHALLENGE_POPULAR_AVATAR_CHANGED
        );
        assert_eq!(
            refused(&harness, confirm(3, &[], &[])),
            Retcode::LEY_LINE_CHALLENGE_DIFFICULTY_NOT_OPEN
        );
        assert_eq!(
            refused(&harness, confirm(1, &[&[10_000_099]], &[])),
            Retcode::LEY_LINE_CHALLENGE_INVALID_TEAM
        );
    }

    fn fight(difficulty: u32) -> LeyLineFight {
        LeyLineFight {
            activity: ActivityId(LEY_LINE),
            schedule_id: LEY_LINE_SEASON,
            difficulty,
            teams: vec![team(&[10_000_002, 10_000_003])],
            bosses: vec![1_013_041],
        }
    }

    /// A one-battlefield challenge won, so its one win clears it.
    fn won(harness: &mut Harness, difficulty: u32, cost_time_s: u32) {
        won_in(harness, LEY_LINE_SEASON, difficulty, cost_time_s);
    }

    fn won_in(harness: &mut Harness, schedule_id: u32, difficulty: u32, cost_time_s: u32) {
        let player = harness.player;
        let fight = LeyLineFight { schedule_id, ..fight(difficulty) };
        let record = RoundRecord { cost_time_s, ..RoundRecord::default() };
        round_won(&mut harness.world, player, &fight, 1, &record);
        harness.settle();
    }

    fn lost(harness: &mut Harness, difficulty: u32) {
        let player = harness.player;
        round_lost(&mut harness.world, player, &fight(difficulty), 1);
        harness.settle();
    }

    /// (`is_succ`, `is_new_record`, difficulty, the records' summed time) of each settle notify.
    fn settles(harness: &mut Harness) -> Vec<(bool, bool, u32, u32)> {
        let row = |notify: &LeyLineChallengeSettleNotify| {
            let times = notify.team_record_list.iter();
            (
                notify.is_succ,
                notify.is_new_record,
                notify.difficulty,
                times.map(|record| record.cost_time).sum(),
            )
        };
        harness
            .sent_of::<LeyLineChallengeSettleNotify>()
            .iter()
            .map(row)
            .collect()
    }

    #[test]
    fn a_confirm_stays_locked_until_a_clear_of_any_season_reaches_its_threshold() {
        let mut harness = Harness::open(LEY_LINE);
        let mut past = Harness::open(LEY_LINE);
        let fourth =
            |harness: &Harness| start(harness, &confirm(4, &[], &[])).map(|start| start.dungeon_id);
        let locked = Err(Retcode::LEY_LINE_CHALLENGE_DIFFICULTY_NOT_OPEN);

        assert_eq!(fourth(&harness), locked);
        won_in(&mut harness, LEY_LINE_SEASON - 1, 2, 90);
        won(&mut harness, 2, 90);
        assert_eq!(fourth(&harness), locked);

        let unowned = start(&harness, &confirm(4, &[&[10_000_099]], &[]));
        assert_eq!(unowned.map(|start| start.dungeon_id), locked);
        won(&mut harness, 3, 90);
        won_in(&mut past, LEY_LINE_SEASON - 1, 3, 60);

        assert_eq!(fourth(&harness), Ok(LEY_LINE_DUNGEON));
        assert_eq!(fourth(&past), Ok(LEY_LINE_DUNGEON));
    }

    #[test]
    fn every_120_claimed_resin_brings_one_extra_artifact_and_shows_in_the_detail() {
        let mut harness = Harness::open(LEY_LINE);
        let player = harness.player;
        let extra = |harness: &Harness, resin| claimed_resin(&harness.world, player).extras(resin);

        claim_paid(&mut harness.world, player, 80);
        let short = extra(&harness, 20);
        let reached = extra(&harness, 60);
        claim_paid(&mut harness.world, player, 60);
        let after = extra(&harness, 60);

        assert_eq!((short, reached, after), (0, 1, 0));
        let detail = detail_info(&harness);
        assert_eq!(
            (detail.cost_resin_count, detail.rewarded_resin_count),
            (140, 120)
        );
    }

    #[test]
    fn a_confirm_from_menacing_up_refuses_a_character_in_two_teams_or_a_fourth_team() {
        let mut harness = Harness::open(LEY_LINE);
        won_in(&mut harness, LEY_LINE_SEASON - 1, 3, 90);
        let refused = |difficulty, teams: &[&[u32]]| {
            start(&harness, &confirm(difficulty, teams, &[])).map(|start| start.dungeon_id)
        };

        // The harness player owns no character, so a team that passes the rest reads unowned.
        let shared: &[&[u32]] = &[&[10_000_002], &[10_000_002, 10_000_003]];
        let four: &[&[u32]] = &[&[10_000_002], &[10_000_003], &[10_000_002], &[10_000_003]];

        let repeated = Err(Retcode::DUNGEON_TEAM_BUILDER_AVATAR_REPEATED);
        assert_eq!(refused(4, shared), repeated);

        let unowned = Err(Retcode::LEY_LINE_CHALLENGE_INVALID_TEAM);
        assert_eq!(refused(1, shared), unowned);

        let too_many = Err(Retcode::DUNGEON_TEAM_BUILDER_TEAM_NUMBER_INVALID);
        assert_eq!(refused(1, four), too_many);
    }

    #[test]
    fn a_clear_moves_the_watchers_of_its_difficulty_and_easier_ones_within_their_time() {
        let mut harness = Harness::open(LEY_LINE);
        let cur = |harness: &Harness| {
            [LEY_LINE_HARD_WATCHER, LEY_LINE_TIMED_WATCHER].map(|id| harness.watcher_cur(id))
        };

        won(&mut harness, 1, 60);
        assert_eq!(cur(&harness), [0, 0]);
        won(&mut harness, 6, 200);
        assert_eq!(cur(&harness), [1, 0]);
        won(&mut harness, 6, 180);
        assert_eq!(cur(&harness), [1, 1]);
    }

    #[test]
    fn claimed_resin_adds_up_on_the_resin_watcher() {
        let mut harness = Harness::open(LEY_LINE);
        let player = harness.player;

        claim_paid(&mut harness.world, player, 20);
        claim_paid(&mut harness.world, player, 60);
        harness.settle();

        assert_eq!(harness.watcher_cur(LEY_LINE_RESIN_WATCHER), 80);
    }

    #[test]
    fn a_won_fight_settles_with_its_time_and_keeps_the_best_through_a_relog() {
        let mut harness = Harness::open(LEY_LINE);

        won(&mut harness, 1, 90);
        won(&mut harness, 1, 120);
        assert_eq!(
            settles(&mut harness),
            [(true, true, 1, 90), (true, false, 1, 90)]
        );
        harness.relog();
        won(&mut harness, 1, 100);

        assert_eq!(settles(&mut harness), [(true, false, 1, 90)]);
    }

    #[test]
    fn a_lost_fight_settles_unsuccessful_and_keeps_nothing() {
        let mut harness = Harness::open(LEY_LINE);
        lost(&mut harness, 1);
        won(&mut harness, 1, 120);
        assert_eq!(
            settles(&mut harness),
            [(false, false, 1, 0), (true, true, 1, 120)]
        );
    }

    #[test]
    fn a_fight_won_after_the_activity_closed_still_settles_and_keeps_its_clear() {
        let mut harness = Harness::open(LEY_LINE);
        harness.advance_to(UnixMillis(BEGIN.0 + 31 * DAY_MS));
        harness.sent();

        won(&mut harness, 1, 120);
        won(&mut harness, 1, 150);

        assert_eq!(
            settles(&mut harness),
            [(true, true, 1, 120), (true, false, 1, 120)]
        );
    }

    #[test]
    fn the_profile_reads_the_kept_clears_after_the_activity_closed() {
        let mut harness = Harness::open(LEY_LINE);
        let profile = |harness: &Harness| ley_line_profile(&harness.world, harness.player);
        assert_eq!(profile(&harness), None);

        won(&mut harness, 1, 90);
        harness.advance_to(UnixMillis(BEGIN.0 + 31 * DAY_MS));

        let expected = LeyLineProfile {
            schedule_id: LEY_LINE_SEASON,
            difficulty: 1,
            best_time_s: 90,
        };

        assert_eq!(profile(&harness), Some(expected));
    }

    fn popular_row(schedule_id: u32, avatar_ids: &[u32]) -> LeyLinePopularAvatarRow {
        LeyLinePopularAvatarRow {
            schedule_id,
            avatar_ids: avatar_ids.iter().copied().map(AvatarId).collect(),
        }
    }

    fn with_popular(rows: Vec<LeyLinePopularAvatarRow>) -> Harness {
        let mut tables = ley_line_tables();
        tables.popular_avatars = Table::from_rows("ley line popular", rows).unwrap();

        opened_with(tables)
    }

    #[test]
    fn a_sent_popular_list_is_stale_unless_it_holds_the_same_characters() {
        let current = [AvatarId(10_000_089), AvatarId(10_000_096)];

        assert!(!popular_is_stale(&[10_000_096, 10_000_089], &current));
        assert!(!popular_is_stale(&[], &[]));
        assert!(!popular_is_stale(&[], &current));
        assert!(popular_is_stale(&[10_000_089], &current));
        assert!(popular_is_stale(&[10_000_089], &[]));
    }

    #[test]
    fn a_confirm_carrying_the_season_popular_list_or_none_passes_and_another_is_stale() {
        let harness = with_popular(vec![
            popular_row(LEY_LINE_SEASON, &[10_000_089, 10_000_096]),
            popular_row(LEY_LINE_SEASON - 1, &[10_000_002]),
        ]);

        let current = start(&harness, &confirm(1, &[], &[10_000_096, 10_000_089]));
        let none = start(&harness, &confirm(1, &[], &[]));
        let past = start(&harness, &confirm(1, &[], &[10_000_002])).unwrap_err();

        assert!(current.is_ok());
        assert!(none.is_ok());
        assert_eq!(past, Retcode::LEY_LINE_CHALLENGE_POPULAR_AVATAR_CHANGED);
    }

    fn login_burst_of<M: TryFrom<Packet>>(harness: &mut Harness) -> Vec<M> {
        harness.login();
        let burst = harness.burst().into_iter();

        burst
            .filter_map(|packet| M::try_from(packet).ok())
            .collect()
    }

    #[test]
    fn the_login_burst_sends_the_current_season_popular_list() {
        let mut harness = with_popular(vec![
            popular_row(LEY_LINE_SEASON - 1, &[10_000_002]),
            popular_row(LEY_LINE_SEASON, &[10_000_089, 10_000_096]),
        ]);
        let sent = login_burst_of::<LeyLineChallengePopularAvatarNotify>(&mut harness);
        let expected = LeyLineChallengePopularAvatarNotify {
            popular_avatar_list: vec![10_000_089, 10_000_096],
            ..LeyLineChallengePopularAvatarNotify::default()
        };
        assert_eq!(sent, [expected]);
    }

    fn season_popular_notify() -> LeyLineChallengePopularAvatarNotify {
        LeyLineChallengePopularAvatarNotify {
            popular_avatar_list: vec![10_000_089, 10_000_096],
            ..LeyLineChallengePopularAvatarNotify::default()
        }
    }

    #[test]
    fn the_daily_refresh_sends_the_current_season_popular_list_again() {
        let row = popular_row(LEY_LINE_SEASON, &[10_000_089, 10_000_096]);
        let mut harness = with_popular(vec![row]);

        harness.advance_to(UnixMillis(NOW.0 + DAY_MS));

        let sent = harness.sent_of::<LeyLineChallengePopularAvatarNotify>();
        assert_eq!(sent, [season_popular_notify()]);
    }

    #[test]
    fn an_activity_opening_mid_session_sends_the_season_popular_list() {
        let mut tables = ley_line_tables();
        let row = popular_row(LEY_LINE_SEASON, &[10_000_089, 10_000_096]);
        tables.popular_avatars = Table::from_rows("ley line popular", vec![row]).unwrap();

        let mut harness = Harness::with_ley_line(tables);
        harness.apply_next(vec![month(1, BANNER)]);
        harness.sent();

        harness.apply_next(vec![month(1, BANNER), month(2, LEY_LINE)]);

        let sent = harness.sent_of::<LeyLineChallengePopularAvatarNotify>();
        assert_eq!(sent, [season_popular_notify()]);
    }

    #[test]
    fn a_confirm_enters_any_of_the_season_s_arenas() {
        let arena = |id, dungeon_id| LeyLineDungeonRow { id, dungeon_id };
        let arenas = [LEY_LINE_DUNGEON, DungeonId(20_001)];
        let mut tables = ley_line_tables();
        let schedule = tables.schedules.iter().next().cloned().unwrap();
        let schedule = LeyLineScheduleRow { dungeon_list: vec![1, 2], ..schedule };
        tables.dungeons = Table::from_rows(
            "ley line dungeons",
            vec![arena(1, arenas[0]), arena(2, arenas[1])],
        )
        .unwrap();
        let mut rng = WorldRng::from_seed(1);

        let entered: BTreeSet<_> = (0..50)
            .filter_map(|_| dungeon_for(&tables, &schedule, 1, &mut rng))
            .collect();

        assert_eq!(entered, BTreeSet::from(arenas));
    }

    #[test]
    fn the_login_burst_sends_the_popular_list_empty_without_a_row() {
        let mut harness = Harness::open(LEY_LINE);
        let sent = login_burst_of::<LeyLineChallengePopularAvatarNotify>(&mut harness);
        assert_eq!(sent, [LeyLineChallengePopularAvatarNotify::default()]);
    }

    fn pick(harness: &mut Harness, reliquary_id: u32) -> Retcode {
        let req = LeyLineChallengeSetReliquaryReq {
            reliquary_id,
            ..LeyLineChallengeSetReliquaryReq::default()
        };
        let rsp: LeyLineChallengeSetReliquaryRsp = harness.request(req.into());

        Retcode(rsp.retcode)
    }

    fn picked(harness: &Harness) -> Option<u32> {
        let detail = detail(&harness.world, harness.player, ActivityId(LEY_LINE));
        let Some(Detail::LeyLineChallengeDetailInfo(detail)) = detail else {
            panic!("the Stygian Onslaught detail");
        };

        detail.resident_info.map(|info| info.reliquary_id)
    }

    fn sent_picks(harness: &mut Harness) -> Vec<Option<u32>> {
        let pick = |notify: ActivityInfoNotify| {
            let info = notify.activity_info.unwrap_or_default();
            let Some(Detail::LeyLineChallengeDetailInfo(detail)) = info.detail else {
                return None;
            };

            detail.resident_info.map(|resident| resident.reliquary_id)
        };

        harness
            .sent_of::<ActivityInfoNotify>()
            .into_iter()
            .map(pick)
            .collect()
    }

    #[test]
    fn the_pages_get_the_pick_and_the_popular_characters_they_ask_for() {
        let row = popular_row(LEY_LINE_SEASON, &[10_000_089, 10_000_096]);
        let mut harness = with_popular(vec![row]);
        let reliquary_id = ley_line_tables().reliquaries.iter().next().unwrap().id;
        assert_eq!(pick(&mut harness, reliquary_id), Retcode::SUCC);

        let resident: LeyLineChallengeGetResidentInfoRsp =
            harness.request(LeyLineChallengeGetResidentInfoReq::default().into());
        let popular: LeyLineChallengeGetPopularAvatarRsp =
            harness.request(LeyLineChallengeGetPopularAvatarReq::default().into());

        assert_eq!(resident.retcode, Retcode::SUCC.0);
        assert_eq!(resident.resident_info.unwrap().reliquary_id, reliquary_id);
        assert_eq!(popular.popular_avatar_list, [10_000_089, 10_000_096]);
    }

    #[test]
    fn the_domain_list_asked_for_holds_every_domain_a_pick_accepts() {
        let ask = LeyLineChallengeGetAvailableReliquaryReq::default();
        let mut harness = Harness::open(LEY_LINE);
        let mut closed = Harness::open(BANNER);

        let open: LeyLineChallengeAvailableReliquaryNotify = harness.request(ask.clone().into());
        let refused: LeyLineChallengeAvailableReliquaryNotify = closed.request(ask.into());

        assert_eq!(open, available(&[1, 3]));
        let not_open = Retcode::LEY_LINE_CHALLENGE_PLAY_NOT_OPEN.0;
        assert_eq!(refused.retcode, not_open);
        assert!(refused.reliquary_id_list.is_empty());
    }

    #[test]
    fn a_picked_domain_is_resent_in_the_detail_and_kept_through_a_relog() {
        let mut harness = Harness::open(LEY_LINE);

        assert_eq!(pick(&mut harness, 3), Retcode::SUCC);
        assert_eq!(sent_picks(&mut harness), [Some(3)]);
        assert_eq!(pick(&mut harness, 1), Retcode::SUCC);
        harness.relog();

        assert_eq!(picked(&harness), Some(1));
    }

    #[test]
    fn a_domain_outside_the_table_is_refused_and_the_pick_kept() {
        let mut harness = Harness::open(LEY_LINE);
        pick(&mut harness, 3);
        harness.sent();

        let refused = Retcode::LEY_LINE_CHALLENGE_PARAM_ERROR;
        assert_eq!(pick(&mut harness, 2), refused);
        assert_eq!(pick(&mut harness, 0), refused);

        assert!(sent_picks(&mut harness).is_empty());
        assert_eq!(picked(&harness), Some(3));
    }

    #[test]
    fn a_pick_is_refused_while_the_activity_is_closed() {
        let mut closed = Harness::open(BANNER);
        let refused = pick(&mut closed, 3);
        assert_eq!(refused, Retcode::LEY_LINE_CHALLENGE_PLAY_NOT_OPEN);
    }

    fn available(ids: &[u32]) -> LeyLineChallengeAvailableReliquaryNotify {
        LeyLineChallengeAvailableReliquaryNotify {
            reliquary_id_list: ids.to_vec(),
            ..LeyLineChallengeAvailableReliquaryNotify::default()
        }
    }

    #[test]
    fn the_login_burst_lists_every_reliquary_as_open() {
        let mut harness = Harness::open(LEY_LINE);
        let sent = login_burst_of::<LeyLineChallengeAvailableReliquaryNotify>(&mut harness);
        assert_eq!(sent, [available(&[1, 3])]);
    }

    const BOTH_LISTS: [MessageKind; 2] = [
        MessageKind::LeyLineChallengePopularAvatarNotify,
        MessageKind::LeyLineChallengeAvailableReliquaryNotify,
    ];

    fn page_lists(sent: &[Packet]) -> Vec<MessageKind> {
        let kinds = sent.iter().map(Packet::kind);
        kinds.filter(|kind| BOTH_LISTS.contains(kind)).collect()
    }

    #[test]
    fn the_login_hook_sends_no_page_list_and_the_burst_sends_both() {
        let mut harness = Harness::open(LEY_LINE);

        harness.login();
        let hook = harness.sent();
        let burst = harness.burst();

        assert!(page_lists(&hook).is_empty(), "{hook:?}");
        assert_eq!(page_lists(&burst), BOTH_LISTS);
    }

    #[test]
    fn a_relog_burst_sends_both_page_lists() {
        let mut harness = Harness::open(LEY_LINE);
        harness.relog();
        assert_eq!(page_lists(&harness.burst()), BOTH_LISTS);
    }

    #[test]
    fn a_ley_line_opening_at_login_sends_its_lists_from_the_burst_alone() {
        let mut harness = Harness::open(LEY_LINE);
        let records = harness.world.get_mut::<Activities>(harness.player);
        records.unwrap().records.clear();

        harness.login();
        let hook = harness.sent();
        let burst = harness.burst();

        assert!(harness.records().get(ActivityId(LEY_LINE)).is_some());
        assert!(page_lists(&hook).is_empty(), "{hook:?}");
        assert_eq!(page_lists(&burst), BOTH_LISTS);
    }

    #[test]
    fn the_burst_sends_no_page_list_without_an_open_ley_line() {
        let mut harness = Harness::open(BANNER);
        harness.login();
        assert!(page_lists(&harness.burst()).is_empty());
    }

    #[test]
    fn a_calendar_landing_after_the_login_sends_both_page_lists_once() {
        let mut before = Harness::open(LEY_LINE);
        let mut harness = Harness::restored(&before.extract());
        harness.apply_next(vec![month(1, LEY_LINE)]);
        assert_eq!(page_lists(&harness.sent()), BOTH_LISTS);
    }

    #[test]
    fn an_activity_opening_mid_session_lists_every_reliquary_and_a_closed_one_none() {
        let mut harness = Harness::with_ley_line(ley_line_tables());
        harness.apply_next(vec![month(1, BANNER)]);
        let closed = harness.sent_of::<LeyLineChallengeAvailableReliquaryNotify>();

        harness.apply_next(vec![month(1, BANNER), month(2, LEY_LINE)]);

        let opened = harness.sent_of::<LeyLineChallengeAvailableReliquaryNotify>();
        assert!(closed.is_empty());
        assert_eq!(opened, [available(&[1, 3])]);
    }

    const LISTS_AROUND_THE_DETAIL: [MessageKind; 3] = [
        MessageKind::LeyLineChallengePopularAvatarNotify,
        MessageKind::ActivityInfoNotify,
        MessageKind::LeyLineChallengeAvailableReliquaryNotify,
    ];

    fn page_lists_and_detail(sent: &[Packet]) -> Vec<MessageKind> {
        let ley_line_info = |packet: &Packet| {
            let notify = ActivityInfoNotify::try_from(packet.clone()).ok();
            let info = notify.and_then(|notify| notify.activity_info);

            info.is_some_and(|info| info.activity_id == LEY_LINE)
        };

        let page = sent
            .iter()
            .filter(|packet| ley_line_info(packet) || BOTH_LISTS.contains(&packet.kind()));

        page.map(Packet::kind).collect()
    }

    #[test]
    fn an_activity_opening_mid_session_lists_every_reliquary_after_its_detail() {
        let mut harness = Harness::with_ley_line(ley_line_tables());
        harness.apply_next(vec![month(1, BANNER)]);
        harness.sent();

        harness.apply_next(vec![month(1, BANNER), month(2, LEY_LINE)]);

        let sent = harness.sent();
        assert_eq!(page_lists_and_detail(&sent), LISTS_AROUND_THE_DETAIL);
    }

    #[test]
    fn a_calendar_landing_after_the_login_lists_every_reliquary_after_the_detail() {
        let mut before = Harness::open(LEY_LINE);
        let mut harness = Harness::restored(&before.extract());

        harness.apply_next(vec![month(1, LEY_LINE)]);

        let sent = harness.sent();
        assert_eq!(page_lists_and_detail(&sent), LISTS_AROUND_THE_DETAIL);
    }

    fn asked_info(harness: &mut Harness, activity_ids: &[u32]) -> Vec<Packet> {
        let req = GetActivityInfoReq {
            activity_id_list: activity_ids.to_vec(),
            ..GetActivityInfoReq::default()
        };

        let ctx = harness.ctx();
        crate::handlers::on_get_activity_info(&mut harness.world, &ctx, req);
        harness.settle();

        harness.sent()
    }

    #[test]
    fn the_info_reply_is_followed_by_every_reliquary_so_the_client_can_auto_pick() {
        let mut harness = Harness::open(LEY_LINE);

        let sent = asked_info(&mut harness, &[LEY_LINE]);

        let kinds: Vec<MessageKind> = sent.iter().map(Packet::kind).collect();
        assert_eq!(
            kinds,
            [
                MessageKind::GetActivityInfoRsp,
                MessageKind::LeyLineChallengeAvailableReliquaryNotify,
            ]
        );
        let list = LeyLineChallengeAvailableReliquaryNotify::try_from(sent[1].clone());
        assert_eq!(list.ok(), Some(available(&[1, 3])));
    }

    #[test]
    fn an_info_reply_without_the_open_ley_line_sends_no_reliquary_list() {
        let mut closed = Harness::open(BANNER);
        let mut unasked = Harness::open(LEY_LINE);

        let closed = page_lists(&asked_info(&mut closed, &[LEY_LINE, BANNER]));
        let unasked = page_lists(&asked_info(&mut unasked, &[BANNER]));

        assert!(closed.is_empty(), "{closed:?}");
        assert!(unasked.is_empty(), "{unasked:?}");
    }

    const ARTIFACT: ItemId = ItemId(81_544);
    const MORA: ItemId = ItemId(202);

    fn drop_row(reliquary_id: u32, cost_type: ResinCostType) -> LeyLineReliquaryDropRow {
        let item = |item_id, count, weight| LeyLineDropItem { item_id, count, weight };
        LeyLineReliquaryDropRow {
            reliquary_id,
            dungeon_id: DungeonId(5123),
            cost_type: u32::try_from(cost_type.0).unwrap(),
            claims: 4,
            items: vec![item(ARTIFACT, 1, 4), item(MORA, 1_225, 1)],
        }
    }

    /// At the claim's level with a won Menacing fight, whose blossom pays artifacts.
    fn with_drops(rows: Vec<LeyLineReliquaryDropRow>) -> Harness {
        let mut tables = ley_line_tables();
        tables.reliquary_drops = Table::from_rows("ley line drops", rows).unwrap();
        let mut harness = opened_with(tables);
        harness.set_level(LEY_LINE_CLAIM_LEVEL);
        won(&mut harness, 4, 90);

        harness
    }

    fn claim(harness: &Harness, cost_type: ResinCostType) -> Result<ReliquaryClaim, Retcode> {
        reliquary_claim(&harness.world, harness.player, cost_type)
    }

    #[test]
    fn a_claim_pays_from_the_picked_domain_row_of_its_cost_type() {
        let normal = drop_row(3, ResinCostType::NORMAL);
        let condensed = drop_row(3, ResinCostType::CONDENSE);
        let mut harness = with_drops(vec![
            normal.clone(),
            condensed.clone(),
            drop_row(1, ResinCostType::NORMAL),
        ]);
        pick(&mut harness, 3);

        let by_normal = claim(&harness, ResinCostType::NORMAL);
        let by_condensed = claim(&harness, ResinCostType::CONDENSE);

        let expected = |drops| ReliquaryClaim { dungeon_id: DungeonId(5123), drops: Some(drops) };
        assert_eq!(by_normal, Ok(expected(normal)));
        assert_eq!(by_condensed, Ok(expected(condensed)));
    }

    #[test]
    fn a_claim_without_a_pick_or_the_open_activity_is_refused() {
        let mut harness = with_drops(vec![drop_row(3, ResinCostType::NORMAL)]);
        let unpicked = claim(&harness, ResinCostType::NORMAL);
        pick(&mut harness, 3);
        let closed = Harness::open(BANNER);

        let not_active = claim(&closed, ResinCostType::NORMAL);

        assert_eq!(unpicked, Err(Retcode::LEY_LINE_CHALLENGE_PARAM_ERROR));
        assert_eq!(
            not_active,
            Err(Retcode::LEY_LINE_CHALLENGE_LEY_LINE_NOT_ACTIVE)
        );
    }

    #[test]
    fn a_claim_takes_a_won_battlefield_from_hard_up_once_whatever_is_lost_after_it() {
        let mut harness = with_drops(vec![drop_row(3, ResinCostType::NORMAL)]);
        pick(&mut harness, 3);
        let player = harness.player;
        let refused = |harness: &Harness| claim(harness, ResinCostType::NORMAL).err();

        assert_eq!(refused(&harness), None);
        claim_paid(&mut harness.world, player, 20);

        let taken = Retcode::LEY_LINE_CHALLENGE_RELIQUARY_REWARD_ALREADY_TAKEN;
        assert_eq!(refused(&harness), Some(taken));
        won(&mut harness, 1, 90);

        let easy = Retcode::LEY_LINE_CHALLENGE_DIFFICULTY_CANNOT_REWARD_RELIQUARY;
        assert_eq!(refused(&harness), Some(easy));
        won(&mut harness, 6, 90);
        lost(&mut harness, 6);
        assert_eq!(refused(&harness), None);
    }

    #[test]
    fn an_ended_claim_is_refused_as_outside_the_challenge() {
        let mut harness = with_drops(vec![drop_row(3, ResinCostType::NORMAL)]);
        pick(&mut harness, 3);
        let player = harness.player;

        end_reliquary_claim(&mut harness.world, player);

        let outside = Retcode::NOT_IN_LEY_LINE_CHALLENGE;
        assert_eq!(claim(&harness, ResinCostType::NORMAL).err(), Some(outside));
    }

    #[test]
    fn a_claim_is_refused_below_its_level_or_after_the_outbreak() {
        let mut harness = with_drops(vec![drop_row(3, ResinCostType::NORMAL)]);
        pick(&mut harness, 3);
        let refused = |harness: &Harness| claim(harness, ResinCostType::NORMAL).err();

        harness.set_level(LEY_LINE_CLAIM_LEVEL - 1);
        let low = refused(&harness);
        harness.set_level(LEY_LINE_CLAIM_LEVEL);
        harness.advance_to(at("2026-11-21 10:00:00"));

        let low_level = Retcode::LEY_LINE_CHALLENGE_PLAYER_LEVEL_NOT_ENOUGH;
        assert_eq!(low, Some(low_level));
        let over = Retcode::LEY_LINE_CHALLENGE_LEY_LINE_NOT_ACTIVE;
        assert_eq!(refused(&harness), Some(over));
    }

    #[test]
    fn the_outbreak_end_resends_the_detail_with_the_artifact_claim_shut() {
        let mut harness = Harness::open(LEY_LINE);
        harness.advance_to(at("2026-11-21 09:59:59"));
        assert!(detail_info(&harness).is_reliquary_reward_open);
        harness.sent();

        harness.advance_to(at("2026-11-21 10:00:00"));

        let sent = harness.sent();
        assert_eq!(page_refreshes(&sent), [POPULAR, RESEND]);
        assert!(!detail_info(&harness).is_reliquary_reward_open);
    }

    #[test]
    fn a_claim_without_a_row_of_its_cost_type_names_only_the_domain() {
        let mut harness = with_drops(vec![drop_row(3, ResinCostType::NORMAL)]);
        pick(&mut harness, 3);

        let no_row = claim(&harness, ResinCostType::FRAGILE);

        let domain_only = ReliquaryClaim { dungeon_id: DungeonId(5123), drops: None };
        assert_eq!(no_row, Ok(domain_only));
    }

    #[test]
    fn each_claim_item_lands_with_its_weight_in_the_claims_odds() {
        let drops = drop_row(3, ResinCostType::NORMAL);
        let line = |item, count| ItemCount { item, count };

        let lucky = roll_reliquary_items(&drops, |_| 0);
        let unlucky = roll_reliquary_items(&drops, |bound| bound - 1);
        let unclaimed = LeyLineReliquaryDropRow { claims: 0, ..drops.clone() };

        assert_eq!(lucky, [line(ARTIFACT, 1), line(MORA, 1_225)]);
        assert_eq!(unlucky, [line(ARTIFACT, 1)]);
        assert!(roll_reliquary_items(&unclaimed, |_| 0).is_empty());
    }

    fn sent_detail(harness: &Harness) -> Option<Detail> {
        detail(&harness.world, harness.player, ActivityId(LEY_LINE))
    }

    fn detail_info(harness: &Harness) -> LeyLineChallengeDetailInfo {
        let Some(Detail::LeyLineChallengeDetailInfo(detail)) = sent_detail(harness) else {
            panic!("the Stygian Onslaught detail");
        };
        detail
    }

    #[test]
    fn the_detail_opens_the_artifact_claim_with_or_without_records() {
        let mut harness = Harness::open(LEY_LINE);
        let open = Some(Detail::LeyLineChallengeDetailInfo(
            LeyLineChallengeDetailInfo {
                resident_info: Some(LeyLineChallengeResidentInfo::default()),
                is_reliquary_reward_open: true,
                ..LeyLineChallengeDetailInfo::default()
            },
        ));

        assert_eq!(sent_detail(&harness), open);
        won(&mut harness, 1, 90);

        assert!(detail_info(&harness).is_reliquary_reward_open);
    }

    fn times(detail: &LeyLineChallengeDetailInfo) -> Vec<(u32, u32)> {
        let time = |record: &LeyLineChallengeRecord| {
            let cost_time = record.team_record_list.iter().map(|team| team.cost_time);
            (record.difficulty, cost_time.sum())
        };
        detail.difficulty_record_list.iter().map(time).collect()
    }

    fn sent_times(sent: Vec<Packet>) -> Vec<Vec<(u32, u32)>> {
        let sent_detail = |packet: Packet| {
            let notify = ActivityInfoNotify::try_from(packet).ok()?;
            match notify.activity_info?.detail? {
                Detail::LeyLineChallengeDetailInfo(detail) => Some(times(&detail)),
                _ => None,
            }
        };
        sent.into_iter().filter_map(sent_detail).collect()
    }

    const RESEND: MessageKind = MessageKind::ActivityInfoNotify;
    const SETTLE: MessageKind = MessageKind::LeyLineChallengeSettleNotify;

    fn resends_and_settles(sent: &[Packet]) -> Vec<MessageKind> {
        let kinds = sent.iter().map(Packet::kind);
        kinds
            .filter(|kind| [RESEND, SETTLE].contains(kind))
            .collect()
    }

    #[test]
    fn a_new_record_is_resent_in_the_detail_and_kept_through_a_relog() {
        let mut harness = Harness::open(LEY_LINE);

        won(&mut harness, 1, 90);
        won(&mut harness, 1, 120);
        won(&mut harness, 6, 150);

        let sent = harness.sent();
        assert_eq!(
            resends_and_settles(&sent),
            [RESEND, SETTLE, SETTLE, RESEND, SETTLE]
        );
        assert_eq!(sent_times(sent), [vec![(1, 90)], vec![(1, 90), (6, 150)]]);
        harness.relog();

        let detail = detail_info(&harness);
        assert_eq!(times(&detail), [(1, 90), (6, 150)]);
        let best = detail.best_record.unwrap_or_default();
        assert_eq!((best.schedule_id, best.difficulty), (LEY_LINE_SEASON, 6));
    }

    #[test]
    fn the_daily_refresh_after_a_season_handover_resends_the_detail_without_its_records() {
        let mut harness = handing_over();
        won(&mut harness, 1, 90);
        harness.sent();

        harness.advance_to(UnixMillis(NOW.0 + DAY_MS));

        // One from the daily refresh, one from the handover's timer, both read at 12:00.
        assert_eq!(sent_times(harness.sent()), [Vec::new(), Vec::new()]);
    }

    #[test]
    fn the_detail_always_carries_a_resident_info_whose_unlock_value_a_clear_raises_at_once() {
        let mut harness = Harness::open(LEY_LINE);
        let resident = |harness: &Harness| detail_info(harness).resident_info;
        let none_yet = LeyLineChallengeResidentInfo::default();
        assert_eq!(resident(&harness), Some(none_yet));

        won_in(&mut harness, LEY_LINE_SEASON - 1, 3, 60);
        won(&mut harness, 5, 90);
        let unlocked = LeyLineChallengeResidentInfo {
            unlock_value: 5,
            ..LeyLineChallengeResidentInfo::default()
        };

        assert_eq!(resident(&harness), Some(unlocked.clone()));
        pick(&mut harness, 1);

        let picked = LeyLineChallengeResidentInfo { reliquary_id: 1, ..unlocked };
        assert_eq!(resident(&harness), Some(picked));
    }

    /// `LEY_LINE_SEASON` hands over to the next at 10:00 on 2026-11-19, the day after `NOW`.
    fn handing_over() -> Harness {
        let mut tables = ley_line_tables();
        let ending = season(
            LEY_LINE_SEASON,
            "2026-11-11 10:00:00",
            "2026-11-19 09:59:59",
        );
        let next = season(
            LEY_LINE_SEASON + 1,
            "2026-11-19 10:00:00",
            "2026-12-31 09:59:59",
        );
        tables.schedules = Table::from_rows("ley line schedules", vec![ending, next]).unwrap();

        opened_with(tables)
    }

    const POPULAR: MessageKind = MessageKind::LeyLineChallengePopularAvatarNotify;

    fn page_refreshes(sent: &[Packet]) -> Vec<MessageKind> {
        let kinds = sent.iter().map(Packet::kind);
        kinds
            .filter(|kind| [POPULAR, RESEND].contains(kind))
            .collect()
    }

    /// The admin offset moved to `now`, as the runtime's wake reports it.
    fn shift_to(harness: &mut Harness, now: UnixMillis) {
        let held = harness.world.resource::<WallClock>().now();
        if now < held {
            rewind_wall_clock(&mut harness.world, now);
        } else {
            harness.world.resource_mut::<WallClock>().set(now);
        }

        emit(&mut harness.world, WallClockShifted);
        harness.settle();
    }

    #[test]
    fn the_season_handover_resends_the_popular_list_and_the_detail_without_its_records() {
        let mut harness = handing_over();
        won(&mut harness, 1, 90);
        harness.advance_to(at("2026-11-19 09:00:00"));
        harness.sent();

        harness.advance_to(at("2026-11-19 09:59:58"));

        let before = harness.sent();

        harness.advance_to(at("2026-11-19 09:59:59"));

        let last_second = harness.sent();

        harness.advance_to(at("2026-11-19 10:00:00"));

        let after = harness.sent();

        assert!(page_refreshes(&before).is_empty(), "{before:?}");
        assert!(page_refreshes(&last_second).is_empty(), "{last_second:?}");
        assert_eq!(page_refreshes(&after), [POPULAR, RESEND]);
        assert_eq!(sent_times(after), [Vec::new()]);
    }

    #[test]
    fn a_season_running_again_starts_its_records_over_and_unlocks_by_the_last_run() {
        let mut harness = Harness::new();
        let player = harness.player;
        won(&mut harness, 3, 90);
        let clears = |harness: &Harness| kept_clears(&harness.world, harness.player);
        let running = |clears: &[LeyLineClearBin]| {
            season_records(clears, LEY_LINE_SEASON, whole_time)
                .by_difficulty
                .len()
        };

        watch_season(&mut harness.world, player);
        let own_dates = clears(&harness);
        harness.advance_to(at("2026-12-24 10:00:00"));
        watch_season(&mut harness.world, player);
        let again = clears(&harness);
        won(&mut harness, 1, 120);
        watch_season(&mut harness.world, player);
        let kept = clears(&harness);

        assert_eq!(
            (running(&own_dates), running(&again), running(&kept)),
            (1, 0, 1)
        );
        assert_eq!(unlock_value(&again), 3);
        assert_eq!(unlock_value(&kept), 3);
    }

    #[test]
    fn a_player_s_first_wins_in_a_season_running_again_stay_its_own() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness.advance_to(at("2026-12-24 10:00:00"));
        watch_season(&mut harness.world, player);

        won(&mut harness, 1, 120);
        watch_season(&mut harness.world, player);

        let clears = kept_clears(&harness.world, player);
        let seasons: Vec<u32> = clears.iter().map(|clear| clear.schedule_id).collect();
        assert_eq!(seasons, [LEY_LINE_SEASON]);
        let runs = &harness.world.get::<LeyLineClears>(player).unwrap().runs;
        assert_eq!(runs.len(), 1);
    }

    #[test]
    fn the_unlock_value_outlasts_the_season_its_clear_was_in() {
        let mut harness = handing_over();
        let unlock = |harness: &Harness| {
            let resident = detail_info(harness).resident_info.unwrap_or_default();
            resident.unlock_value
        };

        won(&mut harness, 3, 90);
        let before = unlock(&harness);

        harness.advance_to(at("2026-11-19 10:00:00"));

        assert_eq!((before, unlock(&harness)), (3, 3));
    }

    #[test]
    fn past_clears_survive_the_next_season_s_schedule_and_a_relog() {
        let mut harness = handing_over();
        won(&mut harness, 3, 90);
        let handover = at("2026-11-19 10:00:00");
        let next = entry(2, LEY_LINE, handover, UnixMillis(handover.0 + 30 * DAY_MS));
        harness.apply_next(vec![next]);

        harness.advance_to(handover);
        assert_eq!(harness.record(LEY_LINE).schedule_id.0, 2);
        harness.relog();

        let resident = detail_info(&harness).resident_info.unwrap_or_default();
        assert_eq!(resident.unlock_value, 3);
        let profile = ley_line_profile(&harness.world, harness.player);
        assert_eq!(profile.map(|profile| profile.difficulty), Some(3));
    }

    #[test]
    fn clears_kept_on_an_older_detail_move_over_on_spawn_and_count_with_the_next_clear() {
        let mut harness = Harness::open(LEY_LINE);
        let player = harness.player;
        let legacy = LeyLineDetailBin {
            best_clears: vec![clear(LEY_LINE_SEASON - 1, 3, 60)],
            ..LeyLineDetailBin::default()
        };

        write_detail(&mut harness.world, player, ActivityId(LEY_LINE), &legacy);
        harness.relog();
        let fourth =
            |harness: &Harness| start(harness, &confirm(4, &[], &[])).map(|start| start.dungeon_id);

        assert_eq!(fourth(&harness), Ok(LEY_LINE_DUNGEON));
        won(&mut harness, 1, 90);

        let kept = kept_clears(&harness.world, harness.player);
        assert_eq!(
            best(&kept),
            [(LEY_LINE_SEASON - 1, 3, 60), (LEY_LINE_SEASON, 1, 90)]
        );
    }

    #[test]
    fn an_older_detail_s_clears_survive_a_handover_before_any_new_clear() {
        let mut harness = handing_over();
        let player = harness.player;
        let legacy = LeyLineDetailBin {
            best_clears: vec![clear(LEY_LINE_SEASON - 1, 3, 60)],
            ..LeyLineDetailBin::default()
        };

        write_detail(&mut harness.world, player, ActivityId(LEY_LINE), &legacy);
        harness.relog();
        let handover = at("2026-11-19 10:00:00");
        let next = entry(2, LEY_LINE, handover, UnixMillis(handover.0 + 30 * DAY_MS));
        harness.apply_next(vec![next]);

        harness.advance_to(handover);
        harness.relog();

        let resident = detail_info(&harness).resident_info.unwrap_or_default();
        assert_eq!(resident.unlock_value, 3);
        let profile = ley_line_profile(&harness.world, harness.player);
        assert_eq!(profile.map(|profile| profile.difficulty), Some(3));
    }

    #[test]
    fn leaving_cancels_the_season_timer() {
        let mut harness = handing_over();
        let watch = harness.world.get::<SeasonWatch>(harness.player).copied();
        let timer = watch.and_then(|watch| watch.timer).expect("a season timer");

        harness.extract();

        assert!(!cancel(&mut harness.world, timer));
    }

    #[test]
    fn a_clock_shifted_past_the_handover_resends_the_detail_at_once_and_only_once() {
        let mut harness = handing_over();
        won(&mut harness, 1, 90);
        harness.advance_to(at("2026-11-19 09:00:00"));
        harness.sent();

        shift_to(&mut harness, at("2026-11-19 10:05:00"));
        let shifted = harness.sent();
        harness.advance_to(at("2026-11-19 10:06:00"));

        assert_eq!(sent_times(shifted), [Vec::new()]);
        assert!(page_refreshes(&harness.sent()).is_empty());
    }

    #[test]
    fn a_clock_rewound_across_the_handover_resends_last_season_records_and_rearms() {
        let mut harness = handing_over();
        won(&mut harness, 1, 90);
        harness.advance_to(at("2026-11-19 10:30:00"));
        harness.sent();

        shift_to(&mut harness, at("2026-11-19 10:10:00"));
        let inside = harness.sent();
        shift_to(&mut harness, at("2026-11-19 09:30:00"));
        let across = harness.sent();
        harness.advance_to(at("2026-11-19 10:00:00"));

        assert!(page_refreshes(&inside).is_empty(), "{inside:?}");
        assert_eq!(sent_times(across), [vec![(1, 90)]]);
        assert_eq!(sent_times(harness.sent()), [Vec::new()]);
    }

    #[test]
    fn the_detail_shuts_the_artifact_claim_once_the_activity_closed() {
        let mut harness = Harness::open(LEY_LINE);
        harness.advance_to(UnixMillis(BEGIN.0 + 31 * DAY_MS));
        let shut = Some(Detail::LeyLineChallengeDetailInfo(
            LeyLineChallengeDetailInfo {
                resident_info: Some(LeyLineChallengeResidentInfo::default()),
                ..LeyLineChallengeDetailInfo::default()
            },
        ));
        assert_eq!(sent_detail(&harness), shut);
    }
}
