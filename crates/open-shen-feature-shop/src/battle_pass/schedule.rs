//! Seasons from the calendar or the pack, and the schedule and mission refreshes.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::props;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::intent::{
    MailContent, MailImportance, OutgoingMail, RequestSave, SendMail,
};
use open_shen_player_core::item;
use open_shen_player_watcher::{
    self as watcher, WatcherConfig, WatcherId, WatcherKind, WatcherProgressed, WatcherStatus,
};
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{BattlePassMissionRefresh, BattlePassMissionRow, ResourcePack};
use open_shen_types::{ItemLimitType, LocalWindow, SeasonRow, UnixMillis, current_season};
use tracing::{debug, warn};

use super::handlers::{send_cur_schedule, send_mission_del, send_missions};
use super::{BattlePass, MissionStatus};
use crate::shop::{ShopRules, refresh};

const OPEN_STATE_BATTLE_PASS: OpenStateId = OpenStateId(1300);
const OPEN_STATE_BATTLE_PASS_MAIL: OpenStateId = OpenStateId(1301);
const CYCLE_MISSION_LIMIT: &str = "CONST_VALUE_BATTLE_PASS_MISSION_REFRESH";
const DAY_MS: u64 = 86_400_000;
/// Marks a season of the pack, whose id no calendar entry should use.
const PACK_SEASON: u32 = 1 << 31;
/// A test row the client still holds, dated 2020.
const TEST_SCHEDULE: u32 = 9998;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Season {
    pub schedule_id: u32,
    pub begin: UnixMillis,
    pub end: UnixMillis,
    /// From the pack's dates, with no calendar entry behind it.
    pub is_automatic: bool,
}

/// The calendar's battle pass entries by season id, with one copy per world.
#[derive(Resource, Debug, Default)]
pub struct BattlePassWindows {
    /// `None` until the first calendar arrives, which world start fetches off-task.
    revision: Option<u64>,
    by_season: BTreeMap<u32, Season>,
}

impl BattlePassWindows {
    pub fn is_loaded(&self) -> bool {
        self.revision.is_some()
    }

    /// The entry open at `now`, taking the later begin among overlapping ones.
    pub fn current(&self, now: UnixMillis) -> Option<(u32, Season)> {
        let open = self
            .by_season
            .iter()
            .filter(|(_, season)| season.begin <= now && now < season.end);
        let latest = open.max_by_key(|&(&id, season)| (season.begin, id));

        latest.map(|(&id, &season)| (id, season))
    }

    /// Did this calendar entry end? One an operator removed didn't.
    fn has_ended(&self, id: u32, now: UnixMillis) -> bool {
        self.by_season
            .get(&id)
            .is_some_and(|season| season.end <= now)
    }
}

/// The season running now with its id: a calendar entry first, else the pack's.
pub(crate) fn season_now(world: &World) -> Option<(u32, Season)> {
    let windows = world.resource::<BattlePassWindows>();
    if !windows.is_loaded() {
        return None;
    }

    let now = world.resource::<WallClock>().now();

    windows.current(now).or_else(|| pack_season(world, now))
}

fn pack_season(world: &World, now: UnixMillis) -> Option<(u32, Season)> {
    if !world.resource::<ShopRules>().automatic_battle_pass {
        return None;
    }

    let zone = world.resource::<DailyRules>().timezone;
    let schedules = &world.resource::<GameData>().0.shop().battle_pass_schedules;
    let rows = schedules
        .iter()
        .filter(|row| row.id != TEST_SCHEDULE)
        .map(|row| {
            let window = row.begin.zip(row.end);

            SeasonRow {
                id: row.id,
                window: window.map(|(begin, end)| LocalWindow { begin: begin.0, end: end.0 }),
            }
        });
    let season = current_season(rows, zone, now)?;
    let running = Season {
        schedule_id: season.id,
        begin: season.begin,
        end: season.end,
        is_automatic: true,
    };

    Some((PACK_SEASON | season.id, running))
}

/// The calendar entry's fields, as the game glue hands them over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawSeasonEntry {
    pub id: u32,
    pub ref_id: u32,
    pub begin: UnixMillis,
    pub end: UnixMillis,
    pub conditions: Vec<(u32, Vec<u32>)>,
    pub payload: Vec<u8>,
}

/// Replaces the copy unless `revision` is older, then refreshes every player here.
pub fn apply_battle_pass_windows(
    world: &mut World,
    revision: u64,
    entries: impl IntoIterator<Item = RawSeasonEntry>,
) {
    let current = world.resource::<BattlePassWindows>().revision;
    if let Some(current) = current.filter(|&current| revision < current) {
        return debug!("battle pass windows revision {revision} dropped, {current} is newer");
    }

    let before = loaded_season(world);

    let data = world.resource::<GameData>().0.clone();
    let by_season = usable_seasons(&data, entries);
    *world.resource_mut::<BattlePassWindows>() =
        BattlePassWindows { revision: Some(revision), by_season };

    let after = loaded_season(world);
    let notify = if before == after {
        Notify::Changes
    } else {
        Notify::Always
    };

    let players: Vec<_> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(_, player)| player)
        .collect();
    for player in players {
        refresh(world, player, notify);
    }
}

/// The entries a season can be made of, and the rest are skipped with a warning.
fn usable_seasons(
    data: &ResourcePack,
    entries: impl IntoIterator<Item = RawSeasonEntry>,
) -> BTreeMap<u32, Season> {
    let schedules = &data.shop().battle_pass_schedules;
    let mut by_season = BTreeMap::new();
    for raw in entries {
        let id = raw.id;
        if !raw.conditions.is_empty() || !raw.payload.is_empty() {
            warn!(
                "battle pass season {id} skipped: a season is region-wide, so it takes no conditions"
            );
        } else if schedules.get(raw.ref_id).is_none() {
            warn!(
                "battle pass season {id} skipped: schedule row {} is missing",
                raw.ref_id
            );
        } else {
            let season = Season {
                schedule_id: raw.ref_id,
                begin: raw.begin,
                end: raw.end,
                is_automatic: false,
            };
            by_season.insert(id, season);
        }
    }

    by_season
}

