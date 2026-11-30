//! Weekly guests: who visits the tavern each week and the day each one unlocks.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_quest::api;
use open_shen_player_quest::state::QuestState;
use open_shen_proto::game::{
    GCGLevelChallengeDeleteNotify, GCGWeekChallengeInfo, GCGWeekChallengeInfoNotify,
};
use open_shen_resources::{GcgTables, GcgWeekLevelRow, GcgWeekNpcType, GcgWeekRefreshRow};
use open_shen_types::{QuestId, Uid, UnixMillis};

use crate::challenge::{self, Settle, SettleResult};
use crate::deck;
use crate::duel::StartError;
use crate::model::{GameId, GcgChallenges, GcgProgress, GcgTavern, WeekGuest, WeekState};
use crate::scene;
use crate::tavern::SCENE_BUILDER_OPEN_STATE;

/// Official `OPEN_STATE_GCG_WEEK_CHALLENGE`.
pub const WEEK_OPEN_STATE: OpenStateId = OpenStateId(3308);

const DAYS_PER_WEEK: u32 = 7;
const HOUR_MS: i64 = 3_600_000;

/// The daily reset clock the week runs on, Monday 1 to Sunday 7.
#[derive(Clone, Copy, Debug)]
pub struct WeekClock {
    pub now: UnixMillis,
    pub rules: DailyRules,
}

impl WeekClock {
    pub fn week_day(self) -> u32 {
        self.rules.timezone.week_day(self.now, self.reset_ms())
    }

    /// The reset opening week day `day` of the current week; 8 is next Monday's.
    pub fn day_start(self, day: u32) -> UnixMillis {
        let monday = self.monday(self.now);
        self.rules
            .timezone
            .day_start(monday + i64::from(day) - 1, self.reset_ms())
    }

    /// A stamp at a later clock, which only a rewind leaves, counts as this week's.
    pub fn this_week_or_later(self, at: UnixMillis) -> bool {
        self.monday(at) >= self.monday(self.now)
    }

    fn monday(self, at: UnixMillis) -> i64 {
        self.rules.timezone.monday(at, self.reset_ms())
    }

    fn reset_ms(self) -> i64 {
        i64::from(self.rules.reset_hour) * HOUR_MS
    }
}

/// What a week step reads besides the week itself.
pub struct WeekInputs<'a> {
    pub tables: &'a GcgTables,
    pub gcg_level: u32,
    pub clock: WeekClock,
    pub quests: &'a dyn Fn(QuestId) -> QuestState,
    pub is_quest: &'a dyn Fn(QuestId) -> bool,
}

/// Official `getUnlockNpcCount`, the week starting on Monday.
pub fn unlock_count(row: &GcgWeekRefreshRow, week_day: u32) -> usize {
    let days = refresh_days(row).min(week_day);
    usize::try_from(days.saturating_mul(row.daily_refresh_count)).unwrap_or(usize::MAX)
}

/// Official `getNpcUnlockTime`: the reset opening the guest's day, `None` once it opened.
pub fn unlock_time(row: &GcgWeekRefreshRow, index: usize, clock: WeekClock) -> Option<UnixMillis> {
    let index = u32::try_from(index).ok()?;
    let day = index.checked_div(row.daily_refresh_count)? + 1;
    (day > clock.week_day()).then(|| clock.day_start(day))
}

/// Official `getRefreshNpcVec`; `None` when no plan has weight.
pub fn roll(row: &GcgWeekRefreshRow, inputs: &WeekInputs, rng: &mut WorldRng) -> Option<Vec<u32>> {
    let plan = character_plan(row, rng)?;
    let mut pools = Pools::new(inputs);

    let mut guests = Vec::new();
    for day in 0..refresh_days(row) {
        let mut characters = characters_on(plan, day, row);
        for _ in 0..row.daily_refresh_count {
            let kind = if characters > 0 {
                GuestKind::Character
            } else {
                GuestKind::Normal
            };
            let Some(id) = pools.pick(kind, rng) else {
                break;
            };
            if kind == GuestKind::Character {
                characters -= 1;
            }
            guests.push(id);
        }
    }

    Some(guests)
}

/// Official `appendNpc`: kept guests stay and count against the plan's characters.
pub fn append(
    guests: &mut Vec<WeekGuest>,
    row: &GcgWeekRefreshRow,
    inputs: &WeekInputs,
    rng: &mut WorldRng,
) {
    let Some(plan) = character_plan(row, rng) else {
        return;
    };
    let mut pools = Pools::new(inputs);
    for guest in guests.iter() {
        pools.remove(guest.id);
    }

    let mut wanted = 0;
    let mut placed = 0;
    let mut index = 0;
    for day in 0..refresh_days(row) {
        wanted += characters_on(plan, day, row);
        for _ in 0..row.daily_refresh_count {
            if let Some(kept) = guests.get(index) {
                if is_character(inputs.tables, kept.id) {
                    placed += 1;
                }
            } else {
                let kind = if wanted > placed {
                    placed += 1;
                    GuestKind::Character
                } else {
                    GuestKind::Normal
                };
                if let Some(id) = pools.pick(kind, rng) {
                    guests.push(WeekGuest::new(id));
                }
            }
            index += 1;
        }
    }
}

/// Official `tryUnlockNpc` without its GM rewind; true when a guest unlocked.
pub fn try_unlock(guests: &mut [WeekGuest], inputs: &WeekInputs) -> bool {
    let Some(row) = inputs.tables.week_refresh(inputs.gcg_level) else {
        return false;
    };
    let due = unlock_count(row, inputs.clock.week_day());

    let mut unlocked = false;
    for guest in guests.iter_mut().take(due).filter(|guest| !guest.unlocked) {
        let level_id = inputs
            .tables
            .week_levels
            .get(guest.id)
            .map_or(0, |level| level.level_at(inputs.gcg_level));
        if level_id != 0 {
            guest.level_id = GameId(level_id);
            guest.unlocked = true;
            unlocked = true;
        }
    }

    unlocked
}

/// Official `isNeedRefresh`, but a refresh at a later clock holds through its own week.
pub fn needs_refresh(week: &WeekState, clock: WeekClock) -> bool {
    week.refreshed_at == UnixMillis(0) || !clock.this_week_or_later(week.refreshed_at)
}

