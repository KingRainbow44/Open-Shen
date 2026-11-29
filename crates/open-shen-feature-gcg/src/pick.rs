//! Card game pick drafts from the 7.2 client: rounds of picks, then a duel of the picked deck.

use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GCGPickConfirmReq, GCGPickDetailNotify, GCGPickDetailReq, GCGPickFinishNotify,
    GCGPickGiveUpReq, GCGPickInfoNotify, GCGPickPlayerInfo, GCGPickRoundInfo,
    GCGPickRoundInfoUpdateNotify, GCGPickSelectNotify, GCGPickSelectReq, OnlinePlayerInfo,
};
use open_shen_resources::{
    GcgPickCandidates, GcgPickDraftRow, GcgPickRoundRow, GcgPickSeen, GcgPickSource, GcgPicker,
    GcgTables,
};
use open_shen_types::{PointId, Retcode, Uid};
use tracing::{debug, warn};

use crate::duel::{self, DUEL_DUNGEON, DuelPlan};
use crate::model::{BusinessType, GameId, GcgActiveDuel, GcgCardId, GcgDeck, GcgDuelLink};

/// The AI seat's uid, as multi seats it in a match.
pub const AI_SEAT: Uid = Uid(0);
/// `cur_uid` of a round both seats pick in.
const BOTH_PICK: Uid = Uid(0);
const FIRST: usize = 0;
const SECOND: usize = 1;
const EDITION_BLOCK: u32 = 1000;
/// Blocks 501 and 502 hold ten card decks of no Heated Battle Mode edition.
const LAST_EDITION_BLOCK: u32 = 499;

/// How a draft's rules are found in `Server/GCGPickDraft.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftKey {
    /// A matched Heated Battle Mode draft and the festival game it plays.
    Match { match_id: u32, game_id: u32 },
    /// A journey stage's level game, with no match.
    Game(u32),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PickError {
    #[error("no pick draft rules for {0:?}")]
    NoRule(DraftKey),
    #[error("the draft's candidates come from no known pool")]
    UnknownSource,
    #[error("business type {0} has no duel kind")]
    NoDuelKind(u32),
    #[error("{pool} pick groups cannot offer {count} candidates")]
    PoolTooSmall { pool: usize, count: u32 },
    #[error("already in a duel")]
    InDuel,
    #[error("already in a pick draft")]
    InDraft,
    #[error("no pick draft running")]
    NoDraft,
    #[error("{0} is not a picker of this round")]
    NotPicker(Uid),
    #[error("a select of the wrong size, a repeat or a candidate not free")]
    BadSelect,
    #[error("a confirm of the wrong size, an empty slot, a repeat or a candidate not free")]
    BadConfirm,
}

impl PickError {
    pub fn retcode(&self) -> Retcode {
        match self {
            Self::NoRule(_)
            | Self::UnknownSource
            | Self::NoDuelKind(_)
            | Self::PoolTooSmall { .. } => Retcode::FEATURE_CLOSED,
            Self::InDuel => Retcode::GCG_ALREADY_IN_DUEL,
            Self::InDraft => Retcode::GCG_FESTIVAL_MODE_IN_PICK,
            Self::NoDraft => Retcode::GCG_PICK_BACK_NO_GAME,
            Self::NotPicker(_) => Retcode::GCG_PICK_CUR_UID_NOT_MATCH,
            Self::BadSelect => Retcode::GCG_PICK_SELECT_PARAM_ERROR,
            Self::BadConfirm => Retcode::GCG_PICK_CONFIRM_ERROR,
        }
    }
}

/// A drawn candidate: a `GCGPickGroupExcelConfigData` id and its weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: u32,
    pub weight: u32,
}

/// The overlay's rules for `key`, else the wiki draft for a match; closed when they cannot run.
pub fn find_rule(tables: &GcgTables, key: DraftKey) -> Result<GcgPickDraftRow, PickError> {
    let mut rows = tables.pick_drafts.iter();
    let row = match key {
        DraftKey::Match { match_id, game_id } => rows
            .find(|row| row.match_id == match_id)
            .cloned()
            .or_else(|| wiki_draft(tables, match_id, game_id)),
        DraftKey::Game(game_id) => rows
            .find(|row| row.match_id == 0 && row.game_id == game_id)
            .cloned(),
    };
    let row = row.ok_or(PickError::NoRule(key))?;

    if row.candidates.source != GcgPickSource::PickGroup {
        return Err(PickError::UnknownSource);
    }
    if BusinessType::from_wire(row.business_type).is_none() {
        return Err(PickError::NoDuelKind(row.business_type));
    }
    let pool = draw_pool(tables, &row.candidates).len();
    if pool < size(row.candidates.count) {
        let count = row.candidates.count;
        return Err(PickError::PoolTooSmall { pool, count });
    }

    Ok(row)
}

/// Heated Battle Mode's draft as the Fandom wiki gives it, over the newest edition's groups.
pub fn wiki_draft(tables: &GcgTables, match_id: u32, game_id: u32) -> Option<GcgPickDraftRow> {
    let newest = tables
        .pick_groups
        .iter()
        .map(|group| edition_block(group.id))
        .filter(|&block| is_character_block(block) && block <= LAST_EDITION_BLOCK)
        .max()?;
    let seen: Vec<GcgPickSeen> = tables
        .pick_groups
        .iter()
        .filter(|group| (newest..=newest + 1).contains(&edition_block(group.id)))
        .map(|group| GcgPickSeen {
            id: group.id,
            drafts: 0,
        })
        .collect();

    let round = |round, picker, pick_num| GcgPickRoundRow {
        round,
        picker,
        pick_num,
        duration_s: None,
    };
    let rounds = vec![
        round(1, GcgPicker::First, 1),
        round(2, GcgPicker::Second, 2),
        round(3, GcgPicker::First, 2),
        round(4, GcgPicker::Second, 1),
    ];
    let candidates = GcgPickCandidates {
        source: GcgPickSource::PickGroup,
        count: u32::try_from(seen.len()).unwrap_or(u32::MAX),
        seen,
    };

    Some(GcgPickDraftRow {
        business_type: u32::try_from(BusinessType::Match.wire().0).unwrap_or_default(),
        game_id,
        match_id,
        rounds,
        candidates,
        drafts: 0,
    })
}

