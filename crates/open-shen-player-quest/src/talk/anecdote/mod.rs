//! Anecdotes: the states the client draws their NPCs and offers their talks from.

pub(crate) mod reward;
pub(crate) mod wish;

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::AnecdoteRow;
use open_shen_types::Retcode;

use crate::api::parent_state;
use crate::event::ParentQuestStateChanged;
use crate::exec::state::{ExecState, exec_state};
use crate::notify::audience;
use crate::occupancy::is_place_held;
use crate::state::ParentQuestState;
use crate::tables;

/// The states 7.2's `QUEST_COND_ANECDOTE_STATE_EQUALS` talk conds wait for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum AnecdoteState {
    /// Its opening talks begin here, and the 7.2 client lists an anecdote at 2 as new.
    Open = 2,
    /// `FINISH_ANECDOTE` leaves it here, where its closing talks begin.
    Finished = 3,
}

impl AnecdoteState {
    pub(crate) const fn code(self) -> u32 {
        self as u32
    }
}

const REFRESH_PARAM: &str = "CONST_VALUE_ANECDOTE_REFRESH_PARAM";
/// `"2:30,3:60,4:10"`: a number of anecdotes a day, then its weight.
const REFRESH_COUNTS_SLOT: usize = 2;

/// On a player whose client asked for its anecdotes, so it hears of each change.
#[derive(Component)]
struct Listening;

/// Whether the guide parent quest has opened anecdotes for `player`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Guide {
    Finished,
    Pending,
}

/// What a finish of an anecdote amounts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Finish {
    /// Pays a stamp.
    First,
    /// Of a finished one that was open again.
    Again,
    /// The talk's exec and the client's own request both report one finish.
    Told,
}

/// A finished anecdote can be open again, its finishes still counted.
fn info(id: u32, held: &ExecState) -> wire::AnecdoteInfo {
    let state = if held.open_anecdotes.contains(&id) {
        AnecdoteState::Open
    } else {
        AnecdoteState::Finished
    };

    wire::AnecdoteInfo {
        id,
        state: state.code(),
        finish_count: finish_count(id, held),
        ..Default::default()
    }
}

fn finish_count(id: u32, held: &ExecState) -> u32 {
    let first = u32::from(held.finished_anecdotes.contains(&id));
    let repeats = held.anecdote_repeats.get(&id).copied().unwrap_or_default();

    first + repeats
}

fn record_finish(held: &mut ExecState, id: u32) -> Finish {
    let was_open = held.open_anecdotes.remove(&id);
    if held.finished_anecdotes.insert(id) {
        return Finish::First;
    }
    if !was_open {
        return Finish::Told;
    }

    *held.anecdote_repeats.entry(id).or_default() += 1;

    Finish::Again
}

/// The first anecdote and random ones of `pool` that can be open beside it, `count` in all.
///
/// `below(n)` must be uniform in `0..n`.
fn pick(
    first: Option<&AnecdoteRow>,
    mut pool: Vec<&AnecdoteRow>,
    count: usize,
    below: &mut dyn FnMut(u32) -> u32,
) -> BTreeSet<u32> {
    let mut picked: Vec<&AnecdoteRow> = first.into_iter().collect();
    while picked.len() < count && !pool.is_empty() {
        let row = pool.swap_remove(below(pool.len() as u32) as usize);
        if !picked.iter().any(|other| other.conflicts_with(row)) {
            picked.push(row);
        }
    }

    picked.iter().map(|row| row.id).collect()
}

/// The numbers of anecdotes a day can open, each with its weight.
fn day_counts(slot: &str) -> Vec<(usize, u32)> {
    let pair = |entry: &str| {
        let (count, weight) = entry.split_once(':')?;

        Some((count.parse().ok()?, weight.parse().ok()?))
    };

    slot.split(',').filter_map(pair).collect()
}

fn guide(world: &World, player: Entity) -> Guide {
    let Some(main) = tables(world).quest().anecdote_guide else {
        return Guide::Finished;
    };

    match parent_state(world, player, main) {
        Some(ParentQuestState::Finished) => Guide::Finished,
        _ => Guide::Pending,
    }
}