/// Official `refreshNpcInfo`; false keeps last week's guests, as official does without a plan.
pub fn refresh(week: &mut WeekState, inputs: &WeekInputs, rng: &mut WorldRng) -> bool {
    let Some(row) = inputs.tables.week_refresh(inputs.gcg_level) else {
        return false;
    };
    let Some(ids) = roll(row, inputs, rng) else {
        return false;
    };

    start_week(week, ids, inputs);

    true
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PinError {
    #[error("the weekly guests (open state 3308) are closed")]
    NotOpen,
    #[error("no week refresh row for Invokation level {0}")]
    NoWeek(u32),
    #[error("{0} is no weekly guest")]
    NotAGuest(u32),
    #[error("weekly guest {0} is given twice")]
    Repeated(u32),
    #[error("the week holds at most {size} guests")]
    TooMany { size: usize },
}

/// A refresh to `ids`, in that order, in place of a roll; open levels and quests go unchecked.
pub fn pin(week: &mut WeekState, ids: &[u32], inputs: &WeekInputs) -> Result<(), PinError> {
    let Some(row) = inputs.tables.week_refresh(inputs.gcg_level) else {
        return Err(PinError::NoWeek(inputs.gcg_level));
    };
    let size = week_size(row);
    if ids.len() > size {
        return Err(PinError::TooMany { size });
    }

    let mut seen = BTreeSet::new();
    for &id in ids {
        if inputs.tables.week_levels.get(id).is_none() {
            return Err(PinError::NotAGuest(id));
        }
        if !seen.insert(id) {
            return Err(PinError::Repeated(id));
        }
    }

    start_week(week, ids.iter().copied(), inputs);
    Ok(())
}

fn start_week(week: &mut WeekState, ids: impl IntoIterator<Item = u32>, inputs: &WeekInputs) {
    week.guests = ids.into_iter().map(WeekGuest::new).collect();
    try_unlock(&mut week.guests, inputs);
    week.refreshed_at = inputs.clock.now;
    week.refresh_level = inputs.gcg_level;
}

/// Official `onLevelUp`; true when guests were appended or unlocked.
pub fn level_up(week: &mut WeekState, inputs: &WeekInputs, rng: &mut WorldRng) -> bool {
    let tables = inputs.tables;
    let (Some(row), Some(last)) = (
        tables.week_refresh(inputs.gcg_level),
        tables.week_refresh(week.refresh_level),
    ) else {
        return false;
    };
    if row.gcg_level == last.gcg_level {
        return false;
    }

    week.refresh_level = inputs.gcg_level;
    if week_size(row) > week.guests.len() {
        append(&mut week.guests, row, inputs, rng);
        try_unlock(&mut week.guests, inputs);
        return true;
    }

    try_unlock(&mut week.guests, inputs)
}

/// Official `notifyChallengeInfo`.
pub fn info_notify(
    week: &WeekState,
    tables: &GcgTables,
    gcg_level: u32,
    clock: WeekClock,
    npc_change: bool,
) -> GCGWeekChallengeInfoNotify {
    let row = tables.week_refresh(gcg_level);
    let guests = week.guests.iter().enumerate().map(|(index, guest)| {
        let unlock_at = row
            .filter(|_| !guest.unlocked)
            .and_then(|row| unlock_time(row, index, clock));
        GCGWeekChallengeInfo {
            unlock_time: unlock_at.map_or(0, deck::secs),
            npc_id: guest.id,
            is_finished: guest.finished_at != UnixMillis(0),
            ..GCGWeekChallengeInfo::default()
        }
    });

    GCGWeekChallengeInfoNotify {
        challenge_info_list: guests.collect(),
        next_refresh_time: deck::secs(clock.day_start(DAYS_PER_WEEK + 1)),
        is_notify_npc_change: npc_change,
        ..GCGWeekChallengeInfoNotify::default()
    }
}

/// Official `startWeekLevel`'s gate; the duel's custom params `[npc_id, refresh, finish]` in secs.
pub fn start_params(
    week: &WeekState,
    npc_id: u32,
    level_id: GameId,
    is_open: &dyn Fn(OpenStateId) -> bool,
) -> Result<Vec<u32>, StartError> {
    for state in [SCENE_BUILDER_OPEN_STATE, WEEK_OPEN_STATE] {
        if !is_open(state) {
            return Err(StartError::NotOpen(state));
        }
    }
    let Some(guest) = week.guests.iter().find(|guest| guest.id == npc_id) else {
        return Err(StartError::UnknownWeekGuest(npc_id));
    };
    if guest.level_id != level_id || !guest.unlocked {
        return Err(StartError::WeekGuestNotReady(npc_id));
    }

    let refreshed = deck::secs(week.refreshed_at);
    let finished = deck::secs(guest.finished_at);
    Ok(vec![npc_id, refreshed, finished])
}

/// Which guest a won week settle names, from its custom params.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeekSettle {
    /// This week's guest at the index, unlocked, unfinished and on the settled level.
    Current(usize),
    /// A guest of an earlier week; `finished` as it was when its duel started.
    Stale {
        finished: bool,
    },
    Refused,
}

pub fn settle_kind(week: &WeekState, level_id: GameId, custom_params: &[u32]) -> WeekSettle {
    let [npc_id, refreshed, finished, ..] = *custom_params else {
        return WeekSettle::Refused;
    };
    if refreshed != deck::secs(week.refreshed_at) {
        return WeekSettle::Stale {
            finished: finished != 0,
        };
    }

    let ready = |guest: &WeekGuest| {
        guest.level_id == level_id && guest.unlocked && guest.finished_at == UnixMillis(0)
    };
    match week.guests.iter().position(|guest| guest.id == npc_id) {
        Some(index) if ready(&week.guests[index]) => WeekSettle::Current(index),
        _ => WeekSettle::Refused,
    }
}

/// Whose week a settle finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeekFinish {
    ThisWeek,
    PastWeek,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeekSettled {
    pub result: SettleResult,
    pub finished: Option<WeekFinish>,
}

