//! The card game arena from the 7.2 client: the arena deck, runs, their settle count and history.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::game::{
    GCGArenaDeckInfo, GCGArenaHistoryDeckBriefInfo, GCGArenaHistoryDeckDetailInfo,
    GCGArenaHistoryScheduleInfo, GCGArenaScheduleBriefInfoNotify, GCGArenaScheduleDetailInfo,
    GCGArenaSettle, GCGCancelArenaChallengeReq, GCGCancelArenaChallengeRsp,
    GCGGetArenaHistoryDeckDetailInfoReq, GCGGetArenaHistoryDeckDetailInfoRsp,
    GCGGetArenaHistoryInfoReq, GCGGetArenaHistoryInfoRsp, GCGGetArenaHonorCharacterInfoReq,
    GCGGetArenaHonorCharacterInfoRsp, GCGGetArenaScheduleInfoReq, GCGGetArenaScheduleInfoRsp,
    GCGSetArenaDeckReq, GCGSetArenaDeckRsp, GCGStartArenaChallengeReq, GCGStartArenaChallengeRsp,
};
use open_shen_resources::GcgTables;
use open_shen_types::{Retcode, TimeZone, UnixMillis};
use tracing::warn;

use crate::deck::{self, DeckLimits};
use crate::matching::{QueuedMatch, is_arena_match};
use crate::model::{
    ArenaDeck, ArenaHistory, ArenaRun, BusinessType, Deck, DeckSlot, GcgActiveDuel, GcgArena,
    GcgCardId, GcgDeck, GcgDeckSystem,
};

/// The id of `GCGArenaValueExcelConfigData`'s only row.
pub(crate) const VALUE_ROW: u32 = 1;
/// A schedule's `endTime` names its last second, not the instant it closes.
const LAST_SECOND: Duration = Duration::from_secs(1);

/// Runtime only, rebuilt on spawn: the wall timer set at `next_change`.
#[derive(Component, Clone, Copy, Debug)]
struct ScheduleTimer(TimerId);

/// The wins and losses that end a run; a pack without the value row never ends one by count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ArenaLimits {
    wins: u32,
    fails: u32,
}

impl ArenaLimits {
    fn of(tables: &GcgTables) -> Self {
        let row = tables.arena_values.get(VALUE_ROW);
        Self {
            wins: row.map_or(u32::MAX, |row| row.win_limit),
            fails: row.map_or(u32::MAX, |row| row.fail_limit),
        }
    }
}

/// The schedule whose wall clock window holds `now`.
fn open_schedule(tables: &GcgTables, zone: TimeZone, now: UnixMillis) -> Option<u32> {
    let open = tables.arena_schedules.iter().find(|row| {
        let end = row.end_time.in_zone(zone).saturating_add(LAST_SECOND);
        row.start_time.in_zone(zone) <= now && now < end
    });
    open.map(|row| row.schedule_id)
}

/// The next instant after `now` a schedule opens or closes.
fn next_change(tables: &GcgTables, zone: TimeZone, now: UnixMillis) -> Option<UnixMillis> {
    let edges = tables.arena_schedules.iter().flat_map(|row| {
        let end = row.end_time.in_zone(zone).saturating_add(LAST_SECOND);
        [row.start_time.in_zone(zone), end]
    });
    edges.filter(|edge| *edge > now).min()
}

/// A part of another schedule ends its run, goes to history if it holds a run, and starts afresh.
fn roll_over(arena: &mut GcgArena, open: Option<u32>) {
    let open = open.unwrap_or_default();
    if arena.schedule_id == open {
        return;
    }

    end_run(arena);
    let mut history = std::mem::take(&mut arena.history);
    if !arena.runs.is_empty() {
        let past = ArenaHistory {
            schedule_id: arena.schedule_id,
            best_wins: arena.best_wins,
            runs: std::mem::take(&mut arena.runs),
        };
        add_history(&mut history, past);
    }

    *arena = GcgArena {
        schedule_id: open,
        history,
        ..GcgArena::default()
    };
}

/// A schedule seen again (a wall clock shifted back and forth) joins its entry, not a second one.
fn add_history(history: &mut Vec<ArenaHistory>, past: ArenaHistory) {
    let Some(entry) = history
        .iter_mut()
        .find(|entry| entry.schedule_id == past.schedule_id)
    else {
        return history.push(past);
    };
    entry.best_wins = entry.best_wins.max(past.best_wins);
    entry.runs.extend(past.runs);
}

fn set_deck(
    arena: &mut GcgArena,
    schedule_id: u32,
    saved: Option<&Deck>,
    tables: &GcgTables,
    limits: &DeckLimits,
) -> Result<(), Retcode> {
    check_schedule(arena, schedule_id)?;
    if arena.in_challenge {
        return Err(Retcode::GCG_ARENA_IN_CHALLENGE_CANNOT_SET_DECK);
    }
    let Some(saved) = saved.filter(|saved| deck::is_valid(saved, tables, limits)) else {
        return Err(Retcode::GCG_ARENA_DECK_INVALID);
    };

    arena.deck = Some(ArenaDeck {
        name: saved.name.clone(),
        characters: saved.characters.clone(),
        cards: saved.cards.clone(),
    });

    Ok(())
}