/// Does a started step hold one of its places?
fn is_occupied(world: &World, player: Entity, row: &AnecdoteRow) -> bool {
    let mut places = row.places.iter();
    places.any(|place| is_place_held(world, player, *place))
}

/// Has it a talk, a free place, and is the one it follows told?
fn can_open(world: &World, player: Entity, row: &AnecdoteRow, held: &ExecState) -> bool {
    let is_next = row.follows == 0 || held.finished_anecdotes.contains(&row.follows);

    !row.is_disabled && is_next && !is_occupied(world, player, row)
}

/// Opens the day's anecdotes, the wished NPC's among them.
///
/// Those of the day before close unless they are drawn again.
pub(crate) fn draw(world: &mut World, player: Entity) {
    if guide(world, player) == Guide::Pending {
        return;
    }

    let data = tables(world);
    let held = exec_state_of(world, player);
    let is_untold = |row: &&AnecdoteRow| !held.finished_anecdotes.contains(&row.id);
    let untold = data.quest().anecdotes.iter().filter(is_untold);
    let pool = untold
        .filter(|row| can_open(world, player, row, &held))
        .collect();
    let wished = held.anecdote_wish.and_then(|wish| wish.npc);
    let wished = wished.and_then(|npc| wish::anecdote_of(world, player, &data, npc));

    let slots = data.item().const_values.get(REFRESH_PARAM);
    let counts = slots.and_then(|slots| slots.get(REFRESH_COUNTS_SLOT));
    let counts = counts.map(|slot| day_counts(slot)).unwrap_or_default();
    let mut rng = world.resource_mut::<WorldRng>();
    let count = rng.pick_weighted(&counts).copied().unwrap_or(1);
    let open = pick(wished, pool, count, &mut |bound| rng.below(bound));

    exec_state(world, player).anecdotes_drawn = true;
    set_open(
        world,
        player,
        open,
        wire::AnecdoteDeleteReason::CYCLE_REFRESH,
    );
}

/// Leaves `open` as the only open anecdotes, `reason` telling the client why the others went.
fn set_open(
    world: &mut World,
    player: Entity,
    open: BTreeSet<u32>,
    reason: wire::AnecdoteDeleteReason,
) {
    let mut held = exec_state(world, player);
    let closed = &held.open_anecdotes - &open;
    let opened = &open - &held.open_anecdotes;
    held.open_anecdotes = open;
    if world.get::<Listening>(player).is_none() {
        return;
    }

    let finished = exec_state_of(world, player).finished_anecdotes;
    send_deleted(world, player, &closed, reason);
    // The client only sets up a story for an anecdote it doesn't know.
    let again = wire::AnecdoteDeleteReason::REPEAT_ACCEPT;
    send_deleted(world, player, &(&opened & &finished), again);

    let changed: Vec<u32> = opened.union(&(&closed & &finished)).copied().collect();
    if !changed.is_empty() {
        send_infos(world, player, &changed);
    }
}

fn send_deleted(
    world: &mut World,
    player: Entity,
    ids: &BTreeSet<u32>,
    reason: wire::AnecdoteDeleteReason,
) {
    if ids.is_empty() {
        return;
    }

    let Some(to) = audience(world, player) else {
        return;
    };

    let notify = wire::AnecdoteDelNotify {
        anecdote_id_list: ids.iter().copied().collect(),
        reason: reason.into(),
        ..Default::default()
    };
    send(world, Recipient::Player(to), notify);
}

/// Closes the open anecdotes whose place a started step just took.
pub(crate) fn close_occupied(world: &mut World, player: Entity) {
    let Some(held) = world.get::<ExecState>(player) else {
        return;
    };

    let data = tables(world);
    let is_free = |id: &&u32| {
        let row = data.quest().anecdotes.get(**id);
        row.is_some_and(|row| !is_occupied(world, player, row))
    };
    let free: BTreeSet<u32> = held
        .open_anecdotes
        .iter()
        .filter(is_free)
        .copied()
        .collect();
    if free.len() < held.open_anecdotes.len() {
        set_open(
            world,
            player,
            free,
            wire::AnecdoteDeleteReason::QUEST_OCCUPIED,
        );
    }
}