/// Pick group ids count editions in thousands: 171101 is edition block 171.
fn edition_block(id: u32) -> u32 {
    id / EDITION_BLOCK
}

/// An edition's characters sit in a block ending in 1, its monsters in the next block.
fn is_character_block(block: u32) -> bool {
    block % 10 == 1
}

/// The pick groups a draft draws from: its `seen` ids when it lists any, else every group.
fn draw_pool(tables: &GcgTables, candidates: &GcgPickCandidates) -> Vec<Candidate> {
    let listed =
        |id: u32| candidates.seen.is_empty() || candidates.seen.iter().any(|seen| seen.id == id);

    tables
        .pick_groups
        .iter()
        .filter(|group| group.weight > 0 && listed(group.id))
        .map(|group| Candidate {
            id: group.id,
            weight: group.weight,
        })
        .collect()
}

/// `count` candidates of the draft's pool, no repeats, each by its own weight.
pub fn draw_candidates(
    tables: &GcgTables,
    candidates: &GcgPickCandidates,
    rng: &mut WorldRng,
) -> Vec<Candidate> {
    let mut pool = draw_pool(tables, candidates);

    let mut drawn = Vec::new();
    while drawn.len() < size(candidates.count) {
        let Some(candidate) = take_weighted(&mut pool, rng) else {
            break;
        };
        drawn.push(candidate);
    }

    drawn
}

/// Each picked group's character card, then its action cards, in pick order.
pub fn picked_deck(tables: &GcgTables, picks: &[u32]) -> GcgDeck {
    let mut deck = GcgDeck::default();
    for group in picks.iter().filter_map(|&id| tables.pick_groups.get(id)) {
        deck.characters.push(GcgCardId(group.character_id));
        deck.cards
            .extend(group.cards.iter().map(|&card| GcgCardId(card)));
    }
    deck
}

/// `None` once only zero weights are left.
fn take_weighted(pool: &mut Vec<Candidate>, rng: &mut WorldRng) -> Option<Candidate> {
    let weighted: Vec<(usize, u32)> = pool
        .iter()
        .map(|candidate| candidate.weight)
        .enumerate()
        .collect();
    let index = *rng.pick_weighted(&weighted)?;
    Some(pool.remove(index))
}

fn size(count: u32) -> usize {
    usize::try_from(count).unwrap_or(usize::MAX)
}

/// Whether a list may hold 0 for a slot not chosen yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EmptySlots {
    Allowed,
    Refused,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Seat {
    uid: Uid,
    picks: Vec<u32>,
    /// The round's tentative choice, 0 for an empty slot.
    selected: Vec<u32>,
    confirmed: bool,
}

/// Two seats taking turns over one candidate list; a candidate goes to one seat only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickDraft {
    rounds: Vec<GcgPickRoundRow>,
    candidates: Vec<Candidate>,
    seats: [Seat; 2],
    /// Index into `rounds`; past the end once finished.
    round: usize,
    /// Unix seconds; `None` for a round without a duration.
    expire_at: Option<u32>,
}

impl PickDraft {
    /// Starts the first round; `seats` is the first hand, then the second.
    pub fn new(
        rounds: Vec<GcgPickRoundRow>,
        candidates: Vec<Candidate>,
        seats: [Uid; 2],
        now_s: u32,
        rng: &mut WorldRng,
    ) -> Self {
        let seat = |uid| Seat {
            uid,
            ..Seat::default()
        };
        let mut draft = Self {
            rounds,
            candidates,
            seats: seats.map(seat),
            round: 0,
            expire_at: None,
        };

        draft.begin_round(now_s, rng);
        draft
    }

    /// The seat's tentative choice for its turn.
    pub fn select(&mut self, uid: Uid, list: &[u32]) -> Result<(), PickError> {
        let seat = self.pending_seat(uid)?;
        if !self.is_free_list(list, EmptySlots::Allowed) {
            return Err(PickError::BadSelect);
        }

        self.seats[seat].selected = list.to_vec();
        Ok(())
    }

    /// Locks the seat's picks; true when that ended the round.
    pub fn confirm(
        &mut self,
        uid: Uid,
        list: &[u32],
        now_s: u32,
        rng: &mut WorldRng,
    ) -> Result<bool, PickError> {
        let seat = self.pending_seat(uid)?;
        if !self.is_free_list(list, EmptySlots::Refused) {
            return Err(PickError::BadConfirm);
        }

        self.lock(seat, list.to_vec());
        Ok(self.end_round_if_done(now_s, rng))
    }

    /// Picks for each picker yet to confirm: its free tentative entries, then by weight.
    pub fn expire(&mut self, now_s: u32, rng: &mut WorldRng) {
        if self.is_finished() {
            return;
        }

        for &seat in self.pickers() {
            if !self.seats[seat].confirmed {
                self.auto_pick(seat, rng);
            }
        }
        self.end_round_if_done(now_s, rng);
    }

    pub fn is_finished(&self) -> bool {
        self.round >= self.rounds.len()
    }

    pub fn expire_at(&self) -> Option<u32> {
        self.expire_at
    }

    pub fn seats(&self) -> [Uid; 2] {
        [self.seats[FIRST].uid, self.seats[SECOND].uid]
    }

    pub fn picks(&self, uid: Uid) -> &[u32] {
        let seat = self.seats.iter().find(|seat| seat.uid == uid);
        seat.map_or(&[], |seat| &seat.picks)
    }

    pub fn candidate_ids(&self) -> Vec<u32> {
        self.candidates
            .iter()
            .map(|candidate| candidate.id)
            .collect()
    }