/// Zeroes the last run's counts.
fn start(arena: &mut GcgArena, schedule_id: u32) -> Result<(), Retcode> {
    check_schedule(arena, schedule_id)?;
    if arena.deck.is_none() {
        return Err(Retcode::GCG_ARENA_DECK_NOT_SET);
    }
    if arena.in_challenge {
        return Err(Retcode::FAIL);
    }

    arena.in_challenge = true;
    arena.wins = 0;
    arena.fails = 0;

    Ok(())
}

/// Ends the run as it stands.
fn cancel(arena: &mut GcgArena, schedule_id: u32) -> Result<(), Retcode> {
    check_schedule(arena, schedule_id)?;
    if !arena.in_challenge {
        return Err(Retcode::FAIL);
    }
    end_run(arena);
    Ok(())
}

/// An `ARENA` settle on a running run; `None` outside one, where nothing counts.
fn count(arena: &mut GcgArena, is_win: bool, limits: ArenaLimits) -> Option<GCGArenaSettle> {
    if !arena.in_challenge {
        return None;
    }

    if is_win {
        arena.wins += 1;
    } else {
        arena.fails += 1;
    }
    arena.best_wins = arena.best_wins.max(arena.wins);
    if arena.wins >= limits.wins || arena.fails >= limits.fails {
        end_run(arena);
    }

    Some(GCGArenaSettle {
        cur_win_count: arena.wins,
        cur_fail_count: arena.fails,
        ..GCGArenaSettle::default()
    })
}

/// The row's `endTime` in unix seconds; the 7.2 arena page reads 0 as "This event has finished".
fn schedule_end_time(tables: &GcgTables, zone: TimeZone, schedule_id: u32) -> u32 {
    let Some(row) = tables.arena_schedules.get(schedule_id) else {
        return 0;
    };

    u32::try_from(row.end_time.in_zone(zone).as_secs()).unwrap_or(u32::MAX)
}

fn detail(arena: &GcgArena, tables: &GcgTables, zone: TimeZone) -> GCGArenaScheduleDetailInfo {
    GCGArenaScheduleDetailInfo {
        deck_info: Some(deck_info(arena)),
        is_in_challenge: arena.in_challenge,
        cur_win_count: arena.wins,
        schedule_id: arena.schedule_id,
        cur_fail_count: arena.fails,
        best_win_count: arena.best_wins,
        schedule_end_time: schedule_end_time(tables, zone, arena.schedule_id),
        ..GCGArenaScheduleDetailInfo::default()
    }
}

fn history(arena: &GcgArena) -> Vec<GCGArenaHistoryScheduleInfo> {
    let brief = |run: &ArenaRun| GCGArenaHistoryDeckBriefInfo {
        character_card_list: card_ids(&run.deck.characters),
        win_count: run.wins,
        ..GCGArenaHistoryDeckBriefInfo::default()
    };
    let schedule = |past: &ArenaHistory| GCGArenaHistoryScheduleInfo {
        deck_brief_info_list: past.runs.iter().map(brief).collect(),
        schedule_id: past.schedule_id,
        best_win_count: past.best_wins,
        ..GCGArenaHistoryScheduleInfo::default()
    };
    arena.history.iter().map(schedule).collect()
}

/// The run at `index` (0-based, as the briefs are listed) of a past schedule.
fn deck_detail(
    arena: &GcgArena,
    schedule_id: u32,
    index: u32,
) -> Option<GCGArenaHistoryDeckDetailInfo> {
    let past = arena
        .history
        .iter()
        .find(|past| past.schedule_id == schedule_id)?;
    let run = past.runs.get(usize::try_from(index).ok()?)?;
    Some(GCGArenaHistoryDeckDetailInfo {
        card_list: card_ids(&run.deck.cards),
        character_card_list: card_ids(&run.deck.characters),
        win_count: run.wins,
        ..GCGArenaHistoryDeckDetailInfo::default()
    })
}

pub(crate) fn on_schedule_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GCGGetArenaScheduleInfoReq,
) -> GCGGetArenaScheduleInfoRsp {
    let zone = world.resource::<DailyRules>().timezone;
    let data = world.resource::<GameData>().0.clone();
    let open = edit(world, ctx.player, |arena| {
        (arena.schedule_id != 0).then(|| detail(arena, data.gcg(), zone))
    });
    let Some(detail) = open else {
        return GCGGetArenaScheduleInfoRsp {
            retcode: Retcode::GCG_ARENA_SCHEDULE_INACTIVE.0,
            ..GCGGetArenaScheduleInfoRsp::default()
        };
    };
    GCGGetArenaScheduleInfoRsp {
        detail_info: Some(detail),
        ..GCGGetArenaScheduleInfoRsp::default()
    }
}

pub(crate) fn on_set_deck(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGSetArenaDeckReq,
) -> GCGSetArenaDeckRsp {
    let data = world.resource::<GameData>().0.clone();
    let limits = DeckLimits::load(data.gcg(), &data.item().const_values);
    let saved = world
        .get::<GcgDeckSystem>(ctx.player)
        .and_then(|sys| sys.decks.get(&DeckSlot(req.deck_id)))
        .cloned();

    let (done, info) = edit(world, ctx.player, |arena| {
        let done = set_deck(arena, req.schedule_id, saved.as_ref(), data.gcg(), &limits);
        (done, deck_info(arena))
    });

    GCGSetArenaDeckRsp {
        deck_info: Some(info),
        retcode: done.err().unwrap_or(Retcode::SUCC).0,
        schedule_id: req.schedule_id,
        ..GCGSetArenaDeckRsp::default()
    }
}

