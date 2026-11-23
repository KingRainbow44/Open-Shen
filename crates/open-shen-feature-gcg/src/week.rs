//! Weekly guests: who visits the tavern each week and the day each one unlocks.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_quest::api;
use open_shen_player_quest::state::QuestState;
use open_shen_proto::game::{GCGWeekChallengeInfo, GCGWeekChallengeInfoNotify};
use open_shen_resources::{GcgTables, GcgWeekLevelRow, GcgWeekNpcType, GcgWeekRefreshRow};
use open_shen_types::{QuestId, Uid, UnixMillis};

use crate::deck;
use crate::model::{GameId, GcgProgress, GcgTavern, WeekGuest, WeekState};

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

    pub fn same_week(self, at: UnixMillis) -> bool {
        self.monday(at) == self.monday(self.now)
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

/// Official `isNeedRefresh`.
pub fn needs_refresh(week: &WeekState, clock: WeekClock) -> bool {
    week.refreshed_at == UnixMillis(0) || !clock.same_week(week.refreshed_at)
}

/// Official `refreshNpcInfo`; false keeps last week's guests, as official does without a plan.
pub fn refresh(week: &mut WeekState, inputs: &WeekInputs, rng: &mut WorldRng) -> bool {
    let Some(row) = inputs.tables.week_refresh(inputs.gcg_level) else {
        return false;
    };
    let Some(ids) = roll(row, inputs, rng) else {
        return false;
    };

    week.guests = ids.into_iter().map(WeekGuest::new).collect();
    try_unlock(&mut week.guests, inputs);
    week.refreshed_at = inputs.clock.now;
    week.refresh_level = inputs.gcg_level;

    true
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

/// Official `notifyChallengeInfo`; no guest is finished until the week settle exists.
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
            if inputs.gcg_level < row.open_gcg_level || !is_opened(row, inputs.quests) {
                continue;
            }
            let pool = pools.of_kind(GuestKind::of(row));
            if is_busy(row, inputs.quests) {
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
fn take_any(ids: &mut BTreeSet<u32>, rng: &mut WorldRng) -> u32 {
    let count = u32::try_from(ids.len()).unwrap_or(u32::MAX);
    let index = usize::try_from(rng.below(count)).unwrap_or_default();
    let id = *ids
        .iter()
        .nth(index)
        .expect("an index below the set's length");
    ids.remove(&id);

    id
}

fn is_opened(row: &GcgWeekLevelRow, quests: &dyn Fn(QuestId) -> QuestState) -> bool {
    row.open_quest_id == QuestId(0) || quests(row.open_quest_id) == QuestState::Finished
}

/// Official `isNpcCondQuestAllValid`, inverted: a guest is busy while one of its quests runs.
fn is_busy(row: &GcgWeekLevelRow, quests: &dyn Fn(QuestId) -> QuestState) -> bool {
    row.cond_quest_list
        .iter()
        .any(|&quest| quests(quest) == QuestState::Unfinished)
}

/// Login with the week open: a new week's refresh and the unlocks, then the burst's notify.
pub(crate) fn on_login(world: &mut World, player: Entity, uid: Uid) {
    if !is_open(world, player, WEEK_OPEN_STATE) {
        return;
    }

    let refreshed = update(world, player, |week, inputs, rng| {
        let refreshed = needs_refresh(week, inputs.clock) && refresh(week, inputs, rng);
        try_unlock(&mut week.guests, inputs);
        refreshed
    });
    send_info(world, player, uid, refreshed);
}

/// Official `onOpenStateChange`: the first week rolls when 3308 opens.
pub(crate) fn on_opened(world: &mut World, player: Entity, uid: Uid) {
    if update(world, player, refresh) {
        send_info(world, player, uid, true);
    }
}

/// Official `onDailyRefresh`, one notify for the refresh and the unlocks together.
pub(crate) fn on_daily_refresh(world: &mut World, player: Entity, uid: Uid) {
    if !is_open(world, player, WEEK_OPEN_STATE) {
        return;
    }

    let changed = update(world, player, |week, inputs, rng| {
        let refreshed = needs_refresh(week, inputs.clock) && refresh(week, inputs, rng);
        let unlocked = try_unlock(&mut week.guests, inputs);
        refreshed || unlocked
    });
    if changed {
        send_info(world, player, uid, true);
    }
}

/// Official `onLevelUp`, after the level rose.
pub(crate) fn on_level_up(world: &mut World, player: Entity, uid: Uid) {
    if is_open(world, player, WEEK_OPEN_STATE) && update(world, player, level_up) {
        send_info(world, player, uid, true);
    }
}

/// Runs `step` on the player's week, writing it back only when it changed.
fn update<R>(
    world: &mut World,
    player: Entity,
    step: impl FnOnce(&mut WeekState, &WeekInputs<'_>, &mut WorldRng) -> R,
) -> R {
    let data = world.resource::<GameData>().0.clone();
    let gcg_level = gcg_level(world, player);
    let clock = clock(world);
    let before = current_week(world, player);

    let mut week = before.clone();
    let result = world.resource_scope(|world, mut rng: Mut<WorldRng>| {
        let reader: &World = world;
        let quests = |quest| api::state(reader, player, quest);
        let inputs = WeekInputs {
            tables: data.gcg(),
            gcg_level,
            clock,
            quests: &quests,
        };
        step(&mut week, &inputs, &mut rng)
    });

    if week != before {
        let mut entity = world.entity_mut(player);
        entity.entry::<GcgTavern>().or_default().into_mut().week = week;
    }

    result
}

fn send_info(world: &mut World, player: Entity, uid: Uid, npc_change: bool) {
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
    use open_shen_resources::{GcgWeekLevelCond, GcgWeekNpcRefresh, Table};

    use super::*;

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