    /// The current round as the client takes it; `cur_uid` 0 when both seats pick.
    pub fn round_info(&self) -> GCGPickRoundInfo {
        let round = self.current().copied().unwrap_or_default();
        let players = self.seats.iter().map(|seat| GCGPickPlayerInfo {
            uid: seat.uid.0,
            pick_list: seat.picks.clone(),
            ..GCGPickPlayerInfo::default()
        });
        let turn = turn_seat(round.picker);
        let cur_uid = turn.map_or(BOTH_PICK, |seat| self.seats[seat].uid);
        let mut cur_pick_list =
            turn.map_or_else(Vec::new, |seat| self.seats[seat].selected.clone());
        cur_pick_list.resize(size(round.pick_num), 0);

        GCGPickRoundInfo {
            player_pick_info_list: players.collect(),
            cur_pick_list,
            round: round.round,
            cur_uid: cur_uid.0,
            cur_pick_num: round.pick_num,
            expire_time: self.expire_at.unwrap_or_default(),
            ..GCGPickRoundInfo::default()
        }
    }

    fn current(&self) -> Option<&GcgPickRoundRow> {
        self.rounds.get(self.round)
    }

    fn pickers(&self) -> &'static [usize] {
        match self.current().map(|round| round.picker) {
            Some(GcgPicker::First) => &[FIRST],
            Some(GcgPicker::Second) => &[SECOND],
            Some(GcgPicker::Both) => &[FIRST, SECOND],
            None => &[],
        }
    }

    fn pending_seat(&self, uid: Uid) -> Result<usize, PickError> {
        let pending = self.pickers().iter().copied().find(|&seat| {
            let seat = &self.seats[seat];
            seat.uid == uid && !seat.confirmed
        });
        pending.ok_or(PickError::NotPicker(uid))
    }

    fn is_free(&self, id: u32) -> bool {
        let offered = self.candidates.iter().any(|candidate| candidate.id == id);
        offered && self.seats.iter().all(|seat| !seat.picks.contains(&id))
    }

    /// Exactly the round's pick number of entries, each free and named once.
    fn is_free_list(&self, list: &[u32], empty: EmptySlots) -> bool {
        let pick_num = self.current().map_or(0, |round| size(round.pick_num));
        let mut named = BTreeSet::new();
        let entry_ok = |&id: &u32| match id {
            0 => empty == EmptySlots::Allowed,
            id => self.is_free(id) && named.insert(id),
        };

        list.len() == pick_num && list.iter().all(entry_ok)
    }

    fn auto_pick(&mut self, seat: usize, rng: &mut WorldRng) {
        let pick_num = self.current().map_or(0, |round| size(round.pick_num));
        let mut picks: Vec<u32> = Vec::new();
        for &id in &self.seats[seat].selected {
            if id != 0 && picks.len() < pick_num && self.is_free(id) && !picks.contains(&id) {
                picks.push(id);
            }
        }

        let mut pool: Vec<Candidate> = self
            .candidates
            .iter()
            .filter(|candidate| self.is_free(candidate.id) && !picks.contains(&candidate.id))
            .copied()
            .collect();
        while picks.len() < pick_num {
            let Some(candidate) = take_weighted(&mut pool, rng) else {
                break;
            };
            picks.push(candidate.id);
        }

        self.lock(seat, picks);
    }

    fn lock(&mut self, seat: usize, picks: Vec<u32>) {
        let seat = &mut self.seats[seat];
        seat.picks.extend(&picks);
        seat.selected = picks;
        seat.confirmed = true;
    }

    fn end_round_if_done(&mut self, now_s: u32, rng: &mut WorldRng) -> bool {
        let pickers = self.pickers();
        if pickers.iter().any(|&seat| !self.seats[seat].confirmed) {
            return false;
        }

        self.round += 1;
        self.begin_round(now_s, rng);
        true
    }

    /// The AI seat picks at once, so a round only it plays ends as it begins.
    fn begin_round(&mut self, now_s: u32, rng: &mut WorldRng) {
        let Some(round) = self.current().copied() else {
            self.expire_at = None;
            return;
        };

        for seat in &mut self.seats {
            seat.selected.clear();
            seat.confirmed = false;
        }
        self.expire_at = round
            .duration_s
            .map(|duration| now_s.saturating_add(duration));

        for &seat in self.pickers() {
            if self.seats[seat].uid == AI_SEAT {
                self.auto_pick(seat, rng);
            }
        }
        self.end_round_if_done(now_s, rng);
    }
}

/// The seat whose turn it is; `None` when both pick.
fn turn_seat(picker: GcgPicker) -> Option<usize> {
    match picker {
        GcgPicker::First => Some(FIRST),
        GcgPicker::Second => Some(SECOND),
        GcgPicker::Both => None,
    }
}

/// A running draft, on its own entity so it outlives the player's relog on this node.
#[derive(Component, Debug)]
struct PickRoom {
    draft: PickDraft,
    business: BusinessType,
    game_id: GameId,
    match_id: u32,
    /// The human seats' cards; the 7.2 client tells its own from the other's by uid.
    players: Vec<OnlinePlayerInfo>,
    timer: Option<TimerId>,
}

/// Opens the player's draft against the AI seat; nothing opens one on the 7.2 client yet.
pub fn open(world: &mut World, player: Entity, uid: Uid, key: DraftKey) -> Result<(), PickError> {
    let data = world.resource::<GameData>().0.clone();
    let rule = find_rule(data.gcg(), key)?;
    let entity = world.entity(player);
    if entity.contains::<GcgActiveDuel>() || entity.contains::<GcgDuelLink>() {
        return Err(PickError::InDuel);
    }
    if room_of(world, uid).is_some() {
        return Err(PickError::InDraft);
    }

    let business = BusinessType::from_wire(rule.business_type);
    let business = business.ok_or(PickError::NoDuelKind(rule.business_type))?;
    let card = world.get::<PlayerCard>(player).map(|card| card.0.clone());
    let now_s = now_s(world);
    let mut rng = world.resource_mut::<WorldRng>();
    let candidates = draw_candidates(data.gcg(), &rule.candidates, &mut rng);
    let draft = PickDraft::new(
        rule.rounds.clone(),
        candidates,
        [uid, AI_SEAT],
        now_s,
        &mut rng,
    );
    let room = PickRoom {
        draft,
        business,
        game_id: GameId(rule.game_id),
        match_id: rule.match_id,
        players: card.into_iter().collect(),
        timer: None,
    };

    let notify = detail_notify(&room);
    let finished = room.draft.is_finished();
    let room = world.spawn(room).id();
    send(world, Recipient::Player(uid), notify);
    if finished {
        finish(world, room);
    } else {
        arm_timer(world, room);
    }

    Ok(())
}