pub(crate) fn on_start(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGStartArenaChallengeReq,
) -> GCGStartArenaChallengeRsp {
    let in_mp = WorldFacts::of(world, ctx.player).in_mp();
    let free = check_no_arena_duel(world, ctx.player);
    let zone = world.resource::<DailyRules>().timezone;
    let data = world.resource::<GameData>().0.clone();
    let (done, info) = edit(world, ctx.player, |arena| {
        let done = if in_mp {
            Err(Retcode::GCG_ARENA_START_CHALLENGE_IN_MP_MODE)
        } else {
            free.and_then(|()| start(arena, req.schedule_id))
        };
        (done, detail(arena, data.gcg(), zone))
    });
    GCGStartArenaChallengeRsp {
        schedule_detail_info: Some(info),
        retcode: done.err().unwrap_or(Retcode::SUCC).0,
        ..GCGStartArenaChallengeRsp::default()
    }
}

pub(crate) fn on_cancel(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGCancelArenaChallengeReq,
) -> GCGCancelArenaChallengeRsp {
    let free = check_no_arena_duel(world, ctx.player);
    let zone = world.resource::<DailyRules>().timezone;
    let data = world.resource::<GameData>().0.clone();
    let (done, info) = edit(world, ctx.player, |arena| {
        let done = free.and_then(|()| cancel(arena, req.schedule_id));
        (done, detail(arena, data.gcg(), zone))
    });
    GCGCancelArenaChallengeRsp {
        schedule_detail_info: Some(info),
        retcode: done.err().unwrap_or(Retcode::SUCC).0,
        ..GCGCancelArenaChallengeRsp::default()
    }
}

pub(crate) fn on_history(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GCGGetArenaHistoryInfoReq,
) -> GCGGetArenaHistoryInfoRsp {
    let listed = edit(world, ctx.player, |arena| history(arena));
    GCGGetArenaHistoryInfoRsp {
        schedule_info_list: listed,
        ..GCGGetArenaHistoryInfoRsp::default()
    }
}

pub(crate) fn on_history_deck(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGGetArenaHistoryDeckDetailInfoReq,
) -> GCGGetArenaHistoryDeckDetailInfoRsp {
    let found = edit(world, ctx.player, |arena| {
        deck_detail(arena, req.schedule_id, req.deck_index)
    });
    let retcode = if found.is_some() {
        Retcode::SUCC
    } else {
        Retcode::FAIL
    };
    GCGGetArenaHistoryDeckDetailInfoRsp {
        deck_detail_info: found,
        deck_index: req.deck_index,
        retcode: retcode.0,
        schedule_id: req.schedule_id,
        ..GCGGetArenaHistoryDeckDetailInfoRsp::default()
    }
}

/// No honor characters: what the page counts for them is not recovered.
pub(crate) fn on_honor(
    _: &mut World,
    _: &HandlerCtx,
    req: GCGGetArenaHonorCharacterInfoReq,
) -> GCGGetArenaHonorCharacterInfoRsp {
    GCGGetArenaHonorCharacterInfoRsp {
        schedule_id: req.schedule_id,
        ..GCGGetArenaHonorCharacterInfoRsp::default()
    }
}

/// The login burst's entry, after the roll over.
pub(crate) fn brief_notify(world: &mut World, player: Entity) -> GCGArenaScheduleBriefInfoNotify {
    edit(world, player, |arena| GCGArenaScheduleBriefInfoNotify {
        cur_schedule_id: arena.schedule_id,
        is_in_challenge: arena.in_challenge,
        ..GCGArenaScheduleBriefInfoNotify::default()
    })
}

/// Rolls over at a schedule edge; a changed schedule re-sends the login brief.
pub(crate) fn refresh(world: &mut World, player: Entity) {
    let before = world.get::<GcgArena>(player).map(|arena| arena.schedule_id);
    let brief = brief_notify(world, player);
    if before != Some(brief.cur_schedule_id)
        && let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0)
    {
        send(world, Recipient::Player(uid), brief);
    }
    arm_timer(world, player);
}

/// The deck of the running run, which an arena match seats.
pub(crate) fn run_deck(world: &World, player: Entity) -> Option<GcgDeck> {
    let arena = world
        .get::<GcgArena>(player)
        .filter(|arena| arena.in_challenge)?;
    let deck = arena.deck.as_ref()?;

    Some(GcgDeck {
        characters: deck.characters.clone(),
        cards: deck.cards.clone(),
        ..GcgDeck::default()
    })
}

/// Arms the timer the save does not keep; the roll over itself waits for login.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    arm_timer(world, player);
}

/// The count for `GCGSettleNotify.arena_settle`, on the duel's run even past its schedule.
pub(crate) fn on_settle(world: &mut World, player: Entity, is_win: bool) -> Option<GCGArenaSettle> {
    let data = world.resource::<GameData>().0.clone();
    let limits = ArenaLimits::of(data.gcg());
    edit(world, player, |arena| count(arena, is_win, limits))
}

fn arm_timer(world: &mut World, player: Entity) {
    if let Some(ScheduleTimer(old)) = world.get::<ScheduleTimer>(player).copied() {
        open_shen_ecs::timer::cancel(world, old);
        world.entity_mut(player).remove::<ScheduleTimer>();
    }

    let zone = world.resource::<DailyRules>().timezone;
    let now = world.resource::<WallClock>().now();
    let data = world.resource::<GameData>().0.clone();
    let Some(next) = next_change(data.gcg(), zone, now) else {
        return;
    };

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_millis(next.0 - now.0),
        repeat: Repeat::Once,
        owner: player,
        callback: timer_fired,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            world.entity_mut(player).insert(ScheduleTimer(id));
        }
        Err(error) => warn!("arena schedule timer not set: {error}"),
    }
}