/// Official `GCGWeekChallenge::onSettle`, run instead of the level's settle.
pub fn settle(
    week: &mut WeekState,
    ch: &mut GcgChallenges,
    settle: &Settle,
    tables: &GcgTables,
    now: UnixMillis,
) -> WeekSettled {
    if !settle.is_win {
        return WeekSettled::default();
    }

    let level = settle.game_id;
    let mut finished = None;
    let result = match settle_kind(week, level, &settle.custom_params) {
        WeekSettle::Refused | WeekSettle::Stale { finished: true } => {
            challenge::proficiency(ch, settle, tables)
        }
        WeekSettle::Stale { finished: false } => {
            let result = challenge::settle(ch, settle, tables);
            if challenge::all_finished(ch, level, tables) {
                finished = Some(WeekFinish::PastWeek);
            }
            ch.finished.remove(&level);
            result
        }
        WeekSettle::Current(index) => {
            let result = challenge::settle(ch, settle, tables);
            if challenge::all_finished(ch, level, tables) {
                week.guests[index].finished_at = now;
                finished = Some(WeekFinish::ThisWeek);
            }
            result
        }
    };

    WeekSettled { result, finished }
}

/// The finished guests' levels, whose level challenges a refresh drops.
pub fn finished_levels(week: &WeekState) -> Vec<GameId> {
    let finished = week
        .guests
        .iter()
        .filter(|guest| guest.finished_at != UnixMillis(0));
    finished.map(|guest| guest.level_id).collect()
}

/// Official `notifyChallengeDelete` for a refresh; `None` when no guest finished.
pub fn delete_notify(week: &WeekState) -> Option<GCGLevelChallengeDeleteNotify> {
    let levels: BTreeSet<u32> = finished_levels(week)
        .into_iter()
        .map(|level| level.0)
        .collect();
    if levels.is_empty() {
        return None;
    }

    Some(GCGLevelChallengeDeleteNotify {
        level_id_list: levels.into_iter().collect(),
        ..GCGLevelChallengeDeleteNotify::default()
    })
}

/// Official `getRefreshDays` with the week starting on Monday.
fn refresh_days(row: &GcgWeekRefreshRow) -> u32 {
    row.refresh_days.min(DAYS_PER_WEEK)
}

fn week_size(row: &GcgWeekRefreshRow) -> usize {
    let size = refresh_days(row).saturating_mul(row.daily_refresh_count);
    usize::try_from(size).unwrap_or(usize::MAX)
}

/// Official `getCharacterNpcRefreshVec`: one plan by weight, its character guests per day.
fn character_plan<'a>(row: &'a GcgWeekRefreshRow, rng: &mut WorldRng) -> Option<&'a [u32]> {
    let plans: Vec<(&[u32], u32)> = row
        .npc_refresh_list
        .iter()
        .map(|plan| (plan.character_npc_refresh_list.as_slice(), plan.weight))
        .collect();
    rng.pick_weighted(&plans).copied()
}

/// Character guests on `day`, never more than the day's guests.
fn characters_on(plan: &[u32], day: u32, row: &GcgWeekRefreshRow) -> u32 {
    let planned = usize::try_from(day)
        .ok()
        .and_then(|day| plan.get(day))
        .copied()
        .unwrap_or(0);
    planned.min(row.daily_refresh_count)
}