/// No reply: base gives `GCGPickSelectRsp` no command id, so a refusal is only logged.
pub(crate) fn on_select(world: &mut World, ctx: &HandlerCtx, req: GCGPickSelectReq) {
    let Some(room) = room_of(world, ctx.uid) else {
        return refused(ctx.uid, "select", &PickError::NoDraft);
    };
    let mut state = world
        .get_mut::<PickRoom>(room)
        .expect("room_of found the room");
    if let Err(error) = state.draft.select(ctx.uid, &req.pick_list) {
        return refused(ctx.uid, "select", &error);
    }

    let others: Vec<Uid> = humans(&state.draft).filter(|&uid| uid != ctx.uid).collect();
    let notify = GCGPickSelectNotify {
        cur_pick_list: req.pick_list,
        uid: ctx.uid.0,
        ..GCGPickSelectNotify::default()
    };
    for uid in others {
        send(world, Recipient::Player(uid), notify.clone());
    }
}

pub(crate) fn on_confirm(world: &mut World, ctx: &HandlerCtx, req: GCGPickConfirmReq) {
    let Some(room) = room_of(world, ctx.uid) else {
        return refused(ctx.uid, "confirm", &PickError::NoDraft);
    };

    let now_s = now_s(world);
    let confirmed = world.resource_scope(|world, mut rng: Mut<WorldRng>| {
        let mut state = world
            .get_mut::<PickRoom>(room)
            .expect("room_of found the room");
        state
            .draft
            .confirm(ctx.uid, &req.cur_pick_list, now_s, &mut rng)
    });
    match confirmed {
        Ok(true) => next_round(world, room),
        Ok(false) => {}
        Err(error) => refused(ctx.uid, "confirm", &error),
    }
}

pub(crate) fn on_detail(world: &mut World, ctx: &HandlerCtx, _: GCGPickDetailReq) {
    let Some(room) = room_of(world, ctx.uid) else {
        return refused(ctx.uid, "detail", &PickError::NoDraft);
    };

    let state = world.get::<PickRoom>(room).expect("room_of found the room");
    let notify = detail_notify(state);
    send(world, Recipient::Player(ctx.uid), notify);
}

pub(crate) fn on_give_up(world: &mut World, ctx: &HandlerCtx, _: GCGPickGiveUpReq) {
    let Some(room) = room_of(world, ctx.uid) else {
        return refused(ctx.uid, "give up", &PickError::NoDraft);
    };

    let notify = GCGPickFinishNotify {
        force_stop_uid: ctx.uid.0,
        is_force_stop: true,
        close_time: now_s(world),
        ..GCGPickFinishNotify::default()
    };
    let Some(state) = close(world, room) else {
        return;
    };
    for uid in humans(&state.draft) {
        send(world, Recipient::Player(uid), notify.clone());
    }
}

/// The rejoin prompt: the fieldless `GCGPickInfoNotify` while the player's draft runs.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    if room_of(world, uid).is_some() {
        send(world, Recipient::Player(uid), GCGPickInfoNotify::default());
    }
}

fn refused(uid: Uid, what: &str, error: &PickError) {
    debug!("{uid} pick {what} refused ({:?}): {error}", error.retcode());
}

fn now_s(world: &World) -> u32 {
    let now = world.resource::<WallClock>().now();
    u32::try_from(now.as_secs()).unwrap_or(u32::MAX)
}

fn room_of(world: &mut World, uid: Uid) -> Option<Entity> {
    let mut rooms = world.query::<(Entity, &PickRoom)>();
    let mut found = rooms
        .iter(world)
        .filter(|(_, room)| room.draft.seats().contains(&uid));
    found.next().map(|(entity, _)| entity)
}

fn humans(draft: &PickDraft) -> impl Iterator<Item = Uid> {
    draft.seats().into_iter().filter(|&uid| uid != AI_SEAT)
}

/// After a round ended: the next round's update and timer, or the finish.
fn next_round(world: &mut World, room: Entity) {
    let Some(state) = world.get::<PickRoom>(room) else {
        return;
    };
    if state.draft.is_finished() {
        return finish(world, room);
    }

    let notify = GCGPickRoundInfoUpdateNotify {
        round_info: Some(state.draft.round_info()),
        ..GCGPickRoundInfoUpdateNotify::default()
    };
    let humans: Vec<Uid> = humans(&state.draft).collect();
    for uid in humans {
        send(world, Recipient::Player(uid), notify.clone());
    }
    arm_timer(world, room);
}

fn arm_timer(world: &mut World, room: Entity) {
    let now = world.resource::<WallClock>().now();
    let Some(mut state) = world.get_mut::<PickRoom>(room) else {
        return;
    };
    let old = state.timer.take();
    let expire_at = state.draft.expire_at();
    if let Some(old) = old {
        cancel(world, old);
    }

    let Some(expire_at) = expire_at else {
        return;
    };
    let deadline = Duration::from_secs(u64::from(expire_at));
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: deadline.saturating_sub(Duration::from_millis(now.0)),
        repeat: Repeat::Once,
        owner: room,
        callback: on_expired,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            if let Some(mut state) = world.get_mut::<PickRoom>(room) {
                state.timer = Some(id);
            }
        }
        Err(error) => warn!("pick round timer not set: {error}"),
    }
}

fn on_expired(world: &mut World, fired: Fired) {
    let now_s = now_s(world);
    world.resource_scope(|world, mut rng: Mut<WorldRng>| {
        if let Some(mut state) = world.get_mut::<PickRoom>(fired.owner) {
            state.timer = None;
            state.draft.expire(now_s, &mut rng);
        }
    });

    next_round(world, fired.owner);
}

/// `GCGPickFinishNotify`, then each human seat's duel of its picked deck.
fn finish(world: &mut World, room: Entity) {
    let Some(state) = close(world, room) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let notify = GCGPickFinishNotify {
        close_time: now_s(world),
        ..GCGPickFinishNotify::default()
    };
    for uid in humans(&state.draft) {
        send(world, Recipient::Player(uid), notify.clone());
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            debug!("{uid} left before the pick draft's duel");
            continue;
        };

        let plan = DuelPlan {
            business: state.business,
            game_id: state.game_id,
            deck: picked_deck(data.gcg(), state.draft.picks(uid)),
            fixed_deck: true,
            custom_params: Vec::new(),
            dungeon_id: DUEL_DUNGEON,
            point_id: PointId(0),
            forbid_finish_challenges: Vec::new(),
            pve: None,
        };
        duel::start_picked(world, player, uid, plan);
    }
}