fn timer_fired(world: &mut World, fired: Fired) {
    world.entity_mut(fired.owner).remove::<ScheduleTimer>();
    refresh(world, fired.owner);
}

fn check_schedule(arena: &GcgArena, schedule_id: u32) -> Result<(), Retcode> {
    match arena.schedule_id {
        0 => Err(Retcode::GCG_ARENA_SCHEDULE_INACTIVE),
        open if open != schedule_id => Err(Retcode::GCG_ARENA_SCHEDULE_NOT_MATCH),
        _ => Ok(()),
    }
}

/// A start or cancel mid-duel or queued for one would split the run from the duel it counts on.
fn check_no_arena_duel(world: &World, player: Entity) -> Result<(), Retcode> {
    if in_arena_duel(world, player) {
        return Err(Retcode::FAIL);
    }
    if queued_for_arena(world, player) {
        return Err(Retcode::GCG_IN_MATCH);
    }
    Ok(())
}

fn queued_for_arena(world: &World, player: Entity) -> bool {
    let hook = world.get_resource::<QueuedMatch>().and_then(|hook| hook.of);
    let queued = hook.and_then(|of| of(world, player));
    let data = &world.resource::<GameData>().0;
    queued.is_some_and(|match_id| is_arena_match(data.gcg(), match_id))
}

fn in_arena_duel(world: &World, player: Entity) -> bool {
    let duel = world.get::<GcgActiveDuel>(player);
    duel.is_some_and(|duel| duel.business == BusinessType::Arena)
}

/// The running run, if any, is kept for history with the deck it was played with.
fn end_run(arena: &mut GcgArena) {
    if !arena.in_challenge {
        return;
    }
    arena.in_challenge = false;
    let run = ArenaRun {
        deck: arena.deck.clone().unwrap_or_default(),
        wins: arena.wins,
    };
    arena.runs.push(run);
}

fn deck_info(arena: &GcgArena) -> GCGArenaDeckInfo {
    let deck = arena.deck.clone().unwrap_or_default();
    GCGArenaDeckInfo {
        card_list: card_ids(&deck.cards),
        character_card_list: card_ids(&deck.characters),
        name: deck.name,
        is_set: arena.deck.is_some(),
        ..GCGArenaDeckInfo::default()
    }
}

fn card_ids(cards: &[GcgCardId]) -> Vec<u32> {
    cards.iter().map(|card| card.0).collect()
}

/// Rolls over unless an arena duel has yet to settle; a new part saves once it holds a deck or run.
fn edit<T>(world: &mut World, player: Entity, change: impl FnOnce(&mut GcgArena) -> T) -> T {
    let zone = world.resource::<DailyRules>().timezone;
    let now = world.resource::<WallClock>().now();
    let data = world.resource::<GameData>().0.clone();
    let open = open_schedule(data.gcg(), zone, now);

    let saved = world.get::<GcgArena>(player).cloned();
    let unused = saved.is_none();
    let before = saved.unwrap_or_default();
    let mut arena = before.clone();
    if !in_arena_duel(world, player) {
        roll_over(&mut arena, open);
    }
    let out = change(&mut arena);

    let still_unused = unused && holds_only_its_schedule(&arena);
    if arena != before && !still_unused {
        world.entity_mut(player).insert(arena);
    }

    out
}