/// The told and the open anecdotes, none before the guide quest.
fn listed(world: &World, player: Entity) -> Vec<u32> {
    if guide(world, player) == Guide::Pending {
        return Vec::new();
    }

    let data = tables(world);
    let held = exec_state_of(world, player);
    let ids = held.finished_anecdotes.union(&held.open_anecdotes).copied();

    ids.filter(|id| data.quest().anecdotes.contains(*id))
        .collect()
}

/// Every area, the guide quest opens them all.
fn unlocked_areas(world: &World, player: Entity) -> Vec<u32> {
    if guide(world, player) == Guide::Pending {
        return Vec::new();
    }

    let data = tables(world);
    let areas = data.quest().anecdote_areas.iter();

    areas.map(|row| row.area_id).collect()
}

fn exec_state_of(world: &World, player: Entity) -> ExecState {
    world.get::<ExecState>(player).cloned().unwrap_or_default()
}

pub(crate) fn on_get_data(
    world: &mut World,
    ctx: &HandlerCtx,
    _: wire::AnecdoteGetDataReq,
) -> wire::AnecdoteGetDataRsp {
    if !exec_state_of(world, ctx.player).anecdotes_drawn {
        draw(world, ctx.player);
    }

    world.entity_mut(ctx.player).insert(Listening);
    let held = exec_state_of(world, ctx.player);
    let listed = listed(world, ctx.player);
    let anecdote_info_list = listed.iter().map(|id| info(*id, &held)).collect();
    let unlock_area_list = unlocked_areas(world, ctx.player);

    wire::AnecdoteGetDataRsp {
        retcode: Retcode::SUCC.0,
        anecdote_info_list,
        anecdote_area_info: Some(wire::AnecdoteAreaInfo { unlock_area_list, ..Default::default() }),
        anecdote_wish_info: Some(wish::info(world, ctx.player)),
        anecdote_reward_info: Some(reward::info(world, ctx.player)),
        ..Default::default()
    }
}

/// The 7.2 client sends it when an anecdote's last talk ends.
///
/// Without it the talk replays.
pub(crate) fn on_finish(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::AnecdoteFinishReq,
) -> wire::AnecdoteFinishRsp {
    let id = req.anecdote_id;
    let is_open = guide(world, ctx.player) == Guide::Finished;
    let retcode = if is_open && tables(world).quest().anecdotes.contains(id) {
        finish(world, ctx.player, id);
        Retcode::SUCC
    } else {
        Retcode::FAIL
    };

    wire::AnecdoteFinishRsp {
        retcode: retcode.0,
        anecdote_id: id,
        ..Default::default()
    }
}

/// Records `id` finished and tells the client, which updates only the anecdote it names.
///
/// A first finish pays a stamp, and any new one shows its toast and ends a wish it granted.
pub(crate) fn finish(world: &mut World, player: Entity, id: u32) {
    let finish = record_finish(&mut exec_state(world, player), id);
    send_infos(world, player, &[id]);
    if finish == Finish::Told {
        return;
    }

    if let Some(to) = audience(world, player) {
        let finished = wire::AnecdoteFinishInfo {
            anecdote_id: id,
            is_new_anecdote: finish == Finish::First,
            ..Default::default()
        };
        let notify = wire::AnecdoteFinishNotify {
            anecdote_finish_info_list: vec![finished],
            ..Default::default()
        };
        send(world, Recipient::Player(to), notify);
    }

    if finish == Finish::First {
        reward::notify(world, player);
    }
    wish::grant(world, player, id);
}

/// A dialogue asks for the anecdotes again once its page may have changed them.
pub(crate) fn on_refresh(world: &mut World, ctx: &HandlerCtx, _: wire::AnecdoteRefreshNotify) {
    let listed = listed(world, ctx.player);
    send_infos(world, ctx.player, &listed);
}

fn send_infos(world: &mut World, player: Entity, ids: &[u32]) {
    let Some(to) = audience(world, player) else {
        return;
    };

    let held = exec_state_of(world, player);
    let notify = wire::AnecdoteInfoUpdateNotify {
        anecdote_info_list: ids.iter().map(|id| info(*id, &held)).collect(),
        ..Default::default()
    };

    send(world, Recipient::Player(to), notify);
}