/// `None` before the first calendar, else the season running now.
fn loaded_season(world: &World) -> Option<Option<(u32, Season)>> {
    let is_loaded = world.resource::<BattlePassWindows>().is_loaded();

    is_loaded.then(|| season_now(world))
}

/// What a refresh sends the client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Notify {
    /// The login burst sends the pass itself.
    Never,
    /// A changed pass only: a calendar fetch that moved no season.
    Changes,
    /// The schedule even when nothing changed.
    Always,
}

/// One cycle of a season, all zero before the first and after the season.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cycle {
    /// From 1.
    pub idx: u32,
    pub begin: UnixMillis,
    pub end: UnixMillis,
}

/// Cycles of `cycle_list` days from the begin's Monday.
pub fn cycle_at(season: Season, cycle_list: &[u32], now: UnixMillis, rules: DailyRules) -> Cycle {
    let mut begin = refresh::back_to_monday(season.begin, rules);
    if now < begin || now >= season.end {
        return Cycle::default();
    }

    let zone = rules.timezone;
    let mut idx = 1;
    for &days in cycle_list {
        let end = zone.from_local(zone.to_local(begin) + i64::from(days) * DAY_MS as i64);
        if now < end {
            return Cycle { idx, begin, end: end.min(season.end) };
        }

        begin = end;
        idx += 1;
    }

    Cycle { idx, begin, end: season.end }
}

pub(crate) fn init(world: &mut World, _: &WorldInit) {
    world.insert_resource(BattlePassWindows::default());
}

/// Watchers load dormant and only a live one can be removed, so every mission re-adds its own.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    let Some(pass) = world.get::<BattlePass>(player) else {
        return;
    };

    let ids: BTreeSet<_> = pass
        .missions
        .keys()
        .chain(&pass.cross_watchers)
        .copied()
        .collect();
    let data = world.resource::<GameData>().0.clone();
    for id in ids {
        if let Some(row) = data.shop().battle_pass_missions.get(id) {
            add_watcher(world, player, row);
        }
    }
}

pub(crate) fn on_login(world: &mut World, player: Entity) {
    refresh(world, player, Notify::Never);
}

/// Refreshes the pass on a daily refresh or when its open state turns on.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let opened = matches!(
        event.kind,
        PlayerEventKind::OpenStateChanged { id: OPEN_STATE_BATTLE_PASS, value } if value != 0
    );
    if opened || matches!(event.kind, PlayerEventKind::DailyRefresh { .. }) {
        refresh(world, event.player, Notify::Always);
    }
}