fn holds_only_its_schedule(arena: &GcgArena) -> bool {
    let bare = GcgArena {
        schedule_id: arena.schedule_id,
        ..GcgArena::default()
    };
    *arena == bare
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_proto::game::gcg_settle_notify::Detail;
    use open_shen_proto::game::{GCGGameBusinessType, GCGSettleNotify};
    use open_shen_resources::LocalTime;

    use super::*;
    use crate::challenge::Settle;
    use crate::duel::apply_settle;
    use crate::model::GameId;
    use crate::testing::{ARENA_SCHEDULE, Harness, NOW, UID, gcg_tables};

    const LIMITS: ArenaLimits = ArenaLimits { wins: 5, fails: 3 };

    fn ids(list: &[u32]) -> Vec<GcgCardId> {
        list.iter().copied().map(GcgCardId).collect()
    }

    /// Slot 1 holds a valid deck of the test pack, slot 2 one card short.
    fn decks() -> GcgDeckSystem {
        let valid = Deck {
            name: "arena".into(),
            characters: ids(&[1, 2]),
            cards: ids(&[101, 102, 103, 104]),
            ..Deck::default()
        };
        let short = Deck {
            cards: ids(&[101, 102, 103]),
            ..valid.clone()
        };
        let mut sys = GcgDeckSystem::default();
        sys.decks.insert(DeckSlot(1), valid);
        sys.decks.insert(DeckSlot(2), short);

        sys
    }

    fn limits() -> DeckLimits {
        let tables = gcg_tables();
        DeckLimits::load(&tables, &open_shen_resources::ConstValues::default())
    }

    fn fresh() -> GcgArena {
        GcgArena {
            schedule_id: ARENA_SCHEDULE,
            ..GcgArena::default()
        }
    }

    fn with_deck() -> GcgArena {
        let sys = decks();
        let saved = sys.decks.get(&DeckSlot(1));
        let mut arena = fresh();
        let set = set_deck(&mut arena, ARENA_SCHEDULE, saved, &gcg_tables(), &limits());
        assert_eq!(set, Ok(()));

        arena
    }

    fn running() -> GcgArena {
        let mut arena = with_deck();
        assert_eq!(start(&mut arena, ARENA_SCHEDULE), Ok(()));
        arena
    }

    #[test]
    fn the_arena_deck_is_a_copy_that_later_edits_of_the_saved_deck_leave_alone() {
        let mut harness = Harness::new();
        harness.world.entity_mut(harness.player).insert(decks());
        let set = GCGSetArenaDeckReq {
            deck_id: 1,
            schedule_id: ARENA_SCHEDULE,
            ..GCGSetArenaDeckReq::default()
        };

        let ctx = harness.ctx(1);
        let rsp = on_set_deck(&mut harness.world, &ctx, set);
        let mut sys = harness
            .world
            .get_mut::<GcgDeckSystem>(harness.player)
            .unwrap();
        sys.decks.get_mut(&DeckSlot(1)).unwrap().cards = ids(&[105, 106, 107, 108]);
        let info = on_schedule_info(
            &mut harness.world,
            &ctx,
            GCGGetArenaScheduleInfoReq::default(),
        );

        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        assert_eq!(rsp.schedule_id, ARENA_SCHEDULE);
        let kept = info.detail_info.unwrap().deck_info.unwrap();
        assert_eq!(kept.card_list, [101, 102, 103, 104]);
        assert_eq!(kept.character_card_list, [1, 2]);
        assert_eq!(kept.name, "arena");
        assert!(kept.is_set);
    }

    #[test]
    fn setting_the_deck_refuses_another_schedule_a_running_run_and_an_invalid_deck() {
        let (sys, tables, limits) = (decks(), gcg_tables(), limits());
        let set = |arena: &mut GcgArena, schedule_id, slot| {
            let saved = sys.decks.get(&DeckSlot(slot));
            set_deck(arena, schedule_id, saved, &tables, &limits)
        };

        let mut closed = GcgArena::default();
        assert_eq!(
            set(&mut closed, ARENA_SCHEDULE, 1),
            Err(Retcode::GCG_ARENA_SCHEDULE_INACTIVE)
        );
        assert_eq!(
            set(&mut fresh(), ARENA_SCHEDULE + 1, 1),
            Err(Retcode::GCG_ARENA_SCHEDULE_NOT_MATCH)
        );
        assert_eq!(
            set(&mut running(), ARENA_SCHEDULE, 1),
            Err(Retcode::GCG_ARENA_IN_CHALLENGE_CANNOT_SET_DECK)
        );
        assert_eq!(
            set(&mut fresh(), ARENA_SCHEDULE, 2),
            Err(Retcode::GCG_ARENA_DECK_INVALID)
        );
        assert_eq!(
            set(&mut fresh(), ARENA_SCHEDULE, 3),
            Err(Retcode::GCG_ARENA_DECK_INVALID)
        );
    }

    #[test]
    fn a_start_needs_a_set_deck_and_no_run_and_zeroes_the_last_run_s_counts() {
        let mut bare = fresh();
        assert_eq!(
            start(&mut bare, ARENA_SCHEDULE),
            Err(Retcode::GCG_ARENA_DECK_NOT_SET)
        );
        let mut arena = with_deck();
        arena.wins = 2;
        arena.fails = 3;
        arena.best_wins = 2;

        assert_eq!(start(&mut arena, ARENA_SCHEDULE), Ok(()));

        assert!(arena.in_challenge);
        assert_eq!((arena.wins, arena.fails, arena.best_wins), (0, 0, 2));
        assert_eq!(start(&mut arena, ARENA_SCHEDULE), Err(Retcode::FAIL));
    }

    #[test]
    fn a_start_in_co_op_is_refused_with_its_own_retcode() {
        let mut harness = Harness::new();
        let co_op = WorldFacts {
            players: 2,
            ..WorldFacts::default()
        };
        harness
            .world
            .entity_mut(harness.player)
            .insert((with_deck(), co_op));
        let req = GCGStartArenaChallengeReq {
            schedule_id: ARENA_SCHEDULE,
            ..GCGStartArenaChallengeReq::default()
        };

        let ctx = harness.ctx(1);
        let rsp = on_start(&mut harness.world, &ctx, req);

        let refused = Retcode::GCG_ARENA_START_CHALLENGE_IN_MP_MODE;
        assert_eq!(Retcode(rsp.retcode), refused);
        assert!(!rsp.schedule_detail_info.unwrap().is_in_challenge);
    }

    #[test]
    fn a_cancel_outside_a_run_fails_and_inside_one_keeps_the_run_for_history() {
        let mut idle = with_deck();
        assert_eq!(cancel(&mut idle, ARENA_SCHEDULE), Err(Retcode::FAIL));
        let mut arena = running();
        count(&mut arena, true, LIMITS);

        assert_eq!(cancel(&mut arena, ARENA_SCHEDULE), Ok(()));

        assert!(!arena.in_challenge);
        assert_eq!(arena.runs.len(), 1);
        assert_eq!(arena.runs[0].wins, 1);
        assert_eq!(arena.runs[0].deck.cards, ids(&[101, 102, 103, 104]));
    }

    #[test]
    fn the_settle_counts_wins_and_fails_and_the_third_loss_ends_the_run() {
        let mut arena = running();

        let won = count(&mut arena, true, LIMITS).unwrap();
        count(&mut arena, false, LIMITS);
        count(&mut arena, false, LIMITS);
        assert!(arena.in_challenge);
        let last = count(&mut arena, false, LIMITS).unwrap();

        assert_eq!((won.cur_win_count, won.cur_fail_count), (1, 0));
        assert_eq!((last.cur_win_count, last.cur_fail_count), (1, 3));
        assert!(!arena.in_challenge);
        assert_eq!(arena.runs.len(), 1);
        assert_eq!(arena.runs[0].wins, 1);
        assert_eq!(arena.best_wins, 1);
    }

    #[test]
    fn the_fifth_win_ends_the_run_and_the_best_win_count_keeps_the_most() {
        let mut arena = running();
        for _ in 0..5 {
            count(&mut arena, true, LIMITS);
        }
        assert!(!arena.in_challenge);
        assert_eq!(arena.best_wins, 5);

        assert_eq!(start(&mut arena, ARENA_SCHEDULE), Ok(()));
        count(&mut arena, true, LIMITS);

        assert_eq!((arena.wins, arena.best_wins), (1, 5));
        assert_eq!(arena.runs.len(), 1);
    }

    #[test]
    fn a_settle_outside_a_run_counts_nothing() {
        let mut arena = with_deck();
        assert_eq!(count(&mut arena, true, LIMITS), None);
        assert_eq!(arena, with_deck());
    }

    #[test]
    fn a_new_schedule_moves_a_played_one_to_history_and_an_unplayed_one_leaves_none() {
        let mut played = running();
        count(&mut played, true, LIMITS);
        cancel(&mut played, ARENA_SCHEDULE).unwrap();
        assert_eq!(start(&mut played, ARENA_SCHEDULE), Ok(()));
        count(&mut played, true, LIMITS);
        count(&mut played, true, LIMITS);

        roll_over(&mut played, Some(ARENA_SCHEDULE + 1));
        let mut unplayed = with_deck();
        roll_over(&mut unplayed, None);

        assert_eq!(played.schedule_id, ARENA_SCHEDULE + 1);
        assert_eq!((played.deck.as_ref(), played.in_challenge), (None, false));
        assert_eq!(played.history.len(), 1);
        let past = &played.history[0];
        assert_eq!((past.schedule_id, past.best_wins), (ARENA_SCHEDULE, 2));
        let wins: Vec<_> = past.runs.iter().map(|run| run.wins).collect();
        assert_eq!(wins, [1, 2]);
        assert_eq!(unplayed, GcgArena::default());
    }

    #[test]
    fn a_schedule_played_again_after_a_clock_shift_joins_its_history_entry() {
        let mut arena = running();
        count(&mut arena, true, LIMITS);
        roll_over(&mut arena, Some(1));
        roll_over(&mut arena, Some(ARENA_SCHEDULE));
        arena.deck = with_deck().deck;
        assert_eq!(start(&mut arena, ARENA_SCHEDULE), Ok(()));
        count(&mut arena, true, LIMITS);
        count(&mut arena, true, LIMITS);

        roll_over(&mut arena, Some(ARENA_SCHEDULE + 1));

        assert_eq!(arena.history.len(), 1);
        let past = &arena.history[0];
        assert_eq!((past.schedule_id, past.best_wins), (ARENA_SCHEDULE, 2));
        let wins: Vec<_> = past.runs.iter().map(|run| run.wins).collect();
        assert_eq!(wins, [1, 2]);
    }

    #[test]
    fn history_lists_past_runs_and_details_a_run_by_its_index() {
        let mut arena = running();
        count(&mut arena, true, LIMITS);
        cancel(&mut arena, ARENA_SCHEDULE).unwrap();
        roll_over(&mut arena, Some(ARENA_SCHEDULE + 1));

        let listed = history(&arena);
        let detail = deck_detail(&arena, ARENA_SCHEDULE, 0).unwrap();

        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].schedule_id, ARENA_SCHEDULE);
        assert_eq!(listed[0].best_win_count, 1);
        let brief = &listed[0].deck_brief_info_list;
        assert_eq!(brief.len(), 1);
        assert_eq!(
            (brief[0].character_card_list.clone(), brief[0].win_count),
            (vec![1, 2], 1)
        );
        assert_eq!(detail.card_list, [101, 102, 103, 104]);
        assert_eq!(detail.character_card_list, [1, 2]);
        assert_eq!(detail.win_count, 1);
        assert_eq!(deck_detail(&arena, ARENA_SCHEDULE, 1), None);
        assert_eq!(deck_detail(&arena, ARENA_SCHEDULE + 1, 0), None);
    }

    #[test]
    fn the_open_schedule_runs_from_its_start_to_the_end_of_its_last_second() {
        let tables = gcg_tables();
        let zone = TimeZone::default();
        let at = |text: &str| LocalTime::parse(text).unwrap().in_zone(zone);
        let open = |now| open_schedule(&tables, zone, now);

        assert_eq!(open(at("2026-11-16 03:59:59")), Some(1));
        assert_eq!(open(at("2026-11-16 04:00:00")), Some(ARENA_SCHEDULE));
        assert_eq!(open(at("2026-12-01 03:59:59")), Some(ARENA_SCHEDULE));
        assert_eq!(open(at("2026-12-01 04:00:00")), None);
        assert_eq!(open(at("2026-11-01 03:59:59")), None);
        assert_eq!(open(NOW), Some(ARENA_SCHEDULE));
    }

    #[test]
    fn the_detail_counts_down_to_its_schedule_s_end_time_and_an_unknown_one_to_0() {
        let tables = gcg_tables();
        let zone: TimeZone = "Etc/GMT+5".parse().unwrap();
        let end = LocalTime::parse("2026-12-01 03:59:59")
            .unwrap()
            .in_zone(zone);
        let open = GcgArena {
            schedule_id: ARENA_SCHEDULE,
            ..GcgArena::default()
        };
        let unknown = GcgArena {
            schedule_id: 9,
            ..GcgArena::default()
        };

        let counted = detail(&open, &tables, zone).schedule_end_time;
        assert_eq!(u64::from(counted), end.as_secs());
        assert_eq!(detail(&unknown, &tables, zone).schedule_end_time, 0);
    }

    #[test]
    fn the_limits_come_from_the_value_row_and_without_it_never_end_a_run() {
        let none = GcgTables::default();
        assert_eq!(ArenaLimits::of(&gcg_tables()), LIMITS);
        assert_eq!(
            ArenaLimits::of(&none),
            ArenaLimits {
                wins: u32::MAX,
                fails: u32::MAX
            }
        );
    }

    #[test]
    fn a_player_who_never_used_the_arena_gets_no_arena_part_saved() {
        let mut harness = Harness::new();

        let brief = brief_notify(&mut harness.world, harness.player);

        assert_eq!(brief.cur_schedule_id, ARENA_SCHEDULE);
        assert!(harness.world.get::<GcgArena>(harness.player).is_none());
    }

    #[test]
    fn login_names_the_open_schedule_and_whether_a_run_is_on() {
        let mut harness = Harness::new();
        let stale = GcgArena {
            schedule_id: 1,
            in_challenge: true,
            deck: Some(ArenaDeck::default()),
            ..GcgArena::default()
        };
        harness.world.entity_mut(harness.player).insert(stale);

        let notify = brief_notify(&mut harness.world, harness.player);

        assert_eq!(notify.cur_schedule_id, ARENA_SCHEDULE);
        assert!(!notify.is_in_challenge);
        let arena = harness.world.get::<GcgArena>(harness.player).unwrap();
        assert_eq!(arena.history.len(), 1);
        assert_eq!(arena.history[0].schedule_id, 1);
    }

    fn arena_duel() -> GcgActiveDuel {
        GcgActiveDuel {
            duel_id: 5,
            verify_code: 7,
            business: BusinessType::Arena,
            game_id: GameId(10),
            custom_params: Vec::new(),
        }
    }

    fn arena_settle(is_win: bool) -> Settle {
        Settle {
            duel_id: 5,
            verify_code: 7,
            business_type: u32::try_from(GCGGameBusinessType::ARENA.0).unwrap(),
            game_id: GameId(10),
            is_win,
            ..Settle::default()
        }
    }

    fn settled_counts(harness: &mut Harness) -> Vec<Option<Detail>> {
        let sent = harness.sent_of::<GCGSettleNotify>();
        sent.into_iter().map(|notify| notify.detail).collect()
    }

    fn settle_detail(packet: Packet) -> Option<Option<Detail>> {
        GCGSettleNotify::try_from(packet)
            .ok()
            .map(|notify| notify.detail)
    }

    fn brief_of(packet: Packet) -> Option<GCGArenaScheduleBriefInfoNotify> {
        GCGArenaScheduleBriefInfoNotify::try_from(packet).ok()
    }

    /// `text` in the harness region's zone.
    fn at(harness: &Harness, text: &str) -> UnixMillis {
        let zone = harness.world.resource::<DailyRules>().timezone;
        LocalTime::parse(text).unwrap().in_zone(zone)
    }

    #[test]
    fn the_active_arena_duel_s_settle_carries_the_run_s_counts() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert((running(), arena_duel()));

        apply_settle(&mut harness.world, UID, &arena_settle(true));

        let arena_settle = GCGArenaSettle {
            cur_win_count: 1,
            cur_fail_count: 0,
            ..GCGArenaSettle::default()
        };
        let detail = Some(Detail::ArenaSettle(arena_settle));
        assert_eq!(settled_counts(&mut harness), [detail]);
        let arena = harness.world.get::<GcgArena>(player).unwrap();
        assert_eq!(arena.wins, 1);
    }

    #[test]
    fn an_arena_duel_in_flight_refuses_the_cancel_and_the_start() {
        let mut harness = Harness::new();
        let player = harness.player;
        let ctx = harness.ctx(1);
        harness
            .world
            .entity_mut(player)
            .insert((with_deck(), arena_duel()));
        let start_req = GCGStartArenaChallengeReq {
            schedule_id: ARENA_SCHEDULE,
            ..GCGStartArenaChallengeReq::default()
        };
        let cancel_req = GCGCancelArenaChallengeReq {
            schedule_id: ARENA_SCHEDULE,
            ..GCGCancelArenaChallengeReq::default()
        };

        let started = on_start(&mut harness.world, &ctx, start_req);
        harness.world.entity_mut(player).insert(running());
        let cancelled = on_cancel(&mut harness.world, &ctx, cancel_req);

        assert_eq!(Retcode(started.retcode), Retcode::FAIL);
        assert!(!started.schedule_detail_info.unwrap().is_in_challenge);
        assert_eq!(Retcode(cancelled.retcode), Retcode::FAIL);
        assert!(cancelled.schedule_detail_info.unwrap().is_in_challenge);
    }

    fn queued_for_201(_: &World, _: Entity) -> Option<u32> {
        Some(201)
    }

    fn queued_for_1(_: &World, _: Entity) -> Option<u32> {
        Some(1)
    }

    #[test]
    fn a_player_queued_for_the_arena_match_can_neither_start_nor_cancel_a_run() {
        let mut harness = Harness::new();
        let player = harness.player;
        let ctx = harness.ctx(1);
        harness.world.entity_mut(player).insert(running());
        let cancel_req = GCGCancelArenaChallengeReq {
            schedule_id: ARENA_SCHEDULE,
            ..GCGCancelArenaChallengeReq::default()
        };

        harness.world.insert_resource(QueuedMatch {
            of: Some(queued_for_201),
        });
        let queued = on_cancel(&mut harness.world, &ctx, cancel_req);
        harness.world.entity_mut(player).insert(with_deck());
        let start_req = GCGStartArenaChallengeReq {
            schedule_id: ARENA_SCHEDULE,
            ..GCGStartArenaChallengeReq::default()
        };
        let started = on_start(&mut harness.world, &ctx, start_req.clone());
        harness.world.insert_resource(QueuedMatch {
            of: Some(queued_for_1),
        });
        let other = on_start(&mut harness.world, &ctx, start_req);

        assert_eq!(Retcode(queued.retcode), Retcode::GCG_IN_MATCH);
        assert_eq!(Retcode(started.retcode), Retcode::GCG_IN_MATCH);
        assert_eq!(Retcode(other.retcode), Retcode::SUCC);
    }

    #[test]
    fn only_the_active_arena_duel_s_settle_counts_on_the_run() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert((running(), arena_duel()));
        let stale = Settle {
            duel_id: 6,
            ..arena_settle(true)
        };
        let challenge = GcgActiveDuel {
            business: BusinessType::WorldChallenge,
            ..arena_duel()
        };
        let challenge_won = Settle {
            business_type: u32::try_from(GCGGameBusinessType::WORLD_CHALLENGE.0).unwrap(),
            ..arena_settle(true)
        };

        apply_settle(&mut harness.world, UID, &stale);
        harness.world.entity_mut(player).insert(challenge);
        apply_settle(&mut harness.world, UID, &challenge_won);

        let arena = harness.world.get::<GcgArena>(player).unwrap();
        assert_eq!((arena.wins, arena.fails, arena.in_challenge), (0, 0, true));
        assert_eq!(settled_counts(&mut harness), [None]);
    }

    #[test]
    fn an_arena_duel_settling_after_its_schedule_closed_counts_on_its_run() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert((running(), arena_duel()));
        harness.advance_to(at(&harness, "2026-12-01 04:00:00"));
        let briefs_mid_duel = harness.sent_of::<GCGArenaScheduleBriefInfoNotify>().len();

        apply_settle(&mut harness.world, UID, &arena_settle(false));
        let sent = harness.sent();
        let settled: Vec<_> = sent.iter().cloned().filter_map(settle_detail).collect();
        let briefs: Vec<_> = sent.into_iter().filter_map(brief_of).collect();

        let arena_settle = GCGArenaSettle {
            cur_win_count: 0,
            cur_fail_count: 1,
            ..GCGArenaSettle::default()
        };
        let detail = Some(Detail::ArenaSettle(arena_settle));
        assert_eq!(briefs_mid_duel, 0);
        assert_eq!(settled, [detail]);
        assert_eq!(briefs.len(), 1);
        assert_eq!(briefs[0].cur_schedule_id, 0);
        let arena = harness.world.get::<GcgArena>(player).unwrap();
        assert_eq!(arena.history[0].schedule_id, ARENA_SCHEDULE);
        assert_eq!(arena.history[0].runs.len(), 1);
    }

    #[test]
    fn the_next_change_is_the_nearest_schedule_edge_after_now() {
        let tables = gcg_tables();
        let zone = TimeZone::default();
        let at = |text: &str| LocalTime::parse(text).unwrap().in_zone(zone);
        let next = |now| next_change(&tables, zone, now);

        assert_eq!(
            next(at("2026-10-01 00:00:00")),
            Some(at("2026-11-01 04:00:00"))
        );
        assert_eq!(
            next(at("2026-11-16 03:59:59")),
            Some(at("2026-11-16 04:00:00"))
        );
        assert_eq!(
            next(at("2026-11-16 04:00:00")),
            Some(at("2026-12-01 04:00:00"))
        );
        assert_eq!(next(at("2026-12-01 04:00:00")), None);
    }

    #[test]
    fn the_schedule_close_rolls_the_arena_over_and_re_sends_the_brief() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness.world.entity_mut(player).insert(running());

        harness.advance_to(at(&harness, "2026-12-01 03:59:59"));
        let before_close = harness.sent_of::<GCGArenaScheduleBriefInfoNotify>();
        harness.advance_to(at(&harness, "2026-12-01 04:00:00"));
        let briefs = harness.sent_of::<GCGArenaScheduleBriefInfoNotify>();

        assert!(before_close.is_empty());
        assert_eq!(briefs.len(), 1);
        assert_eq!(briefs[0].cur_schedule_id, 0);
        assert!(!briefs[0].is_in_challenge);
        let arena = harness.world.get::<GcgArena>(player).unwrap();
        assert_eq!(arena.history[0].schedule_id, ARENA_SCHEDULE);
    }
}