/// Despawns the room and its timer, handing back what it held.
fn close(world: &mut World, room: Entity) -> Option<PickRoom> {
    let state = world.get_entity_mut(room).ok()?.take::<PickRoom>()?;
    world.despawn(room);
    if let Some(timer) = state.timer {
        cancel(world, timer);
    }
    Some(state)
}

fn detail_notify(room: &PickRoom) -> GCGPickDetailNotify {
    GCGPickDetailNotify {
        round_info: Some(room.draft.round_info()),
        candidate_pick_list: room.draft.candidate_ids(),
        game_id: room.game_id.0,
        match_id: room.match_id,
        first_hand_uid: room.draft.seats()[FIRST].0,
        business_type: room.business.wire(),
        player_info_list: room.players.clone(),
        ..GCGPickDetailNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::game::{
        GCGGameBusinessType, GCGPickDetailNotify, GCGPickFinishNotify, GCGPickInfoNotify,
        GCGPickRoundInfoUpdateNotify,
    };
    use open_shen_resources::{
        GcgPickCandidates, GcgPickGroupRow, GcgPickSeen, GcgPickSource, GcgPicker, Table,
    };
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::model::{GcgActiveDuel, GcgCardId};
    use crate::testing::{Harness, NOW, UID, gcg_tables, test_pack};

    const NOW_S: u32 = 1_795_003_200;
    const PLAYER: Uid = Uid(7);
    const RIVAL: Uid = Uid(8);

    fn round(
        round: u32,
        picker: GcgPicker,
        pick_num: u32,
        duration_s: Option<u32>,
    ) -> GcgPickRoundRow {
        GcgPickRoundRow {
            round,
            picker,
            pick_num,
            duration_s,
        }
    }

    fn candidates(ids: &[u32]) -> Vec<Candidate> {
        ids.iter()
            .map(|&id| Candidate { id, weight: 100 })
            .collect()
    }

    fn rng() -> WorldRng {
        WorldRng::from_seed(5)
    }

    /// First picks one, second picks two, both pick one; 30 s each but the last.
    fn three_rounds() -> Vec<GcgPickRoundRow> {
        vec![
            round(1, GcgPicker::First, 1, Some(30)),
            round(2, GcgPicker::Second, 2, Some(30)),
            round(3, GcgPicker::Both, 1, None),
        ]
    }

    fn human_draft() -> PickDraft {
        let pool = candidates(&[11, 12, 13, 14, 15, 16]);
        PickDraft::new(three_rounds(), pool, [PLAYER, RIVAL], NOW_S, &mut rng())
    }

    #[test]
    fn rounds_run_in_order_with_their_picker_pick_number_and_expiry() {
        let mut draft = human_draft();
        let mut rng = rng();

        let first = draft.round_info();
        assert_eq!(
            (first.round, first.cur_uid, first.cur_pick_num),
            (1, PLAYER.0, 1)
        );
        assert_eq!(first.expire_time, NOW_S + 30);
        assert_eq!(first.cur_pick_list, [0]);

        assert_eq!(draft.confirm(PLAYER, &[11], NOW_S + 5, &mut rng), Ok(true));
        let second = draft.round_info();
        assert_eq!(
            (second.round, second.cur_uid, second.cur_pick_num),
            (2, RIVAL.0, 2)
        );
        assert_eq!(second.expire_time, NOW_S + 35);
        assert_eq!(second.player_pick_info_list[0].pick_list, [11]);
        assert_eq!(second.player_pick_info_list[1].uid, RIVAL.0);

        assert_eq!(
            draft.confirm(RIVAL, &[13, 12], NOW_S + 6, &mut rng),
            Ok(true)
        );
        let third = draft.round_info();
        assert_eq!((third.round, third.cur_uid, third.cur_pick_num), (3, 0, 1));
        assert_eq!(third.expire_time, 0);
        assert_eq!(draft.expire_at(), None);
        assert!(!draft.is_finished());
    }

    #[test]
    fn only_the_round_s_picker_may_select_or_confirm() {
        let mut draft = human_draft();

        assert_eq!(draft.select(RIVAL, &[11]), Err(PickError::NotPicker(RIVAL)));
        assert_eq!(
            draft.confirm(RIVAL, &[11], NOW_S, &mut rng()),
            Err(PickError::NotPicker(RIVAL))
        );
        assert_eq!(
            draft.confirm(Uid(99), &[11], NOW_S, &mut rng()),
            Err(PickError::NotPicker(Uid(99)))
        );
        assert_eq!(draft.select(PLAYER, &[12]), Ok(()));
        assert_eq!(draft.round_info().cur_pick_list, [12]);
    }

    #[test]
    fn a_select_takes_exactly_the_pick_number_of_free_candidates_or_empty_slots() {
        let mut draft = human_draft();
        draft.confirm(PLAYER, &[11], NOW_S, &mut rng()).unwrap();

        assert_eq!(draft.select(RIVAL, &[0, 12]), Ok(()));
        assert_eq!(draft.select(RIVAL, &[0, 0]), Ok(()));
        for bad in [&[12][..], &[12, 13, 14], &[12, 12], &[11, 12], &[12, 99]] {
            assert_eq!(
                draft.select(RIVAL, bad),
                Err(PickError::BadSelect),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_confirm_refuses_empty_slots_repeats_and_candidates_already_taken() {
        let mut draft = human_draft();
        let mut rng = rng();
        draft.confirm(PLAYER, &[11], NOW_S, &mut rng).unwrap();

        for bad in [&[0, 12][..], &[12], &[12, 12], &[11, 12], &[12, 99]] {
            assert_eq!(
                draft.confirm(RIVAL, bad, NOW_S, &mut rng),
                Err(PickError::BadConfirm),
                "{bad:?}"
            );
        }
        assert_eq!(draft.picks(RIVAL), [] as [u32; 0]);
    }

    #[test]
    fn a_both_round_ends_once_each_seat_confirmed_and_then_the_draft_is_finished() {
        let mut draft = human_draft();
        let mut rng = rng();
        draft.confirm(PLAYER, &[11], NOW_S, &mut rng).unwrap();
        draft.confirm(RIVAL, &[12, 13], NOW_S, &mut rng).unwrap();

        assert_eq!(draft.confirm(RIVAL, &[14], NOW_S, &mut rng), Ok(false));
        assert_eq!(
            draft.confirm(RIVAL, &[15], NOW_S, &mut rng),
            Err(PickError::NotPicker(RIVAL))
        );
        assert_eq!(
            draft.confirm(PLAYER, &[14], NOW_S, &mut rng),
            Err(PickError::BadConfirm)
        );
        assert_eq!(draft.confirm(PLAYER, &[16], NOW_S, &mut rng), Ok(true));

        assert!(draft.is_finished());
        assert_eq!(draft.picks(PLAYER), [11, 16]);
        assert_eq!(draft.picks(RIVAL), [12, 13, 14]);
    }

    #[test]
    fn the_ai_seat_picks_at_the_start_of_each_of_its_rounds() {
        let pool = candidates(&[11, 12, 13, 14, 15, 16]);
        let mut draft = PickDraft::new(three_rounds(), pool, [PLAYER, AI_SEAT], NOW_S, &mut rng());
        let mut rng = rng();

        draft.confirm(PLAYER, &[11], NOW_S, &mut rng).unwrap();

        let both = draft.round_info();
        assert_eq!(both.round, 3);
        let ai_picks = draft.picks(AI_SEAT).to_vec();
        assert_eq!(ai_picks.len(), 3);
        assert!(!ai_picks.contains(&11));
        let mut distinct = ai_picks.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 3);
        assert_eq!(
            draft.confirm(AI_SEAT, &[0], NOW_S, &mut rng),
            Err(PickError::NotPicker(AI_SEAT))
        );
    }

    #[test]
    fn expiry_keeps_the_free_tentative_picks_and_fills_the_rest_by_weight() {
        let rounds = vec![round(1, GcgPicker::Second, 3, Some(30))];
        let mut pool = candidates(&[11, 12, 13, 14]);
        pool[3].weight = 0;
        let mut draft = PickDraft::new(rounds, pool, [PLAYER, RIVAL], NOW_S, &mut rng());
        draft.select(RIVAL, &[0, 12, 0]).unwrap();

        draft.expire(NOW_S + 30, &mut rng());

        assert!(draft.is_finished());
        let picks = draft.picks(RIVAL);
        assert_eq!(picks[0], 12);
        let mut rest = picks[1..].to_vec();
        rest.sort_unstable();
        assert_eq!(rest, [11, 13]);
    }

    #[test]
    fn the_draw_offers_each_group_once_by_weight() {
        let mut tables = GcgTables::default();
        let group = |id, weight| GcgPickGroupRow {
            id,
            character_id: 1,
            cards: vec![101],
            weight,
        };
        let groups = vec![group(1, 100), group(2, 100), group(3, 0), group(4, 1500)];
        tables.pick_groups = Table::from_rows("groups", groups).unwrap();

        let candidates = GcgPickCandidates {
            source: GcgPickSource::PickGroup,
            count: 3,
            seen: Vec::new(),
        };

        let drawn = draw_candidates(&tables, &candidates, &mut rng());

        let mut ids: Vec<u32> = drawn.iter().map(|candidate| candidate.id).collect();
        ids.sort_unstable();
        assert_eq!(ids, [1, 2, 4]);
        assert!(drawn.iter().all(|candidate| candidate.weight > 0));
    }

    fn rule(business_type: u32, game_id: u32, match_id: u32, count: u32) -> GcgPickDraftRow {
        GcgPickDraftRow {
            business_type,
            game_id,
            match_id,
            rounds: three_rounds(),
            candidates: GcgPickCandidates {
                source: GcgPickSource::PickGroup,
                count,
                seen: Vec::new(),
            },
            drafts: 1,
        }
    }

    /// Group `n` brings character `n` and cards `100 + n` and `200 + n`.
    fn groups(count: u32) -> Vec<GcgPickGroupRow> {
        (1..=count)
            .map(|id| GcgPickGroupRow {
                id,
                character_id: id,
                cards: vec![100 + id, 200 + id],
                weight: 100,
            })
            .collect()
    }

    fn tables_with(rules: Vec<GcgPickDraftRow>, group_count: u32) -> GcgTables {
        let mut tables = gcg_tables();
        tables.pick_drafts = Table::from_rows("drafts", rules).unwrap();
        tables.pick_groups = Table::from_rows("groups", groups(group_count)).unwrap();
        tables
    }

    #[test]
    fn a_match_draft_is_found_by_match_id_and_a_journey_one_by_game_id() {
        let tables = tables_with(vec![rule(2, 7001, 41, 6), rule(13, 8101, 0, 6)], 6);

        let key = DraftKey::Match {
            match_id: 41,
            game_id: 7001,
        };
        let matched = find_rule(&tables, key).unwrap();
        let journey = find_rule(&tables, DraftKey::Game(8101)).unwrap();

        assert_eq!(matched.game_id, 7001);
        assert_eq!(journey.business_type, 13);
        assert_eq!(
            find_rule(&tables, DraftKey::Game(7001)),
            Err(PickError::NoRule(DraftKey::Game(7001)))
        );
    }

    #[test]
    fn a_draft_without_rules_a_known_pool_a_duel_kind_or_enough_groups_is_closed() {
        let mut unknown = rule(2, 1, 41, 6);
        unknown.candidates.source = GcgPickSource::Unknown;
        let gm = rule(1, 1, 42, 6);
        let big = rule(2, 1, 43, 7);
        let tables = tables_with(vec![unknown, gm, big], 6);

        let key = |match_id| DraftKey::Match {
            match_id,
            game_id: 1,
        };
        let mut errors: Vec<PickError> = [41, 42, 43]
            .into_iter()
            .map(|id| find_rule(&tables, key(id)).unwrap_err())
            .collect();
        errors.insert(0, find_rule(&tables, DraftKey::Game(40)).unwrap_err());

        assert_eq!(
            errors,
            [
                PickError::NoRule(DraftKey::Game(40)),
                PickError::UnknownSource,
                PickError::NoDuelKind(1),
                PickError::PoolTooSmall { pool: 6, count: 7 },
            ]
        );
        assert!(
            errors
                .iter()
                .all(|error| error.retcode() == Retcode::FEATURE_CLOSED)
        );
    }

    #[test]
    fn a_picked_deck_is_each_group_s_character_then_its_cards() {
        let tables = tables_with(Vec::new(), 4);

        let deck = picked_deck(&tables, &[3, 1]);

        assert_eq!(deck.characters, [GcgCardId(3), GcgCardId(1)]);
        let cards: Vec<u32> = deck.cards.iter().map(|card| card.0).collect();
        assert_eq!(cards, [103, 203, 101, 201]);
    }

    fn harness_with(rules: Vec<GcgPickDraftRow>) -> Harness {
        let mut harness = Harness::new();
        let mut pack = test_pack();
        pack.set_gcg(tables_with(rules, 6));
        harness.world.insert_resource(GameData(Arc::new(pack)));
        harness
    }

    /// A journey draft of game 1: player first, the AI second, both last.
    fn opened() -> Harness {
        let mut harness = harness_with(vec![rule(13, 1, 0, 6)]);
        let player = harness.player;
        open(&mut harness.world, player, UID, DraftKey::Game(1)).unwrap();
        harness.settle();
        harness
    }

    #[test]
    fn an_opened_draft_sends_its_detail_and_a_confirm_moves_on_past_the_ai_s_round() {
        let mut harness = opened();

        let detail = harness.sent_of::<GCGPickDetailNotify>();
        assert_eq!(detail.len(), 1);
        assert_eq!(detail[0].candidate_pick_list.len(), 6);
        assert_eq!((detail[0].game_id, detail[0].match_id), (1, 0));
        assert_eq!(detail[0].first_hand_uid, UID.0);
        assert_eq!(
            detail[0].business_type,
            GCGGameBusinessType::ACTIVITY_JOURNEY
        );
        let round = detail[0].round_info.clone().unwrap();
        assert_eq!((round.round, round.cur_uid), (1, UID.0));

        let pick = detail[0].candidate_pick_list[0];
        let confirm = GCGPickConfirmReq {
            cur_pick_list: vec![pick],
            ..GCGPickConfirmReq::default()
        };
        let ctx = harness.ctx(2);
        on_confirm(&mut harness.world, &ctx, confirm);
        harness.settle();

        let updates = harness.sent_of::<GCGPickRoundInfoUpdateNotify>();
        assert_eq!(updates.len(), 1);
        let round = updates[0].round_info.clone().unwrap();
        assert_eq!((round.round, round.cur_uid), (3, 0));
        assert_eq!(round.player_pick_info_list[0].pick_list, [pick]);
        assert_eq!(round.player_pick_info_list[1].pick_list.len(), 3);
    }

    fn confirm_free(harness: &mut Harness) {
        let room = room_of(&mut harness.world, UID).unwrap();
        let draft = &harness.world.get::<PickRoom>(room).unwrap().draft;
        let taken: Vec<u32> = draft
            .seats()
            .iter()
            .flat_map(|&uid| draft.picks(uid).to_vec())
            .collect();
        let free = draft
            .candidate_ids()
            .into_iter()
            .find(|id| !taken.contains(id))
            .unwrap();
        let confirm = GCGPickConfirmReq {
            cur_pick_list: vec![free],
            ..GCGPickConfirmReq::default()
        };
        let ctx = harness.ctx(3);
        on_confirm(&mut harness.world, &ctx, confirm);
        harness.settle();
    }

    #[test]
    fn a_finished_draft_starts_a_journey_duel_of_the_player_s_picked_deck() {
        let mut harness = opened();

        confirm_free(&mut harness);
        confirm_free(&mut harness);

        let finish = harness.sent_of::<GCGPickFinishNotify>();
        assert_eq!(finish.len(), 1);
        assert!(!finish[0].is_force_stop);
        assert!(room_of(&mut harness.world, UID).is_none());
        let creates = harness.captured().creates.clone();
        assert_eq!(creates.len(), 1);
        let plan = &creates[0].plan;
        assert_eq!(plan.business, BusinessType::ActivityJourney);
        assert_eq!(plan.game_id, GameId(1));
        assert!(plan.fixed_deck);
        assert_eq!(plan.deck.characters.len(), 2);
        assert_eq!(plan.deck.cards.len(), 4);
    }

    #[test]
    fn an_expired_round_picks_for_the_player_and_moves_on() {
        let mut harness = opened();
        harness.sent();

        harness.advance_to(UnixMillis(NOW.0 + 29_000));
        assert!(harness.sent_of::<GCGPickRoundInfoUpdateNotify>().is_empty());
        harness.advance_to(UnixMillis(NOW.0 + 30_000));

        let updates = harness.sent_of::<GCGPickRoundInfoUpdateNotify>();
        assert_eq!(updates.len(), 1);
        let round = updates[0].round_info.clone().unwrap();
        assert_eq!(round.round, 3);
        assert_eq!(round.player_pick_info_list[0].pick_list.len(), 1);
    }

    #[test]
    fn a_give_up_force_stops_the_draft_and_starts_no_duel() {
        let mut harness = opened();
        harness.sent();

        let ctx = harness.ctx(2);

        on_give_up(&mut harness.world, &ctx, GCGPickGiveUpReq::default());
        harness.settle();

        let finish = harness.sent_of::<GCGPickFinishNotify>();
        assert_eq!(finish.len(), 1);
        assert!(finish[0].is_force_stop);
        assert_eq!(finish[0].force_stop_uid, UID.0);
        assert!(room_of(&mut harness.world, UID).is_none());
        assert!(harness.captured().creates.is_empty());
    }

    #[test]
    fn a_detail_request_resends_the_detail_and_login_arms_the_rejoin_prompt() {
        let mut harness = opened();
        harness.sent();
        let player = harness.player;

        let ctx = harness.ctx(2);

        on_detail(&mut harness.world, &ctx, GCGPickDetailReq::default());
        assert_eq!(harness.sent_of::<GCGPickDetailNotify>().len(), 1);

        on_login(&mut harness.world, player);
        assert_eq!(harness.sent_of::<GCGPickInfoNotify>().len(), 1);
    }

    #[test]
    fn without_a_draft_the_requests_change_and_send_nothing() {
        let mut harness = harness_with(Vec::new());
        let player = harness.player;

        let ctx = harness.ctx(2);

        on_detail(&mut harness.world, &ctx, GCGPickDetailReq::default());
        let ctx = harness.ctx(3);
        on_give_up(&mut harness.world, &ctx, GCGPickGiveUpReq::default());
        on_login(&mut harness.world, player);
        let select = GCGPickSelectReq {
            pick_list: vec![1],
            ..GCGPickSelectReq::default()
        };
        let ctx = harness.ctx(4);
        on_select(&mut harness.world, &ctx, select);
        harness.settle();

        assert!(harness.sent().is_empty());
        assert!(harness.captured().creates.is_empty());
    }

    #[test]
    fn a_closed_draft_or_one_opened_in_a_duel_or_a_draft_is_refused() {
        let mut harness = harness_with(vec![rule(13, 1, 0, 6)]);
        let player = harness.player;

        let closed = open(&mut harness.world, player, UID, DraftKey::Game(2));
        assert_eq!(closed.unwrap_err().retcode(), Retcode::FEATURE_CLOSED);
        open(&mut harness.world, player, UID, DraftKey::Game(1)).unwrap();
        let again = open(&mut harness.world, player, UID, DraftKey::Game(1));
        assert_eq!(
            again.unwrap_err().retcode(),
            Retcode::GCG_FESTIVAL_MODE_IN_PICK
        );

        let mut harness = harness_with(vec![rule(13, 1, 0, 6)]);
        let player = harness.player;
        let active = GcgActiveDuel {
            duel_id: 1,
            verify_code: 2,
            business: BusinessType::Match,
            game_id: GameId(1),
            custom_params: Vec::new(),
        };
        harness.world.entity_mut(player).insert(active);
        let in_duel = open(&mut harness.world, player, UID, DraftKey::Game(1));
        assert_eq!(in_duel.unwrap_err().retcode(), Retcode::GCG_ALREADY_IN_DUEL);
        harness.settle();
        assert!(harness.sent_of::<GCGPickDetailNotify>().is_empty());
    }

    fn edition_group(id: u32, weight: u32) -> GcgPickGroupRow {
        GcgPickGroupRow {
            id,
            character_id: id % 10_000,
            cards: vec![311_101],
            weight,
        }
    }

    /// Editions 161 and 171 with their monster blocks, and a 501 block of ten card decks.
    fn edition_tables() -> GcgTables {
        let mut tables = gcg_tables();
        let ids = [161_101, 162_101, 171_101, 171_102, 172_101, 501_101];
        let groups = ids.map(|id| edition_group(id, 100)).to_vec();
        tables.pick_groups = Table::from_rows("groups", groups).unwrap();
        tables
    }

    #[test]
    fn a_heated_battle_match_without_an_overlay_row_takes_the_wiki_draft() {
        let tables = edition_tables();
        let key = DraftKey::Match {
            match_id: 109,
            game_id: 25,
        };

        let draft = find_rule(&tables, key).unwrap();

        let rounds = [
            round(1, GcgPicker::First, 1, None),
            round(2, GcgPicker::Second, 2, None),
            round(3, GcgPicker::First, 2, None),
            round(4, GcgPicker::Second, 1, None),
        ];
        assert_eq!(draft.rounds, rounds);
        assert_eq!(
            (draft.business_type, draft.game_id, draft.match_id),
            (2, 25, 109)
        );
        let seen: Vec<u32> = draft.candidates.seen.iter().map(|seen| seen.id).collect();
        assert_eq!(seen, [171_101, 171_102, 172_101]);
        assert_eq!(draft.candidates.count, 3);
        assert_eq!(draft.candidates.source, GcgPickSource::PickGroup);
        assert_eq!(
            find_rule(&GcgTables::default(), key),
            Err(PickError::NoRule(key))
        );
    }

    #[test]
    fn an_overlay_row_overrides_the_wiki_draft_and_a_journey_has_no_wiki_draft() {
        let mut tables = edition_tables();
        tables.pick_drafts = Table::from_rows("drafts", vec![rule(2, 25, 109, 1)]).unwrap();
        let key = DraftKey::Match {
            match_id: 109,
            game_id: 25,
        };

        let draft = find_rule(&tables, key).unwrap();

        assert_eq!(draft.rounds, three_rounds());
        assert_eq!(
            find_rule(&tables, DraftKey::Game(25)),
            Err(PickError::NoRule(DraftKey::Game(25)))
        );
    }

    #[test]
    fn a_draft_listing_seen_ids_draws_only_those_groups() {
        let tables = edition_tables();
        let seen = |id| GcgPickSeen { id, drafts: 1 };
        let candidates = GcgPickCandidates {
            source: GcgPickSource::PickGroup,
            count: 5,
            seen: vec![seen(161_101), seen(501_101), seen(999_999)],
        };

        let drawn = draw_candidates(&tables, &candidates, &mut rng());

        let mut ids: Vec<u32> = drawn.iter().map(|candidate| candidate.id).collect();
        ids.sort_unstable();
        assert_eq!(ids, [161_101, 501_101]);
    }

    #[test]
    fn the_detail_lists_the_player_s_card() {
        let mut harness = harness_with(vec![rule(13, 1, 0, 6)]);
        let player = harness.player;
        let card = OnlinePlayerInfo {
            uid: UID.0,
            nickname: "Traveler".into(),
            ..OnlinePlayerInfo::default()
        };
        harness.world.entity_mut(player).insert(PlayerCard(card));

        open(&mut harness.world, player, UID, DraftKey::Game(1)).unwrap();

        let detail = harness.sent_of::<GCGPickDetailNotify>();
        assert_eq!(detail[0].player_info_list.len(), 1);
        assert_eq!(detail[0].player_info_list[0].nickname, "Traveler");
    }
}