/// A mission at its target becomes finished, else notified.
pub(crate) fn on_progressed(world: &mut World, event: &WatcherProgressed) {
    if event.watcher_id.kind != WatcherKind::BattlePass {
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let id = event.watcher_id.id;
    // A login can queue a re-added watcher's event that a new day's refresh then replaces.
    let live_finished = watcher::progress(world, player, event.watcher_id)
        .is_some_and(|live| live.status == WatcherStatus::Finished);
    let Some(mut pass) = world.get_mut::<BattlePass>(player) else {
        return;
    };

    let Some(status) = pass.missions.get_mut(&id) else {
        return debug!("progress of battle pass mission {id}, which the player lacks, ignored");
    };

    if event.status != WatcherStatus::Finished {
        return send_missions(world, player, &[id]);
    }

    if *status != MissionStatus::Unfinished || !live_finished {
        return;
    }

    *status = MissionStatus::Finished;
    send_missions(world, player, &[id]);
    save(world, player);
}

/// Ends a season that closed, starts the open one, refreshes the missions and the mail.
pub(crate) fn refresh(world: &mut World, player: Entity, notify: Notify) {
    let windows = world.resource::<BattlePassWindows>();
    if !windows.is_loaded() || !props::is_open(world, player, OPEN_STATE_BATTLE_PASS) {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let current = season_now(world);
    let before = world.get::<BattlePass>(player).cloned().unwrap_or_default();

    let mut pass = before.clone();
    let mut changes = Changes::default();
    let windows = world.resource::<BattlePassWindows>();
    let is_over = pass.season_id.is_some_and(|id| windows.has_ended(id, now));
    refresh_schedule(&data, &mut pass, current, is_over, &mut changes);
    refresh_missions(
        &data,
        &mut pass,
        current.map(|(_, season)| season),
        now,
        rules,
        &mut changes,
    );
    let mail = reminder_mail(world, player, &data, &mut pass, current, now, rules);

    if pass == before {
        // An unchanged schedule is notified too: the login notify may predate the calendar.
        if notify == Notify::Always {
            send_cur_schedule(world, player);
        }
        return;
    }

    let cross_watchers = pass.cross_watchers.clone();
    world.entity_mut(player).insert(pass);
    apply_watchers(world, player, &data, &changes, &cross_watchers);
    finish_reached(world, player, &changes.added);
    if let Some(mail) = mail {
        request(world, mail);
    }

    notify_changes(world, player, &changes, notify);
    save(world, player);
}

/// Tells the client which missions went and came, and the schedule.
fn notify_changes(world: &mut World, player: Entity, changes: &Changes, notify: Notify) {
    if notify == Notify::Never {
        return;
    }

    let gone: Vec<_> = changes
        .removed
        .iter()
        .filter(|id| !changes.added.contains(id))
        .copied()
        .collect();
    send_mission_del(world, player, &gone);
    send_missions(world, player, &changes.added);
    send_cur_schedule(world, player);
}

/// Missions dropped and added by one refresh, in that order.
#[derive(Default)]
struct Changes {
    removed: Vec<u32>,
    added: Vec<u32>,
    /// The cross watchers a weekly restart dropped, when one ran.
    cross_reset: Option<BTreeSet<u32>>,
}

impl Changes {
    fn remove(&mut self, pass: &mut BattlePass, ids: &[u32]) {
        for id in ids {
            if pass.missions.remove(id).is_some() {
                self.removed.push(*id);
            }
        }
    }

    fn add(&mut self, pass: &mut BattlePass, ids: Vec<u32>) {
        for id in ids {
            pass.missions.insert(id, MissionStatus::Unfinished);
            self.added.push(id);
        }
    }

    /// Deletes then re-adds, so the ids of `set` restart whatever their status was.
    fn replace(&mut self, pass: &mut BattlePass, set: Vec<u32>) {
        self.remove(pass, &set);
        self.add(pass, set);
    }
}

/// A cross mission's watcher belongs to the weekly set.
fn apply_watchers(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    changes: &Changes,
    cross_watchers: &BTreeSet<u32>,
) {
    for &id in &changes.removed {
        if !is_cross(data, id) {
            watcher::remove(world, player, watcher_id(id));
        }
    }

    if let Some(dropped) = &changes.cross_reset {
        for &id in dropped {
            watcher::remove(world, player, watcher_id(id));
        }

        for &id in cross_watchers {
            if let Some(row) = data.shop().battle_pass_missions.get(id) {
                add_watcher(world, player, row);
            }
        }
    }

    for &id in &changes.added {
        if let Some(row) = data.shop().battle_pass_missions.get(id) {
            add_watcher(world, player, row);
        }
    }
}

/// The last sweep: a cross watcher may be done before its mission.
fn finish_reached(world: &mut World, player: Entity, added: &[u32]) {
    let done = |id: &&u32| {
        let progress = watcher::progress(world, player, watcher_id(**id));
        progress.is_some_and(|progress| progress.status == WatcherStatus::Finished)
    };

    let reached: Vec<u32> = added.iter().filter(done).copied().collect();
    let Some(mut pass) = world.get_mut::<BattlePass>(player) else {
        return;
    };

    for id in reached {
        if let Some(status) = pass.missions.get_mut(&id)
            && *status == MissionStatus::Unfinished
        {
            *status = MissionStatus::Finished;
        }
    }
}

fn is_cross(data: &ResourcePack, id: u32) -> bool {
    let row = data.shop().battle_pass_missions.get(id);
    row.is_some_and(|row| row.refresh_type == BattlePassMissionRefresh::CycleCrossSchedule)
}

/// A pass keeps its season's level, track and claims while closed.
fn refresh_schedule(
    data: &ResourcePack,
    pass: &mut BattlePass,
    current: Option<(u32, Season)>,
    is_over: bool,
    changes: &mut Changes,
) {
    let Some((id, season)) = current else {
        return;
    };

    if is_over || !pass.runs_in(id, season) {
        if pass.schedule_id.is_some() {
            finish(pass, changes);
        }

        *pass = BattlePass {
            weekly_refresh: pass.weekly_refresh,
            cross_watchers: std::mem::take(&mut pass.cross_watchers),
            ..BattlePass::default()
        };
    }

    pass.season_id = Some(id);
    if pass.schedule_id != Some(season.schedule_id) {
        start(data, pass, season.schedule_id, changes);
    }
}

impl BattlePass {
    /// Is this the season the pass was last played in?
    ///
    /// The pack's seasons go by the last daily refresh, so a save from before them keeps its level.
    pub(crate) fn runs_in(&self, id: u32, season: Season) -> bool {
        if season.is_automatic {
            season.begin <= self.last_refresh && self.last_refresh < season.end
        } else {
            self.season_id == Some(id)
        }
    }
}

/// Every mission goes, the cross watchers stay.
fn finish(pass: &mut BattlePass, changes: &mut Changes) {
    let missions = std::mem::take(&mut pass.missions);
    changes.removed.extend(missions.into_keys());
    pass.schedule_id = None;
    pass.last_refresh = UnixMillis(0);
}

/// Swaps in the missions of `schedule_id`, those of another schedule dropped.
fn start(data: &ResourcePack, pass: &mut BattlePass, schedule_id: u32, changes: &mut Changes) {
    let missions = |id| mission_set(data, BattlePassMissionRefresh::Schedule, Some(id));
    if let Some(old) = pass.schedule_id {
        changes.remove(pass, &missions(old));
    }

    pass.schedule_id = Some(schedule_id);
    changes.replace(pass, missions(schedule_id));
}

/// Cross watchers weekly, then daily and cycle missions on a new day.
fn refresh_missions(
    data: &ResourcePack,
    pass: &mut BattlePass,
    season: Option<Season>,
    now: UnixMillis,
    rules: DailyRules,
    changes: &mut Changes,
) {
    let week = refresh::week_start(now, rules);
    // A stamp from a later clock holds through its own week, as the daily refresh below does.
    if pass.weekly_refresh < week {
        let cross = mission_set(data, BattlePassMissionRefresh::CycleCrossSchedule, None);
        changes.cross_reset = Some(std::mem::replace(
            &mut pass.cross_watchers,
            cross.into_iter().collect(),
        ));
        pass.weekly_refresh = week;
    }

    let (Some(season), Some(schedule_id)) = (season, pass.schedule_id) else {
        return;
    };

    // A refresh stamped at a later clock holds through its own day.
    if refresh::day_index(pass.last_refresh, rules) >= refresh::day_index(now, rules) {
        return;
    }

    changes.replace(
        pass,
        mission_set(data, BattlePassMissionRefresh::Daily, Some(schedule_id)),
    );
    let cycle_list = data
        .shop()
        .battle_pass_schedules
        .get(schedule_id)
        .map_or(&[][..], |row| &row.cycle_list);
    let old = cycle_at(season, cycle_list, pass.last_refresh, rules);
    if old.idx != cycle_at(season, cycle_list, now, rules).idx {
        let (pool, picked) = cycle_missions(data, schedule_id);
        changes.remove(pass, &pool);
        changes.add(pass, picked);
        pass.cycle_points = 0;
    }

    pass.last_refresh = now;
}

/// Rows in use of `refresh`, of the schedule or of every schedule.
fn mission_set(
    data: &ResourcePack,
    refresh: BattlePassMissionRefresh,
    schedule_id: Option<u32>,
) -> Vec<u32> {
    let rows = data.shop().battle_pass_missions.iter();
    let ours = |row: &&BattlePassMissionRow| {
        schedule_id.is_none_or(|id| row.schedule_id == 0 || row.schedule_id == id)
    };

    rows.filter(|row| row.refresh_type == refresh && !row.is_disuse)
        .filter(ours)
        .map(|row| row.id)
        .collect()
}

/// The pool, schedule cycle plus cross missions, and its forced ones plus the rest up to the const.
fn cycle_missions(data: &ResourcePack, schedule_id: u32) -> (Vec<u32>, Vec<u32>) {
    let limit = data.item().const_values.get(CYCLE_MISSION_LIMIT);
    let limit = limit
        .and_then(|slots| slots.first()?.parse().ok())
        .unwrap_or(usize::MAX);
    let mut pool = mission_set(data, BattlePassMissionRefresh::Cycle, Some(schedule_id));
    pool.extend(mission_set(
        data,
        BattlePassMissionRefresh::CycleCrossSchedule,
        None,
    ));
    let rows = &data.shop().battle_pass_missions;
    let (forced, rest): (Vec<u32>, Vec<u32>) = pool
        .iter()
        .partition(|id| rows.get(**id).is_some_and(|row| row.is_force));
    if rest.len() > limit {
        warn!(
            "schedule {schedule_id} has {} cycle missions past the limit of {limit}; the first are kept",
            rest.len()
        );
    }

    // The rest would be drawn at random, but no 7.2 schedule has more than the const allows.
    let picked = forced.into_iter().chain(rest.into_iter().take(limit));

    (pool, picked.collect())
}

/// Once, `mailDayCount` days in, its reward not refused.
fn reminder_mail(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    pass: &mut BattlePass,
    current: Option<(u32, Season)>,
    now: UnixMillis,
    rules: DailyRules,
) -> Option<SendMail> {
    if !props::is_open(world, player, OPEN_STATE_BATTLE_PASS_MAIL) || pass.mail_sent {
        return None;
    }

    let (_, season) = current?;
    let row = data.shop().battle_pass_schedules.get(season.schedule_id)?;
    let due = season
        .begin
        .0
        .saturating_add(u64::from(row.mail_day_count) * DAY_MS);
    if row.mail_config_id == 0 || now.0 < due {
        return None;
    }

    let uid = world.get::<PlayerUid>(player)?.0;
    let limit = ItemLimitType::BATTLE_PASS_NOTIFY_MAIL_REWARD;
    if !item::check_and_record_mail_reward(world, player, row.mail_config_id, limit) {
        debug!(
            "battle pass mail {} refused by its reward",
            row.mail_config_id
        );
        return None;
    }

    pass.mail_sent = true;
    let content = MailContent::Template {
        config_id: row.mail_config_id,
        arguments: vec![refresh::wall_clock_text(season.end, rules)],
    };

    let mail = OutgoingMail {
        content,
        items: Vec::new(),
        expire_days: None,
        importance: MailImportance::Normal,
        reason: ActionReasonType::BATTLE_PASS_NOTIFY,
        item_limit: limit,
    };

    Some(SendMail { to: uid, mail })
}

pub(crate) fn watcher_id(id: u32) -> WatcherId {
    WatcherId::new(WatcherKind::BattlePass, id)
}

fn add_watcher(world: &mut World, player: Entity, row: &BattlePassMissionRow) {
    let config = WatcherConfig::new(&row.trigger_config, row.progress);
    watcher::add(world, player, watcher_id(row.id), &config);
}

fn save(world: &mut World, player: Entity) {
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        request(world, RequestSave { uid });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_core::basic::open_state;
    use open_shen_player_core::event::emit_player;
    use open_shen_player_core::intent::MailContent;
    use open_shen_proto::game::{BattlePassAllDataNotify, BattlePassCurScheduleUpdateNotify};
    use open_shen_resources::{DropTables, MailRow, Table};
    use open_shen_types::RewardId;

    use super::*;
    use crate::battle_pass::Track;
    use crate::battle_pass::handlers::notify_all;
    use crate::testing::*;

    fn entry(id: u32, ref_id: u32, begin: &str, end: &str) -> RawSeasonEntry {
        RawSeasonEntry {
            id,
            ref_id,
            begin: at(begin),
            end: at(end),
            conditions: Vec::new(),
            payload: Vec::new(),
        }
    }

    fn daily_refresh(harness: &mut Harness) {
        let player = harness.player;
        emit_player(
            &mut harness.world,
            player,
            PlayerEventKind::DailyRefresh { boundaries: 1 },
        );
        harness.settle();
    }

    #[test]
    fn a_new_season_resets_the_pass_and_adds_its_missions() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);

        let pass = harness.pass();

        assert_eq!(
            (pass.season_id, pass.schedule_id),
            (Some(SEASON), Some(SCHEDULE))
        );
        let missions: Vec<_> = pass.missions.keys().copied().collect();
        assert_eq!(
            missions,
            [
                DAILY_MISSION,
                SCHEDULE_MISSION,
                CROSS_MISSION,
                CYCLE_MISSION
            ]
        );
        assert!(
            pass.missions
                .values()
                .all(|&status| status == MissionStatus::Unfinished)
        );
    }

    #[test]
    fn a_new_season_of_the_same_schedule_row_resets_the_pass() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.pass_mut().level = 2;

        harness.open_season(SEASON + 1, SCHEDULE);

        let pass = harness.pass();
        assert_eq!((pass.season_id, pass.level), (Some(SEASON + 1), 0));
    }

    #[test]
    fn a_season_entry_with_conditions_or_an_unknown_row_is_skipped() {
        let mut harness = Harness::new();
        let gated = RawSeasonEntry {
            conditions: vec![(1, vec![30])],
            ..entry(
                SEASON,
                SCHEDULE,
                "2026-11-16 04:00:00",
                "2026-12-28 04:00:00",
            )
        };

        let unknown = entry(
            SEASON + 1,
            9999,
            "2026-11-16 04:00:00",
            "2026-12-28 04:00:00",
        );

        apply_battle_pass_windows(&mut harness.world, 1, [gated, unknown]);
        harness.settle();

        assert_eq!(harness.pass().season_id, None);
    }

    #[test]
    fn of_overlapping_entries_the_later_begin_runs() {
        let windows = BattlePassWindows {
            revision: Some(1),
            by_season: BTreeMap::from([
                (
                    1,
                    Season {
                        schedule_id: OLD_SCHEDULE,
                        begin: at("2026-10-01 04:00:00"),
                        end: at("2026-12-01 04:00:00"),
                        is_automatic: false,
                    },
                ),
                (
                    2,
                    Season {
                        schedule_id: SCHEDULE,
                        begin: at("2026-11-16 04:00:00"),
                        end: at("2026-12-28 04:00:00"),
                        is_automatic: false,
                    },
                ),
            ]),
        };

        assert_eq!(
            windows.current(at("2026-11-01 00:00:00")).map(|(id, _)| id),
            Some(1)
        );
        assert_eq!(windows.current(NOW).map(|(id, _)| id), Some(2));
        assert_eq!(windows.current(at("2026-12-28 04:00:00")), None);
    }

    /// The pack's seasons: `SCHEDULE` runs at `NOW`, a two day break before each next one.
    const PACK_DATES: [(u32, &str, &str); 2] = [
        (OLD_SCHEDULE, "2026-09-23 04:00:00", "2026-11-02 04:00:00"),
        (SCHEDULE, "2026-11-04 04:00:00", "2026-12-14 04:00:00"),
    ];

    /// A server whose calendar holds no battle pass entry.
    fn on_the_pack() -> Harness {
        let mut harness = Harness::new();
        harness.date_seasons(&PACK_DATES);
        apply_battle_pass_windows(&mut harness.world, 1, []);
        harness.settle();

        harness
    }

    /// The pass a day after `now`'s daily refresh.
    fn pass_on(harness: &mut Harness, now: &str) -> BattlePass {
        harness.set_now(at(now));
        daily_refresh(harness);

        harness.pass()
    }

    /// Level 12 with a claim and the paid track, last refreshed at `last_refresh`.
    fn played(season_id: u32, last_refresh: &str) -> BattlePass {
        let claim = crate::battle_pass::RewardTag {
            level: 1,
            track: Track::Paid,
            reward_id: RewardId(1),
        };

        BattlePass {
            season_id: Some(season_id),
            schedule_id: Some(SCHEDULE),
            level: 12,
            point: 300,
            track: Track::Paid,
            taken: BTreeSet::from([claim]),
            last_refresh: at(last_refresh),
            ..BattlePass::default()
        }
    }

    fn kept(pass: &BattlePass) -> (u32, u32, Track, usize) {
        (pass.level, pass.point, pass.track, pass.taken.len())
    }

    #[test]
    fn a_server_without_an_entry_runs_the_season_of_the_pack() {
        let mut harness = on_the_pack();

        assert_eq!(harness.pass().schedule_id, Some(SCHEDULE));
        let notifies = harness.sent_of::<BattlePassCurScheduleUpdateNotify>();
        let shown = notifies
            .last()
            .and_then(|notify| notify.cur_schedule.clone());
        let shown = shown.map(|schedule| (schedule.schedule_id, schedule.end_time));
        let end = u32::try_from(at("2026-12-14 04:00:00").as_secs()).unwrap();
        assert_eq!(shown, Some((SCHEDULE, end)));
    }

    #[test]
    fn past_the_dated_seasons_the_next_row_starts_over_then_the_last_one_repeats() {
        let mut harness = on_the_pack();
        harness.pass_mut().level = 12;

        let same = pass_on(&mut harness, "2026-12-13 04:00:00");
        let next = pass_on(&mut harness, "2026-12-16 04:00:00");
        harness.pass_mut().level = 7;
        let later = pass_on(&mut harness, "2027-01-20 04:00:00");
        let newest = pass_on(&mut harness, "2027-01-27 04:00:00");
        harness.pass_mut().level = 5;
        let repeated = pass_on(&mut harness, "2027-03-10 04:00:00");

        let told = |pass: &BattlePass| (pass.schedule_id, pass.level);
        assert_eq!(told(&same), (Some(SCHEDULE), 12));
        assert_eq!(told(&next), (Some(PLANNED_SCHEDULE), 0));
        assert_eq!(told(&later), (Some(PLANNED_SCHEDULE), 7));
        assert_eq!(told(&newest), (Some(TWO_PLAN_SCHEDULE), 0));
        assert_eq!(told(&repeated), (Some(TWO_PLAN_SCHEDULE), 0));
    }

    #[test]
    fn between_two_seasons_of_the_pack_the_pass_rests() {
        let mut harness = on_the_pack();
        harness.pass_mut().level = 12;
        harness.sent();

        let resting = pass_on(&mut harness, "2026-12-14 04:00:00");

        assert_eq!(resting.level, 12);
        let notifies = harness.sent_of::<BattlePassCurScheduleUpdateNotify>();
        assert!(
            notifies
                .last()
                .is_some_and(|notify| !notify.have_cur_schedule)
        );
    }

    #[test]
    fn an_update_in_the_middle_of_a_season_keeps_the_level_and_the_claims() {
        for season_id in [SEASON, SCHEDULE] {
            let mut harness = Harness::new();
            harness.date_seasons(&PACK_DATES);
            let old = played(season_id, "2026-11-17 04:00:00");
            harness.world.entity_mut(harness.player).insert(old.clone());

            harness.login();
            apply_battle_pass_windows(&mut harness.world, 1, []);
            harness.settle();
            harness.relog();

            assert_eq!(kept(&harness.pass()), kept(&old));
            assert_eq!(harness.pass().schedule_id, Some(SCHEDULE));
        }
    }

    #[test]
    fn an_entry_that_ended_hands_the_pack_s_season_a_fresh_pass_and_a_removed_one_its_own() {
        let mut ended = Harness::new();
        ended.date_seasons(&PACK_DATES);
        let old = played(SEASON, "2026-11-17 04:00:00");
        ended.world.entity_mut(ended.player).insert(old.clone());
        let mut removed = Harness::new();
        removed.date_seasons(&PACK_DATES);
        removed.world.entity_mut(removed.player).insert(old.clone());
        let entry = entry(
            SEASON,
            SCHEDULE,
            "2026-11-10 04:00:00",
            "2026-11-18 04:00:00",
        );

        apply_battle_pass_windows(&mut ended.world, 1, [entry]);
        apply_battle_pass_windows(&mut removed.world, 1, []);
        ended.settle();
        removed.settle();

        assert_eq!(kept(&ended.pass()), (0, 0, Track::Free, 0));
        assert_eq!(ended.pass().season_id, Some(PACK_SEASON | SCHEDULE));
        assert_eq!(kept(&removed.pass()), kept(&old));
    }

    #[test]
    fn an_update_under_a_running_entry_keeps_the_level_and_the_claims() {
        let mut harness = Harness::new();
        harness.date_seasons(&PACK_DATES);
        let old = played(SEASON, "2026-11-17 04:00:00");
        harness.world.entity_mut(harness.player).insert(old.clone());

        harness.open_season(SEASON, SCHEDULE);

        assert_eq!(kept(&harness.pass()), kept(&old));
        assert_eq!(harness.pass().season_id, Some(SEASON));
    }

    #[test]
    fn a_pack_naming_the_running_season_anew_keeps_the_level_and_the_claims() {
        let mut harness = on_the_pack();
        let old = played(PACK_SEASON | SCHEDULE, "2026-11-17 04:00:00");
        harness.world.entity_mut(harness.player).insert(old.clone());

        harness.date_seasons(&[(
            PLANNED_SCHEDULE,
            "2026-11-04 04:00:00",
            "2026-12-14 04:00:00",
        )]);
        let pass = pass_on(&mut harness, "2026-11-19 04:00:00");

        assert_eq!(kept(&pass), kept(&old));
        assert_eq!(pass.schedule_id, Some(PLANNED_SCHEDULE));
    }

    #[test]
    fn a_save_from_an_earlier_season_starts_over() {
        let mut harness = Harness::new();
        harness.date_seasons(&PACK_DATES);
        let old = played(SEASON, "2026-10-30 04:00:00");
        harness.world.entity_mut(harness.player).insert(old);

        apply_battle_pass_windows(&mut harness.world, 1, []);
        harness.settle();

        assert_eq!(kept(&harness.pass()), (0, 0, Track::Free, 0));
    }

    #[test]
    fn an_entry_of_the_calendar_wins_over_the_pack() {
        let mut harness = on_the_pack();

        harness.open_season(SEASON, PLANNED_SCHEDULE);

        let pass = harness.pass();
        assert_eq!(
            (pass.season_id, pass.schedule_id),
            (Some(SEASON), Some(PLANNED_SCHEDULE))
        );
    }

    #[test]
    fn a_pack_without_real_dates_or_a_switched_off_pass_runs_no_season() {
        let mut undated = Harness::new();
        undated.date_seasons(&[]);
        let mut off = Harness::new();
        off.date_seasons(&PACK_DATES);
        off.world.resource_mut::<ShopRules>().automatic_battle_pass = false;

        for harness in [&mut undated, &mut off] {
            apply_battle_pass_windows(&mut harness.world, 1, []);
            harness.settle();

            assert_eq!(harness.pass().schedule_id, None);
        }
    }

    #[test]
    fn an_older_revision_is_dropped() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);

        apply_battle_pass_windows(&mut harness.world, 1, []);
        harness.settle();

        assert_eq!(harness.pass().season_id, Some(SEASON));
    }

    #[test]
    fn a_login_before_the_first_calendar_leaves_the_pass_alone() {
        let mut harness = Harness::new();
        let saved = BattlePass {
            season_id: Some(SEASON),
            schedule_id: Some(SCHEDULE),
            level: 2,
            track: Track::Paid,
            missions: BTreeMap::from([(SCHEDULE_MISSION, MissionStatus::PointTaken)]),
            mail_sent: true,
            ..BattlePass::default()
        };

        let player = harness.player;
        harness.world.entity_mut(player).insert(saved.clone());

        harness.login();

        assert_eq!(harness.pass(), saved);
    }

    #[test]
    fn a_login_before_the_first_calendar_gets_its_running_season_once_the_calendar_lands() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.world.insert_resource(BattlePassWindows::default());
        let player = harness.player;
        harness.login();
        notify_all(&mut harness.world, player);
        let [login] = &harness.sent_of::<BattlePassAllDataNotify>()[..] else {
            panic!("one login notify expected");
        };

        assert!(!login.have_cur_schedule);
        let before = harness.pass();

        harness.open_season(SEASON, SCHEDULE);

        assert_eq!(harness.pass(), before);
        let notifies = harness.sent_of::<BattlePassCurScheduleUpdateNotify>();
        let schedule = notifies
            .last()
            .and_then(|notify| notify.cur_schedule.as_ref());
        assert_eq!(
            schedule.map(|schedule| schedule.schedule_id),
            Some(SCHEDULE)
        );
    }

    #[test]
    fn a_closed_season_leaves_the_pass_alone() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.pass_mut().level = 2;
        harness.pass_mut().track = Track::Paid;
        let before = harness.pass();

        apply_battle_pass_windows(&mut harness.world, 100, []);
        harness.settle();

        assert_eq!(harness.pass(), before);
    }

    #[test]
    fn a_season_reopened_after_a_gap_gives_no_mission_back() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.pass_mut().level = 2;
        harness
            .pass_mut()
            .missions
            .insert(SCHEDULE_MISSION, MissionStatus::PointTaken);
        apply_battle_pass_windows(&mut harness.world, 100, []);
        harness.settle();

        let reopened = entry(
            SEASON,
            SCHEDULE,
            "2026-11-16 04:00:00",
            "2026-12-28 04:00:00",
        );
        apply_battle_pass_windows(&mut harness.world, 101, [reopened]);
        harness.settle();

        let pass = harness.pass();
        assert_eq!(
            (pass.season_id, pass.schedule_id, pass.level),
            (Some(SEASON), Some(SCHEDULE), 2)
        );
        assert_eq!(
            pass.missions.get(&SCHEDULE_MISSION),
            Some(&MissionStatus::PointTaken)
        );
    }

    #[test]
    fn a_season_closing_while_online_is_notified_as_no_schedule() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.sent();

        apply_battle_pass_windows(&mut harness.world, 100, []);
        harness.settle();

        let notifies = harness.sent_of::<BattlePassCurScheduleUpdateNotify>();
        assert!(
            notifies
                .last()
                .is_some_and(|notify| !notify.have_cur_schedule)
        );
    }

    #[test]
    fn a_season_set_again_while_online_is_notified() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        apply_battle_pass_windows(&mut harness.world, 100, []);
        harness.settle();
        harness.sent();
        let reopened = entry(
            SEASON,
            SCHEDULE,
            "2026-11-16 04:00:00",
            "2026-12-28 04:00:00",
        );

        apply_battle_pass_windows(&mut harness.world, 101, [reopened]);
        harness.settle();

        let notifies = harness.sent_of::<BattlePassCurScheduleUpdateNotify>();
        assert!(
            notifies
                .last()
                .is_some_and(|notify| notify.have_cur_schedule)
        );
    }

    #[test]
    fn a_calendar_fetch_that_moves_no_season_sends_an_unchanged_pass_nothing() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        let before = harness.pass();
        harness.sent();

        harness.open_season(SEASON, SCHEDULE);

        assert_eq!(harness.pass(), before);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn without_a_season_the_cross_watchers_restart_weekly_and_add_no_missions() {
        let mut harness = Harness::new();
        apply_battle_pass_windows(&mut harness.world, 1, []);
        harness.settle();
        harness.progress_missions();
        let player = harness.player;
        let cross = |harness: &Harness| {
            let progress = watcher::progress(&harness.world, player, watcher_id(CROSS_MISSION));
            progress.map(|progress| progress.cur)
        };

        assert_eq!(cross(&harness), Some(1));

        harness.set_now(at("2026-11-23 04:00:00"));
        daily_refresh(&mut harness);

        assert_eq!(cross(&harness), Some(0));
        let pass = harness.pass();
        assert!(pass.missions.is_empty());
        assert_eq!(pass.cross_watchers, BTreeSet::from([CROSS_MISSION]));
    }

    #[test]
    fn a_weekly_refresh_at_a_later_clock_holds_the_cross_watchers_through_that_week() {
        let mut harness = Harness::new();
        apply_battle_pass_windows(&mut harness.world, 1, []);
        harness.settle();
        harness.set_now(at("2026-12-08 12:00:00"));
        daily_refresh(&mut harness);
        harness.progress_missions();
        let player = harness.player;
        let cross = |harness: &Harness| {
            let progress = watcher::progress(&harness.world, player, watcher_id(CROSS_MISSION));
            progress.map(|progress| progress.cur)
        };

        rewind_wall_clock(&mut harness.world, at("2026-11-19 12:00:00"));
        harness.settle();
        daily_refresh(&mut harness);
        let rewound = cross(&harness);
        harness.set_now(at("2026-12-14 03:59:59"));
        daily_refresh(&mut harness);
        let in_the_refreshed_week = cross(&harness);
        harness.set_now(at("2026-12-14 04:00:00"));
        daily_refresh(&mut harness);

        assert_eq!((rewound, in_the_refreshed_week), (Some(1), Some(1)));
        assert_eq!(cross(&harness), Some(0));
    }

    #[test]
    fn a_season_opening_mid_week_gets_fresh_cross_missions() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness
            .pass_mut()
            .missions
            .insert(CROSS_MISSION, MissionStatus::PointTaken);

        harness.open_season(SEASON + 1, SCHEDULE);

        assert_eq!(
            harness.pass().missions[&CROSS_MISSION],
            MissionStatus::Unfinished
        );
    }

    #[test]
    fn a_cross_mission_whose_watcher_is_done_this_week_starts_finished() {
        let mut harness = Harness::new();
        apply_battle_pass_windows(&mut harness.world, 1, []);
        harness.settle();
        harness.progress_missions();

        harness.open_season(SEASON, SCHEDULE);

        let missions = harness.pass().missions;
        assert_eq!(missions[&CROSS_MISSION], MissionStatus::Finished);
        assert_eq!(missions[&DAILY_MISSION], MissionStatus::Unfinished);
    }

    #[test]
    fn a_mission_with_no_progress_starts_finished() {
        let mut harness = Harness::new();

        harness.open_season(SEASON, TWO_PLAN_SCHEDULE);

        let missions = harness.pass().missions;
        assert_eq!(missions[&ZERO_MISSION], MissionStatus::Finished);
    }

    #[test]
    fn cycles_count_from_the_monday_of_the_season_begin() {
        let season = Season {
            schedule_id: SCHEDULE,
            begin: at("2026-11-18 04:00:00"),
            end: at("2026-12-01 04:00:00"),
            is_automatic: false,
        };

        let rules = DailyRules::default();
        let cycle = |now| cycle_at(season, &[7, 7, 7], at(now), rules);

        assert_eq!(cycle("2026-11-15 12:00:00"), Cycle::default());
        let first = Cycle {
            idx: 1,
            begin: at("2026-11-16 04:00:00"),
            end: at("2026-11-23 04:00:00"),
        };

        assert_eq!(cycle("2026-11-18 12:00:00"), first);
        let second = Cycle {
            idx: 2,
            begin: at("2026-11-23 04:00:00"),
            end: at("2026-11-30 04:00:00"),
        };

        assert_eq!(cycle("2026-11-23 04:00:00"), second);
        let last = Cycle {
            idx: 3,
            begin: at("2026-11-30 04:00:00"),
            end: at("2026-12-01 04:00:00"),
        };

        assert_eq!(cycle("2026-11-30 12:00:00"), last);
        assert_eq!(cycle("2026-12-01 04:00:00"), Cycle::default());
    }

    #[test]
    fn a_cycle_ends_at_four_local_across_both_dst_changes() {
        let rules = DailyRules {
            timezone: "America/New_York".parse().unwrap(),
            ..DailyRules::default()
        };

        let fall = Season {
            schedule_id: SCHEDULE,
            begin: at("2026-10-26 08:00:00"),
            end: at("2026-11-20 09:00:00"),
            is_automatic: false,
        };

        let spring = Season {
            begin: at("2026-03-02 09:00:00"),
            end: at("2026-03-20 08:00:00"),
            ..fall
        };

        let fall_first = cycle_at(fall, &[7, 7], at("2026-10-28 12:00:00"), rules);
        let spring_first = cycle_at(spring, &[7, 7], at("2026-03-04 12:00:00"), rules);

        assert_eq!(fall_first.end, at("2026-11-02 09:00:00"));
        assert_eq!(spring_first.end, at("2026-03-09 08:00:00"));
    }

    #[test]
    fn a_mission_at_its_target_is_finished() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);

        harness.progress_missions();

        assert_eq!(
            harness.pass().missions[&DAILY_MISSION],
            MissionStatus::Finished
        );
    }

    #[test]
    fn daily_missions_come_back_on_a_new_day() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.progress_missions();

        harness.set_now(at("2026-11-19 04:00:00"));
        daily_refresh(&mut harness);

        let missions = harness.pass().missions;
        assert_eq!(missions[&DAILY_MISSION], MissionStatus::Unfinished);
        assert_eq!(missions[&SCHEDULE_MISSION], MissionStatus::Finished);
        assert_eq!(missions[&CYCLE_MISSION], MissionStatus::Finished);
    }

    #[test]
    fn a_finished_daily_mission_restarts_after_a_relog_and_a_new_day() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.progress_missions();
        harness.relog();

        harness.set_now(at("2026-11-19 04:00:00"));
        daily_refresh(&mut harness);

        assert_eq!(
            harness.pass().missions[&DAILY_MISSION],
            MissionStatus::Unfinished
        );
        let progress = watcher::progress(&harness.world, harness.player, watcher_id(DAILY_MISSION));
        assert_eq!(progress.map(|progress| progress.cur), Some(0));
    }

    #[test]
    fn a_relog_on_a_new_day_drops_the_old_watchers_finished_event() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.progress_missions();

        harness.set_now(at("2026-11-19 04:00:00"));
        harness.relog();

        assert_eq!(
            harness.pass().missions[&DAILY_MISSION],
            MissionStatus::Unfinished
        );
        let progress = watcher::progress(&harness.world, harness.player, watcher_id(DAILY_MISSION));
        assert_eq!(progress.map(|progress| progress.cur), Some(0));
    }

    #[test]
    fn a_daily_refresh_at_a_later_clock_holds_through_that_day_after_a_rewind() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.set_now(at("2026-11-19 12:00:00"));
        daily_refresh(&mut harness);
        harness.progress_missions();

        rewind_wall_clock(&mut harness.world, at("2026-11-18 13:00:00"));
        harness.settle();
        daily_refresh(&mut harness);
        let rewound = harness.pass().missions[&DAILY_MISSION];
        harness.set_now(at("2026-11-19 12:00:00"));
        daily_refresh(&mut harness);
        let on_the_refreshed_day = harness.pass().missions[&DAILY_MISSION];
        harness.set_now(at("2026-11-20 04:00:00"));
        daily_refresh(&mut harness);

        assert_eq!(rewound, MissionStatus::Finished);
        assert_eq!(on_the_refreshed_day, MissionStatus::Finished);
        assert_eq!(
            harness.pass().missions[&DAILY_MISSION],
            MissionStatus::Unfinished
        );
    }

    #[test]
    fn cycle_missions_and_points_reset_at_each_cycle_boundary() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.progress_missions();
        harness.pass_mut().cycle_points = 700;

        harness.set_now(at("2026-11-23 04:00:00"));
        daily_refresh(&mut harness);

        let pass = harness.pass();
        assert_eq!(pass.missions[&CYCLE_MISSION], MissionStatus::Unfinished);
        assert_eq!(pass.missions[&CROSS_MISSION], MissionStatus::Unfinished);
        assert_eq!(pass.missions[&SCHEDULE_MISSION], MissionStatus::Finished);
        assert_eq!(pass.cycle_points, 0);
    }

    #[test]
    fn the_reminder_mail_goes_out_once_after_its_day_count() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        assert!(harness.mails().is_empty());

        harness.set_now(at("2026-11-19 04:00:00"));
        daily_refresh(&mut harness);
        harness.set_now(at("2026-11-20 04:00:00"));
        daily_refresh(&mut harness);

        let [mail] = harness.mails() else {
            panic!("one mail expected, got {}", harness.mails().len());
        };

        let MailContent::Template { config_id, arguments } = &mail.mail.content else {
            panic!("a template mail expected");
        };

        assert_eq!((mail.to, *config_id), (UID, MAIL_CONFIG));
        assert_eq!(arguments, &["2026-12-28 04:00:00"]);
        let reason = (mail.mail.reason, mail.mail.item_limit);
        let expected = (
            ActionReasonType::BATTLE_PASS_NOTIFY,
            ItemLimitType::BATTLE_PASS_NOTIFY_MAIL_REWARD,
        );
        assert_eq!(reason, expected);
    }

    #[test]
    fn a_reminder_mail_whose_reward_is_refused_goes_out_at_a_later_refresh() {
        let mut harness = Harness::new();
        let reward_without_a_row = RewardId(240_004);
        let mail = MailRow {
            id: MAIL_CONFIG,
            reward_id: reward_without_a_row,
            ..MailRow::default()
        };

        let mut pack = test_pack(&[]);
        pack.set_drops(DropTables {
            mails: Table::from_rows("mails", vec![mail]).unwrap(),
            ..DropTables::default()
        });

        harness.world.resource_mut::<GameData>().0 = Arc::new(pack);
        harness.open_season(SEASON, SCHEDULE);

        harness.set_now(at("2026-11-20 04:00:00"));
        daily_refresh(&mut harness);
        assert!(harness.mails().is_empty());
        assert!(!harness.pass().mail_sent);
        harness.world.resource_mut::<GameData>().0 = Arc::new(test_pack(&[]));
        harness.set_now(at("2026-11-21 04:00:00"));
        daily_refresh(&mut harness);

        assert_eq!(harness.mails().len(), 1);
        assert!(harness.pass().mail_sent);
    }

    #[test]
    fn opening_the_battle_pass_mid_session_starts_the_running_season() {
        let mut harness = Harness::new();
        harness.close_open_state(1300);
        harness.open_season(SEASON, SCHEDULE);
        harness.sent();
        let player = harness.player;

        open_state::set(&mut harness.world, player, OPEN_STATE_BATTLE_PASS, 1);
        harness.settle();

        assert_eq!(harness.pass().season_id, Some(SEASON));
        let notifies = harness.sent_of::<BattlePassCurScheduleUpdateNotify>();
        assert!(
            notifies
                .last()
                .is_some_and(|notify| notify.have_cur_schedule)
        );
    }

    #[test]
    fn a_closed_battle_pass_open_state_starts_nothing() {
        let mut harness = Harness::new();
        harness.close_open_state(1300);
        let before = harness.pass();

        harness.open_season(SEASON, SCHEDULE);

        assert_eq!(harness.pass(), before);
    }
}