fn is_character(tables: &GcgTables, id: u32) -> bool {
    tables
        .week_levels
        .get(id)
        .is_some_and(|row| GuestKind::of(row) == GuestKind::Character)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GuestKind {
    Character,
    Normal,
}

impl GuestKind {
    fn of(row: &GcgWeekLevelRow) -> Self {
        if row.npc_type == GcgWeekNpcType::Character {
            Self::Character
        } else {
            Self::Normal
        }
    }
}

/// One kind's guests: the free ones are drawn before those busy in a quest.
#[derive(Debug, Default)]
struct Pool {
    free: BTreeSet<u32>,
    busy: BTreeSet<u32>,
}

/// Official `calcNpcWeightMap`.
#[derive(Debug, Default)]
struct Pools {
    characters: Pool,
    normals: Pool,
}

impl Pools {
    fn new(inputs: &WeekInputs) -> Self {
        let mut pools = Self::default();
        for row in inputs.tables.week_levels.iter() {
            if inputs.gcg_level < row.open_gcg_level || !is_opened(row, inputs) {
                continue;
            }
            let pool = pools.of_kind(GuestKind::of(row));
            if is_busy(&row.cond_quest_list, inputs.quests) {
                pool.busy.insert(row.id);
            } else {
                pool.free.insert(row.id);
            }
        }

        pools
    }

    fn of_kind(&mut self, kind: GuestKind) -> &mut Pool {
        match kind {
            GuestKind::Character => &mut self.characters,
            GuestKind::Normal => &mut self.normals,
        }
    }

    fn remove(&mut self, id: u32) {
        for pool in [&mut self.characters, &mut self.normals] {
            pool.free.remove(&id);
            pool.busy.remove(&id);
        }
    }

    /// Official `randomSelectNpc`: free of the kind, free of the other, then busy in that order.
    fn pick(&mut self, kind: GuestKind, rng: &mut WorldRng) -> Option<u32> {
        let (same, other) = match kind {
            GuestKind::Character => (&mut self.characters, &mut self.normals),
            GuestKind::Normal => (&mut self.normals, &mut self.characters),
        };
        let order = [
            &mut same.free,
            &mut other.free,
            &mut same.busy,
            &mut other.busy,
        ];
        let ids = order.into_iter().find(|ids| !ids.is_empty())?;
        Some(take_any(ids, rng))
    }
}

/// Uniform, as official weighs every guest 1.
pub(crate) fn take_any<T: Ord + Copy>(ids: &mut BTreeSet<T>, rng: &mut WorldRng) -> T {
    let count = u32::try_from(ids.len()).unwrap_or(u32::MAX);
    let index = usize::try_from(rng.below(count)).unwrap_or_default();
    let id = *ids
        .iter()
        .nth(index)
        .expect("an index below the set's length");
    ids.remove(&id);

    id
}

/// A value no quest row holds (7.2's 101 to 103 and 201) is no gate; 4.0's 108, 205, 212 had none.
fn is_opened(row: &GcgWeekLevelRow, inputs: &WeekInputs) -> bool {
    let quest = row.open_quest_id;
    quest == QuestId(0)
        || !(inputs.is_quest)(quest)
        || (inputs.quests)(quest) == QuestState::Finished
}

/// Official `is*CondQuestAllValid`, inverted: a guest is busy while one of its quests runs.
pub(crate) fn is_busy(cond_quests: &[QuestId], quests: &dyn Fn(QuestId) -> QuestState) -> bool {
    cond_quests
        .iter()
        .any(|&quest| quests(quest) == QuestState::Unfinished)
}

/// Login with the week open: a new week's refresh and the unlocks, then the burst's notify.
pub(crate) fn on_login(world: &mut World, player: Entity, uid: Uid) {
    if !is_open(world, player, WEEK_OPEN_STATE) {
        return;
    }

    let refreshed = update(world, player, uid, |week, inputs, rng| {
        let refreshed = needs_refresh(week, inputs.clock) && refresh(week, inputs, rng);
        try_unlock(&mut week.guests, inputs);
        refreshed
    });
    send_info(world, player, uid, refreshed);
}

/// Official `onOpenStateChange`: the first week rolls when 3308 opens.
pub(crate) fn on_opened(world: &mut World, player: Entity, uid: Uid) {
    if update(world, player, uid, refresh) {
        send_info(world, player, uid, true);
        scene::broadcast(world, player, uid);
    }
}

/// Official `onDailyRefresh`, one notify for the refresh and the unlocks together.
pub(crate) fn on_daily_refresh(world: &mut World, player: Entity, uid: Uid) {
    if !is_open(world, player, WEEK_OPEN_STATE) {
        return;
    }

    let changed = update(world, player, uid, |week, inputs, rng| {
        let refreshed = needs_refresh(week, inputs.clock) && refresh(week, inputs, rng);
        let unlocked = try_unlock(&mut week.guests, inputs);
        refreshed || unlocked
    });
    if changed {
        send_info(world, player, uid, true);
        scene::broadcast(world, player, uid);
    }
}

/// Official `onLevelUp`, after the level rose.
pub(crate) fn on_level_up(world: &mut World, player: Entity, uid: Uid) {
    if is_open(world, player, WEEK_OPEN_STATE) && update(world, player, uid, level_up) {
        send_info(world, player, uid, true);
        scene::broadcast(world, player, uid);
    }
}

/// The console's `gcg week`: `pin`, notified and broadcast as a daily refresh; the unlocked ids.
pub fn pin_guests(
    world: &mut World,
    player: Entity,
    uid: Uid,
    ids: &[u32],
) -> Result<Vec<u32>, PinError> {
    if !is_open(world, player, WEEK_OPEN_STATE) {
        return Err(PinError::NotOpen);
    }

    update(world, player, uid, |week, inputs, _| pin(week, ids, inputs))?;
    send_info(world, player, uid, true);
    scene::broadcast(world, player, uid);

    let week = current_week(world, player);
    let unlocked = week.guests.iter().filter(|guest| guest.unlocked);
    Ok(unlocked.map(|guest| guest.id).collect())
}

/// Runs `step` on the player's week and seats its new guests, writing it back when it changed.
fn update<R>(
    world: &mut World,
    player: Entity,
    uid: Uid,
    step: impl FnOnce(&mut WeekState, &WeekInputs<'_>, &mut WorldRng) -> R,
) -> R {
    let data = world.resource::<GameData>().0.clone();
    let gcg_level = gcg_level(world, player);
    let clock = clock(world);
    let before = current_week(world, player);
    let scene = world
        .get::<GcgTavern>(player)
        .map(|tavern| tavern.scene.clone())
        .unwrap_or_default();

    let mut week = before.clone();
    let result = world.resource_scope(|world, mut rng: Mut<WorldRng>| {
        let reader: &World = world;
        let quests = |quest| api::state(reader, player, quest);
        let is_quest = |quest| data.quest().subs.get(quest).is_some();
        let inputs = WeekInputs {
            tables: data.gcg(),
            gcg_level,
            clock,
            quests: &quests,
            is_quest: &is_quest,
        };
        let result = step(&mut week, &inputs, &mut rng);
        scene::seat_new_guests(&mut week, &scene, data.gcg(), &mut rng);

        result
    });

    if week.refreshed_at != before.refreshed_at {
        drop_finished_levels(world, player, uid, &before);
    }
    if week != before {
        let mut entity = world.entity_mut(player);
        entity.entry::<GcgTavern>().or_default().into_mut().week = week;
    }

    result
}

/// Official `refreshNpcInfo` forgets the finished guests' level challenges before the roll.
fn drop_finished_levels(world: &mut World, player: Entity, uid: Uid, before: &WeekState) {
    let Some(notify) = delete_notify(before) else {
        return;
    };

    if let Some(mut ch) = world.get_mut::<GcgChallenges>(player) {
        for level in finished_levels(before) {
            ch.finished.remove(&level);
        }
    }
    send(world, Recipient::Player(uid), notify);
}

pub(crate) fn send_info(world: &mut World, player: Entity, uid: Uid, npc_change: bool) {
    let data = world.resource::<GameData>().0.clone();
    let week = current_week(world, player);
    let notify = info_notify(
        &week,
        data.gcg(),
        gcg_level(world, player),
        clock(world),
        npc_change,
    );
    send(world, Recipient::Player(uid), notify);
}

fn current_week(world: &World, player: Entity) -> WeekState {
    world
        .get::<GcgTavern>(player)
        .map(|tavern| tavern.week.clone())
        .unwrap_or_default()
}

fn gcg_level(world: &World, player: Entity) -> u32 {
    world
        .get::<GcgProgress>(player)
        .map_or(0, |progress| progress.level)
}

fn clock(world: &World) -> WeekClock {
    WeekClock {
        now: world.resource::<WallClock>().now(),
        rules: *world.resource::<DailyRules>(),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        GcgChallengeReward, GcgChallengeRow, GcgGameRewardRow, GcgWeekLevelCond, GcgWeekNpcRefresh,
        Table,
    };
    use open_shen_types::{Retcode, RewardId};

    use super::*;
    use crate::model::ChallengeId;

    /// Monday 2026-11-16, 04:00 UTC, the reset opening `NOW`'s week.
    const MONDAY_RESET: UnixMillis = UnixMillis(1_794_801_600_000);
    const DAY_MS: u64 = 86_400_000;
    const CHARACTERS: [u32; 4] = [201, 202, 203, 204];
    /// Normal guests a level 1 player can meet; 105 opens at level 5, 106 after quest 7.
    const NORMALS: [u32; 6] = [101, 102, 103, 104, 107, 108];
    /// Running, it makes guest 107 busy.
    const COND_QUEST: QuestId = QuestId(8);
    const OPEN_QUEST: QuestId = QuestId(7);
    /// Comes from level 1 but has no level before Invokation level 5, so stays locked.
    const NO_LEVEL_BELOW_5: u32 = 108;

    fn clock() -> WeekClock {
        WeekClock {
            now: crate::testing::NOW,
            rules: DailyRules::default(),
        }
    }

    fn guest(id: u32, npc_type: GcgWeekNpcType) -> GcgWeekLevelRow {
        let cond = |gcg_level, level_id| GcgWeekLevelCond {
            gcg_level,
            level_id,
        };

        GcgWeekLevelRow {
            id,
            npc_type,
            level_cond_list: vec![cond(1, id * 10 + 1), cond(3, id * 10 + 2)],
            ..GcgWeekLevelRow::default()
        }
    }

    fn refresh_row(
        gcg_level: u32,
        refresh_days: u32,
        daily: u32,
        plan: &[u32],
    ) -> GcgWeekRefreshRow {
        let plan = GcgWeekNpcRefresh {
            character_npc_refresh_list: plan.to_vec(),
            weight: 20,
        };
        let empty = GcgWeekNpcRefresh::default();

        GcgWeekRefreshRow {
            gcg_level,
            refresh_days,
            daily_refresh_count: daily,
            npc_refresh_list: vec![plan, empty],
        }
    }

    /// Level 1 to 3 brings one guest a day for four days, level 4 four on Monday.
    fn tables() -> GcgTables {
        let mut guests: Vec<GcgWeekLevelRow> = CHARACTERS
            .iter()
            .map(|&id| guest(id, GcgWeekNpcType::Character))
            .collect();
        guests.extend(
            [101, 102, 103, 104]
                .iter()
                .map(|&id| guest(id, GcgWeekNpcType::Normal)),
        );
        guests.push(GcgWeekLevelRow {
            open_gcg_level: 5,
            ..guest(105, GcgWeekNpcType::Normal)
        });
        guests.push(GcgWeekLevelRow {
            open_quest_id: OPEN_QUEST,
            ..guest(106, GcgWeekNpcType::Normal)
        });
        guests.push(GcgWeekLevelRow {
            cond_quest_list: vec![COND_QUEST],
            ..guest(107, GcgWeekNpcType::None)
        });
        guests.push(GcgWeekLevelRow {
            level_cond_list: vec![GcgWeekLevelCond {
                gcg_level: 5,
                level_id: 1085,
            }],
            ..guest(NO_LEVEL_BELOW_5, GcgWeekNpcType::Normal)
        });
        let refreshes = vec![
            refresh_row(1, 4, 1, &[1, 0, 0, 0]),
            refresh_row(4, 1, 4, &[1]),
        ];

        GcgTables {
            week_levels: Table::from_rows("week levels", guests).unwrap(),
            week_refreshes: Table::from_rows("week refreshes", refreshes).unwrap(),
            ..GcgTables::default()
        }
    }

    fn no_quests(_: QuestId) -> QuestState {
        QuestState::None
    }

    fn inputs<'a>(
        tables: &'a GcgTables,
        gcg_level: u32,
        quests: &'a dyn Fn(QuestId) -> QuestState,
    ) -> WeekInputs<'a> {
        WeekInputs {
            tables,
            gcg_level,
            clock: clock(),
            quests,
            is_quest: &|_| true,
        }
    }

    fn locked(ids: &[u32]) -> Vec<WeekGuest> {
        ids.iter().map(|&id| WeekGuest::new(id)).collect()
    }

    #[test]
    fn due_guests_grow_a_day_at_a_time_up_to_the_refresh_days() {
        let early = refresh_row(1, 4, 1, &[]);
        let late = refresh_row(4, 1, 4, &[]);
        let long = refresh_row(9, 9, 1, &[]);

        assert_eq!(unlock_count(&early, 1), 1);
        assert_eq!(unlock_count(&early, 3), 3);
        assert_eq!(unlock_count(&early, 7), 4);
        assert_eq!(unlock_count(&late, 1), 4);
        assert_eq!(unlock_count(&late, 7), 4);
        assert_eq!(unlock_count(&long, 7), 7);
    }

    #[test]
    fn a_guest_unlocks_at_the_reset_of_its_day() {
        let row = refresh_row(1, 4, 1, &[]);
        let idle = refresh_row(1, 4, 0, &[]);
        let thursday = UnixMillis(MONDAY_RESET.0 + 3 * DAY_MS);

        assert_eq!(clock().week_day(), 3);
        assert_eq!(unlock_time(&row, 0, clock()), None);
        assert_eq!(unlock_time(&row, 2, clock()), None);
        assert_eq!(unlock_time(&row, 3, clock()), Some(thursday));
        assert_eq!(unlock_time(&idle, 0, clock()), None);
    }

    #[test]
    fn a_roll_fills_each_day_with_the_plans_characters_first() {
        let tables = tables();
        let early = tables.week_refresh(1).unwrap();
        let late = tables.week_refresh(4).unwrap();

        for seed in 1..20 {
            let mut rng = WorldRng::from_seed(seed);

            let week = roll(early, &inputs(&tables, 1, &no_quests), &mut rng).unwrap();
            let monday = roll(late, &inputs(&tables, 4, &no_quests), &mut rng).unwrap();

            for rolled in [&week, &monday] {
                assert_eq!(rolled.len(), 4);
                assert!(CHARACTERS.contains(&rolled[0]), "{rolled:?}");
                assert!(
                    rolled[1..].iter().all(|id| NORMALS.contains(id)),
                    "{rolled:?}"
                );
                assert_eq!(rolled.iter().collect::<BTreeSet<_>>().len(), 4);
            }
        }
    }

    #[test]
    fn a_pick_falls_back_to_the_other_kind_then_to_busy_guests() {
        let busy = GcgWeekLevelRow {
            cond_quest_list: vec![COND_QUEST],
            ..guest(202, GcgWeekNpcType::Character)
        };
        let guests = vec![guest(201, GcgWeekNpcType::Character), busy];
        let tables = GcgTables {
            week_levels: Table::from_rows("week levels", guests).unwrap(),
            ..GcgTables::default()
        };
        let row = refresh_row(1, 1, 3, &[0]);
        let running = |quest: QuestId| {
            if quest == COND_QUEST {
                QuestState::Unfinished
            } else {
                QuestState::None
            }
        };

        let rolled = roll(
            &row,
            &inputs(&tables, 1, &running),
            &mut WorldRng::from_seed(1),
        );

        assert_eq!(rolled, Some(vec![201, 202]));
    }

    #[test]
    fn a_guest_below_its_open_level_or_before_its_open_quest_never_comes() {
        let tables = tables();
        let one_day_of_all = refresh_row(1, 1, 20, &[]);
        let finished = |quest: QuestId| {
            if quest == OPEN_QUEST {
                QuestState::Finished
            } else {
                QuestState::None
            }
        };
        let mut rng = WorldRng::from_seed(3);

        let low = roll(&one_day_of_all, &inputs(&tables, 1, &no_quests), &mut rng).unwrap();
        let high = roll(&one_day_of_all, &inputs(&tables, 5, &finished), &mut rng).unwrap();

        assert_eq!(low.len(), 10);
        assert!(!low.contains(&105) && !low.contains(&106));
        assert_eq!(high.len(), 12);
    }

    #[test]
    fn a_guest_whose_open_quest_has_no_quest_row_comes_ungated() {
        let tables = tables();
        let one_day_of_all = refresh_row(1, 1, 20, &[]);
        let unknown = WeekInputs {
            is_quest: &|quest| quest != OPEN_QUEST,
            ..inputs(&tables, 5, &no_quests)
        };
        let mut rng = WorldRng::from_seed(3);

        let rolled = roll(&one_day_of_all, &unknown, &mut rng).unwrap();

        assert_eq!(rolled.len(), 12);
    }

    #[test]
    fn a_roll_without_a_weighted_plan_keeps_last_weeks_guests() {
        let unweighted = GcgWeekRefreshRow {
            npc_refresh_list: vec![GcgWeekNpcRefresh::default()],
            ..refresh_row(1, 4, 1, &[])
        };
        let tables = GcgTables {
            week_refreshes: Table::from_rows("week refreshes", vec![unweighted]).unwrap(),
            ..tables()
        };
        let mut week = WeekState {
            guests: locked(&[201]),
            ..WeekState::default()
        };
        let before = week.clone();

        let refreshed = refresh(
            &mut week,
            &inputs(&tables, 1, &no_quests),
            &mut WorldRng::from_seed(1),
        );

        assert!(!refreshed);
        assert_eq!(week, before);
    }

    #[test]
    fn due_guests_unlock_at_the_level_their_conds_reach() {
        let tables = tables();
        let mut guests = locked(&[201, NO_LEVEL_BELOW_5, 101, 102]);

        let unlocked = try_unlock(&mut guests, &inputs(&tables, 3, &no_quests));

        assert!(unlocked);
        let levels: Vec<(bool, u32)> = guests
            .iter()
            .map(|guest| (guest.unlocked, guest.level_id.0))
            .collect();
        assert_eq!(levels, [(true, 2012), (false, 0), (true, 1012), (false, 0)]);
        assert!(!try_unlock(&mut guests, &inputs(&tables, 3, &no_quests)));
    }

    #[test]
    fn the_week_refreshes_once_per_monday_reset() {
        let tables = tables();
        let mut week = WeekState::default();
        assert!(needs_refresh(&week, clock()));

        let refreshed = refresh(
            &mut week,
            &inputs(&tables, 2, &no_quests),
            &mut WorldRng::from_seed(1),
        );

        assert!(refreshed);
        assert_eq!((week.refreshed_at, week.refresh_level), (clock().now, 2));
        assert_eq!(week.guests.len(), 4);
        for (index, guest) in week.guests.iter().enumerate() {
            let due = index < 3 && guest.id != NO_LEVEL_BELOW_5;
            assert_eq!(guest.unlocked, due, "{:?}", week.guests);
        }
        assert!(!needs_refresh(&week, clock()));
        week.refreshed_at = MONDAY_RESET;
        assert!(!needs_refresh(&week, clock()));
        week.refreshed_at = UnixMillis(MONDAY_RESET.0 - 1);
        assert!(needs_refresh(&week, clock()));
    }

    #[test]
    fn a_refresh_at_a_later_clock_holds_through_its_own_week_after_a_rewind() {
        let next_monday = UnixMillis(MONDAY_RESET.0 + 7 * DAY_MS);
        let week = WeekState {
            refreshed_at: UnixMillis(next_monday.0 + DAY_MS),
            ..WeekState::default()
        };
        let at = |now| WeekClock { now, ..clock() };

        let due = [
            clock().now,
            UnixMillis(next_monday.0 + 2 * DAY_MS),
            UnixMillis(next_monday.0 + 7 * DAY_MS - 1),
            UnixMillis(next_monday.0 + 7 * DAY_MS),
        ]
        .map(|now| needs_refresh(&week, at(now)));

        assert_eq!(due, [false, false, false, true]);
    }

    #[test]
    fn a_level_up_into_a_longer_week_appends_guests_and_keeps_the_old_ones() {
        let short = refresh_row(1, 2, 1, &[1, 0]);
        let long = refresh_row(4, 1, 4, &[2]);
        let tables = GcgTables {
            week_refreshes: Table::from_rows("week refreshes", vec![short, long]).unwrap(),
            ..tables()
        };
        let kept = WeekState {
            refreshed_at: MONDAY_RESET,
            refresh_level: 1,
            guests: locked(&[201, 101]),
        };

        let mut same_row = kept.clone();
        let mut week = kept.clone();
        let mut rng = WorldRng::from_seed(5);

        assert!(!level_up(
            &mut same_row,
            &inputs(&tables, 3, &no_quests),
            &mut rng
        ));
        assert_eq!(same_row, kept);
        assert!(level_up(
            &mut week,
            &inputs(&tables, 4, &no_quests),
            &mut rng
        ));
        let ids: Vec<u32> = week.guests.iter().map(|guest| guest.id).collect();
        assert_eq!(ids[..2], [201, 101]);
        assert!(CHARACTERS[1..].contains(&ids[2]), "{ids:?}");
        assert!(NORMALS.contains(&ids[3]) && ids[3] != 101, "{ids:?}");
        assert_eq!(week.refresh_level, 4);
        let unlocked = |guest: &WeekGuest| guest.unlocked || guest.id == NO_LEVEL_BELOW_5;
        assert!(week.guests.iter().all(unlocked), "{:?}", week.guests);
    }

    #[test]
    fn a_pin_refuses_an_unknown_repeated_or_extra_guest_and_keeps_the_week() {
        let tables = tables();
        let kept = this_week();
        let mut week = kept.clone();
        let pin_at = |week: &mut WeekState, gcg_level, ids: &[u32]| {
            pin(week, ids, &inputs(&tables, gcg_level, &no_quests))
        };

        let refused = [
            pin_at(&mut week, 1, &[201, 999]),
            pin_at(&mut week, 1, &[201, 101, 201]),
            pin_at(&mut week, 1, &[201, 202, 203, 204, 101]),
            pin_at(&mut week, 0, &[201]),
        ];

        let expected = [
            Err(PinError::NotAGuest(999)),
            Err(PinError::Repeated(201)),
            Err(PinError::TooMany { size: 4 }),
            Err(PinError::NoWeek(0)),
        ];
        assert_eq!(refused, expected);
        assert_eq!(week, kept);
    }

    #[test]
    fn a_pin_refreshes_to_the_given_guests_in_order_and_unlocks_the_due_ones() {
        let tables = tables();
        let mut week = this_week();
        week.guests[0].finished_at = MONDAY_RESET;
        let mut short = week.clone();

        let pinned = pin(
            &mut week,
            &[105, NO_LEVEL_BELOW_5, 106, 201],
            &inputs(&tables, 2, &no_quests),
        );
        let fewer = pin(&mut short, &[202], &inputs(&tables, 4, &no_quests));

        assert_eq!(pinned, Ok(()));
        let states = |week: &WeekState| -> Vec<(u32, bool, u32)> {
            let guests = week.guests.iter();
            guests
                .map(|guest| (guest.id, guest.unlocked, guest.level_id.0))
                .collect()
        };
        let expected = [
            (105, true, 1051),
            (NO_LEVEL_BELOW_5, false, 0),
            (106, true, 1061),
            (201, false, 0),
        ];
        assert_eq!(states(&week), expected);
        let unfinished = |guest: &WeekGuest| guest.finished_at == UnixMillis(0);
        assert!(week.guests.iter().all(unfinished));
        assert_eq!((week.refreshed_at, week.refresh_level), (clock().now, 2));
        assert_eq!(fewer, Ok(()));
        assert_eq!(states(&short), [(202, true, 2022)]);
        assert_eq!(short.refresh_level, 4);
    }

    /// Guest 201 on level 2011 and 101 on 1011, both unlocked, this week refreshed at Monday.
    fn this_week() -> WeekState {
        let mut guests = locked(&[201, 101]);
        for guest in &mut guests {
            guest.level_id = GameId(guest.id * 10 + 1);
            guest.unlocked = true;
        }

        WeekState {
            refreshed_at: MONDAY_RESET,
            refresh_level: 2,
            guests,
        }
    }

    fn all_open(_: OpenStateId) -> bool {
        true
    }

    #[test]
    fn a_week_start_needs_both_states_the_guest_its_level_and_its_unlock() {
        let week = this_week();
        let mut locked_guest = week.clone();
        locked_guest.guests[1].unlocked = false;
        let only = |open: OpenStateId| move |id: OpenStateId| id == open;

        let no_builder = start_params(&week, 201, GameId(2011), &only(WEEK_OPEN_STATE));
        let no_week = start_params(&week, 201, GameId(2011), &only(SCENE_BUILDER_OPEN_STATE));
        let missing = start_params(&week, 202, GameId(2021), &all_open);
        let other_level = start_params(&week, 201, GameId(1011), &all_open);
        let still_locked = start_params(&locked_guest, 101, GameId(1011), &all_open);

        assert_eq!(
            no_builder,
            Err(StartError::NotOpen(SCENE_BUILDER_OPEN_STATE))
        );
        assert_eq!(no_week, Err(StartError::NotOpen(WEEK_OPEN_STATE)));
        assert_eq!(missing, Err(StartError::UnknownWeekGuest(202)));
        assert_eq!(other_level, Err(StartError::WeekGuestNotReady(201)));
        assert_eq!(still_locked, Err(StartError::WeekGuestNotReady(101)));
        assert_eq!(
            missing.unwrap_err().retcode(),
            Retcode::GCG_WEEK_NPC_NOT_EXIST
        );
    }

    #[test]
    fn a_week_start_carries_the_guest_and_the_weeks_refresh_and_finish_times() {
        let mut week = this_week();
        week.guests[0].finished_at = UnixMillis(MONDAY_RESET.0 + DAY_MS);

        let fresh = start_params(&week, 101, GameId(1011), &all_open);
        let replayed = start_params(&week, 201, GameId(2011), &all_open);

        let monday = deck::secs(MONDAY_RESET);
        assert_eq!(fresh, Ok(vec![101, monday, 0]));
        assert_eq!(replayed, Ok(vec![201, monday, monday + 86_400]));
    }

    fn week_tables() -> GcgTables {
        let challenge = |id| GcgChallengeRow {
            id,
            challenge_type: "GCG_CHALLENGE_WIN".into(),
            param_list: vec![String::new(); 4],
            progress: 1,
            is_achieve_fail: false,
        };
        let reward = |challenge_id| GcgChallengeReward {
            challenge_id,
            reward_id: RewardId(challenge_id + 100),
        };
        let level = |level_id, challenges: &[u32]| GcgGameRewardRow {
            level_id,
            challenge_reward_list: challenges.iter().copied().map(reward).collect(),
            ..GcgGameRewardRow::default()
        };
        let levels = vec![level(2011, &[1, 2]), level(1011, &[1])];

        GcgTables {
            challenges: Table::from_rows("challenges", vec![challenge(1), challenge(2)]).unwrap(),
            game_rewards: Table::from_rows("rewards", levels).unwrap(),
            ..tables()
        }
    }

    fn week_won(npc_id: u32, level: u32, refreshed: UnixMillis, finished: u32) -> Settle {
        Settle {
            business_type: 8,
            game_id: GameId(level),
            is_win: true,
            custom_params: vec![npc_id, deck::secs(refreshed), finished],
            ..Settle::default()
        }
    }

    #[test]
    fn a_won_settle_of_this_week_finishes_its_guest_once_every_challenge_is_done() {
        let tables = week_tables();
        let mut week = this_week();
        let mut ch = GcgChallenges::default();
        ch.finished.insert(GameId(2011), [ChallengeId(1)].into());
        let now = clock().now;

        let lost = Settle {
            is_win: false,
            ..week_won(201, 2011, MONDAY_RESET, 0)
        };
        let lost = settle(&mut week, &mut ch, &lost, &tables, now);
        let won = settle(
            &mut week,
            &mut ch,
            &week_won(201, 2011, MONDAY_RESET, 0),
            &tables,
            now,
        );
        let again = settle(
            &mut week,
            &mut ch,
            &week_won(201, 2011, MONDAY_RESET, 0),
            &tables,
            now,
        );

        assert_eq!(lost, WeekSettled::default());
        assert_eq!(won.result.newly_finished, [ChallengeId(2)]);
        assert_eq!(won.finished, Some(WeekFinish::ThisWeek));
        assert_eq!(week.guests[0].finished_at, now);
        assert_eq!(again, WeekSettled::default());
    }

    #[test]
    fn a_settle_naming_another_guest_or_level_or_too_few_params_grants_nothing() {
        let tables = week_tables();
        let mut week = this_week();
        let mut ch = GcgChallenges::default();
        let now = clock().now;
        let short = Settle {
            custom_params: vec![201, deck::secs(MONDAY_RESET)],
            ..week_won(201, 2011, MONDAY_RESET, 0)
        };

        for refused in [
            week_won(202, 2011, MONDAY_RESET, 0),
            week_won(201, 1011, MONDAY_RESET, 0),
            short,
        ] {
            assert_eq!(
                settle_kind(&week, refused.game_id, &refused.custom_params),
                WeekSettle::Refused
            );
            let settled = settle(&mut week, &mut ch, &refused, &tables, now);
            assert!(settled.result.newly_finished.is_empty() && settled.finished.is_none());
        }
        assert!(ch.finished.is_empty());
    }

    #[test]
    fn a_settle_of_a_past_week_grants_and_drops_its_level_only_while_its_guest_was_unfinished() {
        let tables = week_tables();
        let mut week = this_week();
        let mut ch = GcgChallenges::default();
        let now = clock().now;
        let last_week = UnixMillis(MONDAY_RESET.0 - 7 * DAY_MS);

        let open = settle(
            &mut week,
            &mut ch,
            &week_won(101, 1011, last_week, 0),
            &tables,
            now,
        );
        let dropped = ch.finished.clone();
        ch.finished.insert(GameId(1011), [ChallengeId(1)].into());
        let kept = ch.finished.clone();
        let done = settle(
            &mut week,
            &mut ch,
            &week_won(101, 1011, last_week, 7),
            &tables,
            now,
        );

        assert_eq!(open.result.newly_finished, [ChallengeId(1)]);
        assert_eq!(open.finished, Some(WeekFinish::PastWeek));
        assert!(dropped.is_empty());
        assert!(done.result.newly_finished.is_empty() && done.finished.is_none());
        assert_eq!(ch.finished, kept);
        assert_eq!(week, this_week());
    }

    #[test]
    fn a_refresh_drops_the_challenges_of_the_finished_guests_only() {
        let mut week = this_week();
        week.guests[1].finished_at = clock().now;

        assert_eq!(finished_levels(&week), [GameId(1011)]);
    }

    #[test]
    fn a_refresh_notifies_the_finished_guests_levels_once_each_and_nothing_without_one() {
        let mut week = this_week();
        assert_eq!(delete_notify(&week), None);

        week.guests.push(WeekGuest {
            level_id: GameId(1011),
            ..WeekGuest::new(102)
        });
        for guest in &mut week.guests {
            guest.finished_at = clock().now;
        }
        let notify = delete_notify(&week).expect("two guests finished");

        assert_eq!(notify.level_id_list, [1011, 2011]);
    }

    #[test]
    fn a_finished_guest_shows_finished_in_the_week_notify() {
        let mut week = this_week();
        week.guests[1].finished_at = clock().now;

        let notify = info_notify(&week, &tables(), 2, clock(), false);

        let finished: Vec<bool> = notify
            .challenge_info_list
            .iter()
            .map(|info| info.is_finished)
            .collect();
        assert_eq!(finished, [false, true]);
    }

    #[test]
    fn the_week_notify_lists_unlock_times_and_next_mondays_reset() {
        let tables = tables();
        let mut guests = locked(&[201, 101, 102, 103]);
        guests[0].unlocked = true;
        let week = WeekState {
            refreshed_at: MONDAY_RESET,
            refresh_level: 2,
            guests,
        };

        let notify = info_notify(&week, &tables, 2, clock(), true);

        let thursday = deck::secs(UnixMillis(MONDAY_RESET.0 + 3 * DAY_MS));
        let listed: Vec<(u32, u32, bool)> = notify
            .challenge_info_list
            .iter()
            .map(|info| (info.npc_id, info.unlock_time, info.is_finished))
            .collect();
        assert_eq!(
            listed,
            [
                (201, 0, false),
                (101, 0, false),
                (102, 0, false),
                (103, thursday, false)
            ]
        );
        let next_monday = deck::secs(UnixMillis(MONDAY_RESET.0 + 7 * DAY_MS));
        assert_eq!(notify.next_refresh_time, next_monday);
        assert!(notify.is_notify_npc_change);
    }
}