/// The guide quest's finish opens the first anecdotes.
///
/// Their areas unlock at the next login.
pub(crate) fn on_parent_quest_changed(world: &mut World, event: &ParentQuestStateChanged) {
    let guide = tables(world).quest().anecdote_guide;
    if event.state != ParentQuestState::Finished || guide != Some(event.main_id) {
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    draw(world, player);
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
    use open_shen_types::NpcId;

    use super::*;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::testing::{
        ANECDOTE, ANECDOTE_AREA, ANECDOTE_GUIDE, HOLDER_QUEST, Harness, MAIN, OTHER_ANECDOTE,
        RIVAL_ANECDOTE, UID, finish_anecdote_guide, of,
    };

    fn anecdote(id: u32, state: AnecdoteState, finish_count: u32) -> wire::AnecdoteInfo {
        wire::AnecdoteInfo {
            id,
            state: state.code(),
            finish_count,
            ..Default::default()
        }
    }

    fn row(id: u32, places: &[u32]) -> AnecdoteRow {
        AnecdoteRow {
            id,
            group_id: id,
            places: places.to_vec(),
            lead_npc: NpcId(id),
            ..AnecdoteRow::default()
        }
    }

    /// Always takes the pool's first row, then its last, which moved there.
    fn picked(first: Option<&AnecdoteRow>, pool: &[AnecdoteRow], count: usize) -> Vec<u32> {
        let open = pick(first, pool.iter().collect(), count, &mut |_| 0);

        open.into_iter().collect()
    }

    /// Past the guide quest, its client listening, nothing sent yet.
    fn listening() -> Harness {
        let mut harness = Harness::new();
        finish_anecdote_guide(&mut harness);
        get_data(&mut harness);
        harness.sent();

        harness
    }

    fn reset_day(harness: &mut Harness) {
        let event = PlayerEvent {
            uid: UID,
            player: harness.player,
            kind: PlayerEventKind::DailyRefresh { boundaries: 1 },
        };

        crate::on_player_event(&mut harness.world, &event);
    }

    fn deleted(id: u32, reason: wire::AnecdoteDeleteReason) -> wire::AnecdoteDelNotify {
        wire::AnecdoteDelNotify {
            anecdote_id_list: vec![id],
            reason: reason.into(),
            ..Default::default()
        }
    }

    fn get_data(harness: &mut Harness) -> wire::AnecdoteGetDataRsp {
        let ctx = harness.ctx();
        on_get_data(
            &mut harness.world,
            &ctx,
            wire::AnecdoteGetDataReq::default(),
        )
    }

    fn finish_req(harness: &mut Harness, anecdote_id: u32) -> wire::AnecdoteFinishRsp {
        let ctx = harness.ctx();
        let req = wire::AnecdoteFinishReq { anecdote_id, ..Default::default() };

        on_finish(&mut harness.world, &ctx, req)
    }

    #[test]
    fn only_one_of_the_anecdotes_that_conflict_opens() {
        let same_place = [row(1, &[7]), row(2, &[7, 8])];
        let same_npc = [
            row(1, &[]),
            AnecdoteRow { lead_npc: NpcId(1), ..row(2, &[]) },
        ];
        let same_group = [row(1, &[]), AnecdoteRow { group_id: 1, ..row(2, &[]) }];
        let excluded = [
            row(1, &[]),
            AnecdoteRow { excluded: vec![1], ..row(2, &[]) },
        ];

        for rows in [same_place, same_npc, same_group, excluded] {
            assert_eq!(picked(None, &rows, 2), [1]);
            assert_eq!(picked(Some(&rows[1]), &rows, 2), [2]);
        }
    }

    #[test]
    fn a_day_opens_no_more_anecdotes_than_its_count() {
        let rows = [row(1, &[]), row(2, &[]), row(3, &[])];

        assert_eq!(picked(None, &rows, 2), [1, 3]);
        assert_eq!(picked(None, &rows, 4), [1, 2, 3]);
    }

    #[test]
    fn the_day_counts_read_the_refresh_constant() {
        assert_eq!(day_counts("2:30,3:60,4:10"), [(2, 30), (3, 60), (4, 10)]);
        assert!(day_counts("").is_empty());
    }

    #[test]
    fn an_anecdote_waits_for_the_one_it_follows_and_a_disabled_one_never_opens() {
        let harness = Harness::new();
        let held = ExecState {
            finished_anecdotes: [1].into(),
            ..ExecState::default()
        };
        let can_open = |row| can_open(&harness.world, harness.player, &row, &held);

        assert!(can_open(AnecdoteRow { follows: 1, ..row(2, &[]) }));
        assert!(!can_open(AnecdoteRow { follows: 3, ..row(2, &[]) }));
        assert!(!can_open(AnecdoteRow { is_disabled: true, ..row(2, &[]) }));
    }

    #[test]
    fn a_fresh_player_gets_no_anecdote_and_no_area() {
        let mut harness = Harness::new();

        let rsp = get_data(&mut harness);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(rsp.anecdote_info_list.is_empty());
        assert!(rsp.anecdote_area_info.unwrap().unlock_area_list.is_empty());
    }

    #[test]
    fn after_the_guide_quest_the_reply_opens_an_anecdote_and_unlocks_the_areas() {
        let mut harness = Harness::new();
        finish_anecdote_guide(&mut harness);

        let rsp = get_data(&mut harness);

        assert_eq!(
            rsp.anecdote_info_list,
            [anecdote(ANECDOTE, AnecdoteState::Open, 0)]
        );
        let areas = rsp.anecdote_area_info.unwrap().unlock_area_list;
        assert_eq!(areas, [ANECDOTE_AREA]);
    }

    #[test]
    fn the_reply_carries_the_wish_and_reward_the_7_2_client_throws_without() {
        let mut harness = Harness::new();

        let rsp = get_data(&mut harness);

        assert!(rsp.anecdote_wish_info.is_some());
        assert!(rsp.anecdote_reward_info.is_some());
    }

    #[test]
    fn a_finished_anecdote_reads_finished_once_until_the_day_ends() {
        let mut harness = listening();
        finish(&mut harness.world, harness.player, ANECDOTE);

        let rsp = get_data(&mut harness);

        let told = anecdote(ANECDOTE, AnecdoteState::Finished, 1);
        assert_eq!(rsp.anecdote_info_list, [told]);
    }

    #[test]
    fn a_finish_sends_only_the_finished_anecdote() {
        let mut harness = Harness::new();
        harness.settle();
        harness.sent();

        finish(&mut harness.world, harness.player, ANECDOTE);

        let sent: Vec<wire::AnecdoteInfoUpdateNotify> = of(&harness.sent());
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].anecdote_info_list,
            [anecdote(ANECDOTE, AnecdoteState::Finished, 1)]
        );
    }

    #[test]
    fn the_client_finish_request_moves_the_anecdote_past_open_and_answers() {
        let mut harness = Harness::new();
        finish_anecdote_guide(&mut harness);
        harness.sent();

        let rsp = finish_req(&mut harness, ANECDOTE);

        assert_eq!((rsp.retcode, rsp.anecdote_id), (Retcode::SUCC.0, ANECDOTE));
        let sent: Vec<wire::AnecdoteInfoUpdateNotify> = of(&harness.sent());
        assert_eq!(
            sent[0].anecdote_info_list,
            [anecdote(ANECDOTE, AnecdoteState::Finished, 1)]
        );
        let listed = get_data(&mut harness).anecdote_info_list;
        assert_eq!(listed[0], anecdote(ANECDOTE, AnecdoteState::Finished, 1));
    }

    #[test]
    fn the_client_finish_request_is_refused_before_the_guide_quest_ends() {
        let mut harness = Harness::new();

        let rsp = finish_req(&mut harness, ANECDOTE);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        let held = exec_state_of(&harness.world, harness.player);
        assert!(held.finished_anecdotes.is_empty());
    }

    #[test]
    fn the_client_finish_request_refuses_an_unknown_anecdote() {
        let mut harness = Harness::new();
        finish_anecdote_guide(&mut harness);

        let rsp = finish_req(&mut harness, 100101);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        let state = harness.world.get::<ExecState>(harness.player);
        assert!(state.is_none_or(|state| state.finished_anecdotes.is_empty()));
    }

    #[test]
    fn the_guide_quest_finish_sends_the_anecdotes_it_opened() {
        let mut harness = Harness::new();
        get_data(&mut harness);
        finish_anecdote_guide(&mut harness);
        harness.sent();
        let event = |main_id| ParentQuestStateChanged {
            uid: UID,
            main_id,
            state: ParentQuestState::Finished,
        };

        on_parent_quest_changed(&mut harness.world, &event(MAIN));
        assert!(of::<wire::AnecdoteInfoUpdateNotify>(&harness.sent()).is_empty());
        on_parent_quest_changed(&mut harness.world, &event(ANECDOTE_GUIDE));

        let sent: Vec<wire::AnecdoteInfoUpdateNotify> = of(&harness.sent());
        assert_eq!(
            sent[0].anecdote_info_list,
            [anecdote(ANECDOTE, AnecdoteState::Open, 0)]
        );
    }

    #[test]
    fn the_daily_reset_opens_the_anecdote_that_follows_a_told_one() {
        let mut harness = listening();
        finish(&mut harness.world, harness.player, ANECDOTE);
        harness.sent();

        reset_day(&mut harness);

        let sent: Vec<wire::AnecdoteInfoUpdateNotify> = of(&harness.sent());
        assert_eq!(
            sent[0].anecdote_info_list,
            [anecdote(OTHER_ANECDOTE, AnecdoteState::Open, 0)]
        );
    }

    #[test]
    fn the_daily_reset_closes_an_untold_anecdote_it_does_not_draw_again() {
        let mut harness = listening();
        exec_state(&mut harness.world, harness.player).open_anecdotes = [RIVAL_ANECDOTE].into();

        reset_day(&mut harness);

        let sent = harness.sent();
        let reason = wire::AnecdoteDeleteReason::CYCLE_REFRESH;
        assert_eq!(
            of::<wire::AnecdoteDelNotify>(&sent),
            [deleted(RIVAL_ANECDOTE, reason)]
        );
        let opened: Vec<wire::AnecdoteInfoUpdateNotify> = of(&sent);
        assert_eq!(
            opened[0].anecdote_info_list,
            [anecdote(ANECDOTE, AnecdoteState::Open, 0)]
        );
    }

    #[test]
    fn a_reset_before_the_client_asks_only_shows_in_the_reply() {
        let mut harness = Harness::new();
        finish_anecdote_guide(&mut harness);

        reset_day(&mut harness);

        assert!(of::<wire::AnecdoteInfoUpdateNotify>(&harness.sent()).is_empty());
        let listed = get_data(&mut harness).anecdote_info_list;
        assert_eq!(listed, [anecdote(ANECDOTE, AnecdoteState::Open, 0)]);
    }

    #[test]
    fn a_step_that_takes_an_open_anecdote_s_place_closes_it_for_the_day() {
        let mut harness = listening();

        harness.push(QuestOp::Accept {
            quest: HOLDER_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });

        let reason = wire::AnecdoteDeleteReason::QUEST_OCCUPIED;
        let sent = harness.sent();
        assert_eq!(
            of::<wire::AnecdoteDelNotify>(&sent),
            [deleted(ANECDOTE, reason)]
        );
        reset_day(&mut harness);
        assert!(get_data(&mut harness).anecdote_info_list.is_empty());
    }

    #[test]
    fn two_anecdotes_an_old_save_left_open_become_one() {
        let mut harness = Harness::new();
        finish_anecdote_guide(&mut harness);
        let both = BTreeSet::from([ANECDOTE, OTHER_ANECDOTE]);
        let mut held = exec_state(&mut harness.world, harness.player);
        held.finished_anecdotes = both.clone();
        held.open_anecdotes = both;

        let listed = get_data(&mut harness).anecdote_info_list;

        assert_eq!(
            listed,
            [
                anecdote(ANECDOTE, AnecdoteState::Finished, 1),
                anecdote(OTHER_ANECDOTE, AnecdoteState::Finished, 1),
                anecdote(RIVAL_ANECDOTE, AnecdoteState::Open, 0),
            ]
        );
    }
}
