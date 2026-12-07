//! Card game pick drafts from the 7.2 client: rounds of picks, then a duel of the picked decks.

use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GCGPickConfirmReq, GCGPickConfirmRsp, GCGPickDetailNotify, GCGPickDetailReq,
    GCGPickFinishNotify, GCGPickGiveUpReq, GCGPickInfoNotify, GCGPickPlayerInfo, GCGPickRoundInfo,
    GCGPickRoundInfoUpdateNotify, GCGPickSelectNotify, GCGPickSelectReq, GCGPickSelectRsp,
    OnlinePlayerInfo,
};
use open_shen_resources::GcgTables;
use open_shen_resources::gcg_pick::{
    AI_SEAT, Below, DraftRuleError, PickDraft, PickRefusal, PickRound, PickRule, add_random_cards,
    draw_candidates, find_rule, picked_deck,
};
use open_shen_types::{ClientSeq, PointId, Retcode, Uid};
use tracing::{debug, warn};

use crate::duel::{self, DUEL_DUNGEON, DuelPlan};
use crate::intent::ForwardPickCall;
use crate::model::{BusinessType, GameId, GcgActiveDuel, GcgCardId, GcgDeck, GcgDuelLink};

pub use open_shen_resources::gcg_pick::DraftKey;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PickError {
    #[error(transparent)]
    Rule(#[from] DraftRuleError),
    #[error("business type {0} has no duel kind")]
    NoDuelKind(u32),
    #[error("already in a duel")]
    InDuel,
    #[error("already in a pick draft")]
    InDraft,
    #[error("no pick draft running")]
    NoDraft,
    #[error(transparent)]
    Refused(#[from] PickRefusal),
}

impl PickError {
    pub fn retcode(&self) -> Retcode {
        match self {
            Self::Rule(_) | Self::NoDuelKind(_) => Retcode::FEATURE_CLOSED,
            Self::InDuel => Retcode::GCG_ALREADY_IN_DUEL,
            Self::InDraft => Retcode::GCG_FESTIVAL_MODE_IN_PICK,
            Self::NoDraft => Retcode::GCG_PICK_BACK_NO_GAME,
            Self::Refused(refusal) => refusal.retcode(),
        }
    }
}

/// A formed pick team's draft, as multi answers it: the pick groups its engine can run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickStart {
    pub match_id: u32,
    pub game_id: u32,
    pub playable: BTreeSet<u32>,
    /// A two-player draft multi hosts, or 0 for the lone player's draft here.
    pub draft_id: u32,
}

/// A seat's request in a two-player draft multi hosts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickCall {
    Select(Vec<u32>),
    Confirm(Vec<u32>),
    Detail,
    GiveUp,
    /// At login: moves the seat to this server and delivers nothing, since a gone draft is no game.
    Rejoin,
}

/// The player's seat in multi's two-player draft of this id.
///
/// Saved, so a relog rejoins it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GcgPickLink(pub u32);

/// The shared rules, refused when their business type names no duel kind here.
fn draft_rule(
    tables: &GcgTables,
    key: DraftKey,
    playable: &BTreeSet<u32>,
) -> Result<(PickRule, BusinessType), PickError> {
    let rule = find_rule(tables, key, playable)?;
    let business = BusinessType::from_wire(rule.row.business_type);
    let business = business.ok_or(PickError::NoDuelKind(rule.row.business_type))?;

    Ok((rule, business))
}

/// The picks' characters and cards, plus six per character from the `shown` groups' cards.
fn deck_of(tables: &GcgTables, picks: &[u32], random: Option<(&[u32], Below<'_>)>) -> GcgDeck {
    let mut picked = picked_deck(tables, picks);
    if let Some((shown, below)) = random {
        add_random_cards(&mut picked, tables, shown, below);
    }

    GcgDeck {
        characters: picked.characters.into_iter().map(GcgCardId).collect(),
        cards: picked.cards.into_iter().map(GcgCardId).collect(),
        ..GcgDeck::default()
    }
}

fn round_info(round: PickRound) -> GCGPickRoundInfo {
    let players = round.seats.into_iter().map(|seat| GCGPickPlayerInfo {
        uid: seat.uid.0,
        pick_list: seat.picks,
        ..GCGPickPlayerInfo::default()
    });

    GCGPickRoundInfo {
        player_pick_info_list: players.collect(),
        cur_pick_list: round.cur_pick_list,
        round: round.round,
        cur_uid: round.cur_uid.0,
        cur_pick_num: round.cur_pick_num,
        expire_time: round.expire_time,
        ..GCGPickRoundInfo::default()
    }
}

/// A running draft, on its own entity so it outlives the player's relog on this node.
#[derive(Component, Debug)]
struct PickRoom {
    draft: PickDraft,
    business: BusinessType,
    game_id: GameId,
    match_id: u32,
    /// The human seats' cards, from which the 7.2 client tells its own by uid.
    players: Vec<OnlinePlayerInfo>,
    timer: Option<TimerId>,
}

/// Opens the player's draft against the AI seat over the pick groups multi's engine can run.
pub fn open(
    world: &mut World,
    player: Entity,
    uid: Uid,
    key: DraftKey,
    playable: &BTreeSet<u32>,
) -> Result<(), PickError> {
    let data = world.resource::<GameData>().0.clone();
    let (rule, business) = draft_rule(data.gcg(), key, playable)?;
    let entity = world.entity(player);
    if entity.contains::<GcgActiveDuel>() || entity.contains::<GcgDuelLink>() {
        return Err(PickError::InDuel);
    }

    if in_draft(world, uid) {
        return Err(PickError::InDraft);
    }

    let card = world.get::<PlayerCard>(player).map(|card| card.0.clone());
    let now_s = now_s(world);
    let mut rng = world.resource_mut::<WorldRng>();
    let mut below = |bound| rng.below(bound);
    let candidates = draw_candidates(&rule.pool, rule.row.candidates.count, &mut below);
    let mut draft = PickDraft::new(
        rule.row.rounds,
        candidates,
        [uid, AI_SEAT],
        now_s,
        &mut below,
    );
    draft.take_updates();
    let room = PickRoom {
        draft,
        business,
        game_id: GameId(rule.row.game_id),
        match_id: rule.row.match_id,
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

/// Multi answered a formed pick team with its draft instead of a duel.
pub fn on_match_formed(world: &mut World, uid: Uid, start: &PickStart) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return debug!(
            "dropped the pick draft of match {} for {uid}, gone",
            start.match_id
        );
    };

    if start.draft_id != 0 {
        return link(world, uid, player, start.draft_id);
    }

    let key = DraftKey::Match { match_id: start.match_id, game_id: start.game_id };
    if let Err(error) = open(world, player, uid, key, &start.playable) {
        refused(uid, "open", &error);
    }
}

/// Asks multi for the detail only once linked, so the client hears it after the match result.
fn link(world: &mut World, uid: Uid, player: Entity, draft_id: u32) {
    world.entity_mut(player).insert(GcgPickLink(draft_id));
    forward(world, &unasked(uid, player), draft_id, PickCall::Detail);
}

/// A call the server makes for the player, which answers no request.
fn unasked(uid: Uid, player: Entity) -> HandlerCtx {
    HandlerCtx {
        uid,
        player,
        client_seq: ClientSeq::NONE,
        sent_ms: None,
    }
}

/// A new draft waits for the running one, here or in multi.
pub(crate) fn in_draft(world: &World, uid: Uid) -> bool {
    room_of(world, uid).is_some() || linked_draft(world, uid).is_some()
}

/// A duel start here waits for a draft here.
///
/// Multi refuses a seat of its own drafts itself.
pub(crate) fn drafting_here(world: &World, uid: Uid) -> bool {
    room_of(world, uid).is_some()
}

/// The draft multi hosts for `uid`, unless a draft here holds the player.
fn remote_draft(world: &World, uid: Uid) -> Option<u32> {
    if room_of(world, uid).is_some() {
        return None;
    }

    linked_draft(world, uid)
}

fn linked_draft(world: &World, uid: Uid) -> Option<u32> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    world.get::<GcgPickLink>(player).map(|link| link.0)
}

fn forward(world: &mut World, ctx: &HandlerCtx, draft_id: u32, call: PickCall) {
    let forward = ForwardPickCall { ctx: *ctx, draft_id, call };
    request(world, forward);
}

/// Multi answered a seat's call.
///
/// Select and confirm answer the request it came from.
pub fn on_call_reply(
    world: &mut World,
    ctx: &HandlerCtx,
    draft_id: u32,
    call: &PickCall,
    reply: Result<(Retcode, Vec<u32>), String>,
) {
    let (retcode, list) = reply.unwrap_or_else(|error| {
        debug!("{} pick call not answered: {error}", ctx.uid);
        (Retcode::FAIL, Vec::new())
    });

    let gave_up = matches!(call, PickCall::GiveUp) && retcode.is_success();
    if gave_up || retcode == Retcode::GCG_PICK_BACK_NO_GAME {
        on_remote_ended(world, ctx.uid, draft_id);
    }

    if matches!(call, PickCall::Rejoin) && retcode.is_success() {
        return send(
            world,
            Recipient::Player(ctx.uid),
            GCGPickInfoNotify::default(),
        );
    }

    let mut outbox = world.resource_mut::<Outbox>();

    match call {
        PickCall::Select(_) => outbox.respond(ctx, select_rsp(retcode, list)),
        PickCall::Confirm(_) => outbox.respond(ctx, confirm_rsp(retcode, list)),
        PickCall::Detail | PickCall::GiveUp | PickCall::Rejoin if !retcode.is_success() => {
            debug!("{} pick call refused: {retcode:?}", ctx.uid);
        }
        PickCall::Detail | PickCall::GiveUp | PickCall::Rejoin => {}
    }
}

/// Multi's draft `draft_id` ended.
///
/// Returns false when the seat is linked to another draft or none.
pub fn on_remote_ended(world: &mut World, uid: Uid, draft_id: u32) -> bool {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return false;
    };

    if world.get::<GcgPickLink>(player) != Some(&GcgPickLink(draft_id)) {
        return false;
    }

    world.entity_mut(player).remove::<GcgPickLink>();

    true
}

pub(crate) fn on_select(world: &mut World, ctx: &HandlerCtx, req: GCGPickSelectReq) {
    if let Some(draft_id) = remote_draft(world, ctx.uid) {
        return forward(world, ctx, draft_id, PickCall::Select(req.pick_list));
    }

    let rsp = select_here(world, ctx, req);
    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

pub(crate) fn on_confirm(world: &mut World, ctx: &HandlerCtx, req: GCGPickConfirmReq) {
    if let Some(draft_id) = remote_draft(world, ctx.uid) {
        return forward(world, ctx, draft_id, PickCall::Confirm(req.cur_pick_list));
    }

    let rsp = confirm_here(world, ctx, req);
    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

/// A refusal carries the requester's tentative list as held, which the 7.2 client puts back.
fn select_here(world: &mut World, ctx: &HandlerCtx, req: GCGPickSelectReq) -> GCGPickSelectRsp {
    let Some(room) = room_of(world, ctx.uid) else {
        refused(ctx.uid, "select", &PickError::NoDraft);
        return select_rsp(PickError::NoDraft.retcode(), req.pick_list);
    };

    let mut state = world
        .get_mut::<PickRoom>(room)
        .expect("room_of found the room");
    if let Err(refusal) = state.draft.select(ctx.uid, &req.pick_list) {
        let error = PickError::from(refusal);
        refused(ctx.uid, "select", &error);

        return select_rsp(error.retcode(), state.draft.held_list(ctx.uid));
    }

    let others: Vec<Uid> = state.draft.humans().filter(|&uid| uid != ctx.uid).collect();
    let notify = GCGPickSelectNotify {
        cur_pick_list: req.pick_list.clone(),
        uid: ctx.uid.0,
        ..GCGPickSelectNotify::default()
    };

    for uid in others {
        send(world, Recipient::Player(uid), notify.clone());
    }

    select_rsp(Retcode::SUCC, req.pick_list)
}

fn select_rsp(retcode: Retcode, cur_pick_list: Vec<u32>) -> GCGPickSelectRsp {
    GCGPickSelectRsp {
        retcode: retcode.0,
        cur_pick_list,
        ..GCGPickSelectRsp::default()
    }
}

fn confirm_here(world: &mut World, ctx: &HandlerCtx, req: GCGPickConfirmReq) -> GCGPickConfirmRsp {
    let retcode = match confirm_picks(world, ctx.uid, &req.cur_pick_list) {
        Ok(()) => Retcode::SUCC,
        Err(error) => {
            refused(ctx.uid, "confirm", &error);
            error.retcode()
        }
    };

    confirm_rsp(retcode, req.cur_pick_list)
}

fn confirm_rsp(retcode: Retcode, cur_pick_list: Vec<u32>) -> GCGPickConfirmRsp {
    GCGPickConfirmRsp {
        retcode: retcode.0,
        cur_pick_list,
        ..GCGPickConfirmRsp::default()
    }
}

fn confirm_picks(world: &mut World, uid: Uid, list: &[u32]) -> Result<(), PickError> {
    let room = room_of(world, uid).ok_or(PickError::NoDraft)?;

    let now_s = now_s(world);
    let ended = world.resource_scope(|world, mut rng: Mut<WorldRng>| {
        let mut state = world
            .get_mut::<PickRoom>(room)
            .expect("room_of found the room");
        state
            .draft
            .confirm(uid, list, now_s, &mut |bound| rng.below(bound))
    })?;

    if ended {
        next_round(world, room);
    }

    Ok(())
}

pub(crate) fn on_detail(world: &mut World, ctx: &HandlerCtx, _: GCGPickDetailReq) {
    if let Some(draft_id) = remote_draft(world, ctx.uid) {
        return forward(world, ctx, draft_id, PickCall::Detail);
    }

    let Some(room) = room_of(world, ctx.uid) else {
        return refused(ctx.uid, "detail", &PickError::NoDraft);
    };

    let state = world.get::<PickRoom>(room).expect("room_of found the room");
    let notify = detail_notify(state);
    send(world, Recipient::Player(ctx.uid), notify);
}

pub(crate) fn on_give_up(world: &mut World, ctx: &HandlerCtx, _: GCGPickGiveUpReq) {
    if let Some(draft_id) = remote_draft(world, ctx.uid) {
        return forward(world, ctx, draft_id, PickCall::GiveUp);
    }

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

    for uid in state.draft.humans() {
        send(world, Recipient::Player(uid), notify.clone());
    }
}

/// The rejoin prompt, the fieldless `GCGPickInfoNotify`.
///
/// A seat in multi's draft asks it first.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    if drafting_here(world, uid) {
        return send(world, Recipient::Player(uid), GCGPickInfoNotify::default());
    }

    if let Some(draft_id) = linked_draft(world, uid) {
        forward(world, &unasked(uid, player), draft_id, PickCall::Rejoin);
    }
}

fn refused(uid: Uid, what: &str, error: &PickError) {
    debug!("{uid} pick {what} refused ({:?}): {error}", error.retcode());
}

fn now_s(world: &World) -> u32 {
    let now = world.resource::<WallClock>().now();
    u32::try_from(now.as_secs()).unwrap_or(u32::MAX)
}

fn room_of(world: &World, uid: Uid) -> Option<Entity> {
    let mut rooms = world.try_query::<(Entity, &PickRoom)>()?;
    let mut found = rooms
        .iter(world)
        .filter(|(_, room)| room.draft.seats().contains(&uid));

    found.next().map(|(entity, _)| entity)
}

/// After a round ended: each round's update, then the next round's timer or the finish.
fn next_round(world: &mut World, room: Entity) {
    let Some(mut state) = world.get_mut::<PickRoom>(room) else {
        return;
    };

    let updates = state.draft.take_updates();
    let finished = state.draft.is_finished();
    let humans: Vec<Uid> = state.draft.humans().collect();

    for round in updates {
        let notify = GCGPickRoundInfoUpdateNotify {
            round_info: Some(round_info(round)),
            ..GCGPickRoundInfoUpdateNotify::default()
        };
        send(world, Recipient::Players(humans.clone()), notify);
    }

    if finished {
        finish(world, room);
    } else {
        arm_timer(world, room);
    }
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
            state.draft.expire(now_s, &mut |bound| rng.below(bound));
        }
    });

    next_round(world, fired.owner);
}

/// `GCGPickFinishNotify`, then each human seat's duel of its picked deck against the AI's.
fn finish(world: &mut World, room: Entity) {
    let Some(state) = close(world, room) else {
        return;
    };

    let notify = GCGPickFinishNotify {
        close_time: now_s(world),
        ..GCGPickFinishNotify::default()
    };

    let humans: Vec<Uid> = state.draft.humans().collect();
    let (opponent, mut decks) = seat_decks(world, &state, &humans);

    for uid in humans {
        let deck = decks.next().expect("one deck per human seat");
        send(world, Recipient::Player(uid), notify.clone());
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            debug!("{uid} left before the pick draft's duel");
            continue;
        };

        let plan = picked_plan(&state, deck, opponent.clone());

        duel::start_picked(world, player, uid, plan);
    }
}

/// The AI seat's deck, if it has one, and each human's, built from their picks.
fn seat_decks(
    world: &mut World,
    state: &PickRoom,
    humans: &[Uid],
) -> (Option<GcgDeck>, std::vec::IntoIter<GcgDeck>) {
    let data = world.resource::<GameData>().0.clone();
    let has_ai = state.draft.seats().contains(&AI_SEAT);
    let random = state.business == BusinessType::Match;
    let shown = state.draft.candidate_ids();

    world.resource_scope(|_, mut rng: Mut<WorldRng>| {
        let mut below = |bound| rng.below(bound);
        let mut deck = |uid| {
            let below: Below<'_> = &mut below;
            let draw = random.then_some((shown.as_slice(), below));

            deck_of(data.gcg(), state.draft.picks(uid), draw)
        };

        let opponent = has_ai.then(|| deck(AI_SEAT));
        let decks: Vec<GcgDeck> = humans.iter().map(|&uid| deck(uid)).collect();

        (opponent, decks.into_iter())
    })
}

fn picked_plan(state: &PickRoom, deck: GcgDeck, opponent: Option<GcgDeck>) -> DuelPlan {
    DuelPlan {
        business: state.business,
        game_id: state.game_id,
        deck,
        fixed_deck: true,
        custom_params: Vec::new(),
        dungeon_id: DUEL_DUNGEON,
        point_id: PointId(0),
        forbid_finish_challenges: Vec::new(),
        pve: None,
        opponent,
        ai_hp_bonus: 0,
        challenges: Vec::new(),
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
    let [first_hand, _] = room.draft.seats();

    GCGPickDetailNotify {
        round_info: Some(round_info(room.draft.round_info())),
        candidate_pick_list: room.draft.candidate_ids(),
        game_id: room.game_id.0,
        match_id: room.match_id,
        first_hand_uid: first_hand.0,
        business_type: room.business.wire(),
        player_info_list: room.players.clone(),
        ..GCGPickDetailNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::Packet;
    use open_shen_proto::game::{
        GCGGameBusinessType, GCGLevelType, GCGPickDetailNotify, GCGPickFinishNotify,
        GCGPickInfoNotify, GCGPickRoundInfoUpdateNotify, GCGStartChallengeReq,
        GCGStartChallengeRsp,
    };
    use open_shen_resources::gcg_pick::{BUSINESS_ACTIVITY_JOURNEY, BUSINESS_MATCH};
    use open_shen_resources::{
        GcgPickCandidates, GcgPickDraftRow, GcgPickGroupRow, GcgPickRoundRow, GcgPickSource,
        GcgPickStageRow, GcgPicker, Table,
    };
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::duel::{StartError, enter_deck};
    use crate::model::GcgActiveDuel;
    use crate::testing::{Harness, NOW, UID, gcg_tables, test_pack};

    fn round(
        round: u32,
        picker: GcgPicker,
        pick_num: u32,
        duration_s: Option<u32>,
    ) -> GcgPickRoundRow {
        GcgPickRoundRow { round, picker, pick_num, duration_s }
    }

    fn every(count: u32) -> BTreeSet<u32> {
        (1..=count).collect()
    }

    /// First picks one, second picks two, both pick one.
    ///
    /// 30 s each but the last.
    fn three_rounds() -> Vec<GcgPickRoundRow> {
        vec![
            round(1, GcgPicker::First, 1, Some(30)),
            round(2, GcgPicker::Second, 2, Some(30)),
            round(3, GcgPicker::Both, 1, None),
        ]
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
    fn group(id: u32, weight: u32) -> GcgPickGroupRow {
        GcgPickGroupRow {
            id,
            character_id: id,
            cards: vec![100 + id, 200 + id],
            weight,
        }
    }

    fn groups(count: u32) -> Vec<GcgPickGroupRow> {
        (1..=count).map(|id| group(id, 100)).collect()
    }

    /// Journey stage 1001 plays game 1 and offers every group.
    fn tables_with(rules: Vec<GcgPickDraftRow>, group_count: u32) -> GcgTables {
        let mut tables = gcg_tables();
        tables.pick_drafts = Table::from_rows("drafts", rules).unwrap();
        tables.pick_groups = Table::from_rows("groups", groups(group_count)).unwrap();
        let stage = GcgPickStageRow {
            id: 1001,
            normal_level_id: 1,
            hard_level_id: 2,
            candidates: (1..=group_count).collect(),
        };

        tables.pick_stages = Table::from_rows("stages", vec![stage]).unwrap();

        tables
    }

    /// Multi's draft 9 holds the player, as a formed two-player pick team leaves it.
    fn linked() -> Harness {
        let mut harness = harness_with(Vec::new());
        let start = PickStart {
            match_id: 109,
            game_id: 25,
            playable: BTreeSet::new(),
            draft_id: 9,
        };

        on_match_formed(&mut harness.world, UID, &start);
        harness.settle();

        harness
    }

    #[test]
    fn a_two_player_draft_links_the_seat_then_asks_multi_for_its_detail() {
        let mut harness = linked();

        assert!(harness.sent_of::<GCGPickDetailNotify>().is_empty());
        assert!(in_draft(&harness.world, UID));
        assert!(room_of(&harness.world, UID).is_none());
        let asked: Vec<(u32, PickCall)> = harness
            .captured()
            .pick_calls
            .iter()
            .map(|forward| (forward.draft_id, forward.call.clone()))
            .collect();
        assert_eq!(asked, [(9, PickCall::Detail)]);
    }

    #[test]
    fn a_linked_seat_s_calls_go_to_multi_and_its_replies_answer_them() {
        let mut harness = linked();
        harness.captured().pick_calls.clear();
        let (select, confirm) = (harness.ctx(3), harness.ctx(4));
        let picks = vec![171_101];
        let request = GCGPickSelectReq {
            pick_list: picks.clone(),
            ..GCGPickSelectReq::default()
        };

        on_select(&mut harness.world, &select, request);
        on_confirm(&mut harness.world, &confirm, GCGPickConfirmReq::default());
        on_detail(&mut harness.world, &select, GCGPickDetailReq::default());
        harness.settle();
        let unanswered = harness.sent_of::<GCGPickSelectRsp>().len();
        let calls: Vec<(u32, PickCall)> = harness
            .captured()
            .pick_calls
            .iter()
            .map(|forward| (forward.draft_id, forward.call.clone()))
            .collect();
        let refused = Retcode::GCG_PICK_CUR_UID_NOT_MATCH;
        let held = vec![0];
        on_call_reply(
            &mut harness.world,
            &select,
            9,
            &calls[0].1,
            Ok((Retcode::SUCC, picks.clone())),
        );
        on_call_reply(
            &mut harness.world,
            &confirm,
            9,
            &calls[1].1,
            Ok((refused, held)),
        );
        harness.settle();

        assert_eq!(unanswered, 0);
        assert_eq!(
            calls,
            [
                (9, PickCall::Select(picks.clone())),
                (9, PickCall::Confirm(Vec::new())),
                (9, PickCall::Detail),
            ]
        );
        let sent = harness.sent();
        let [
            Packet::GCGPickSelectRsp(selected),
            Packet::GCGPickConfirmRsp(confirmed),
        ] = &sent[..]
        else {
            panic!("each forwarded request is answered once, in reply order: {sent:?}");
        };

        assert_eq!((selected.retcode, &selected.cur_pick_list), (0, &picks));
        assert_eq!(Retcode(confirmed.retcode), refused);
    }

    #[test]
    fn a_draft_multi_lost_ended_or_given_up_frees_the_seat() {
        let mut lost = linked();
        let ctx = lost.ctx(3);
        let call = PickCall::Select(vec![0]);
        let no_game = Ok((Retcode::GCG_PICK_BACK_NO_GAME, vec![0]));
        on_call_reply(&mut lost.world, &ctx, 9, &call, no_game);
        let mut gave_up = linked();
        let given_up = Ok((Retcode::SUCC, Vec::new()));
        on_call_reply(&mut gave_up.world, &ctx, 9, &PickCall::GiveUp, given_up);
        let mut ended = linked();

        let unlinked = on_remote_ended(&mut ended.world, UID, 9);

        assert!(!in_draft(&lost.world, UID));
        assert!(!in_draft(&gave_up.world, UID));
        assert!(unlinked);
        assert!(!in_draft(&ended.world, UID));
    }

    #[test]
    fn another_draft_s_end_or_reply_leaves_the_seat_linked() {
        let mut harness = linked();
        let ctx = harness.ctx(3);
        let call = PickCall::Select(vec![0]);
        let no_game = Ok((Retcode::GCG_PICK_BACK_NO_GAME, vec![0]));
        on_call_reply(&mut harness.world, &ctx, 8, &call, no_game);

        let unlinked = on_remote_ended(&mut harness.world, UID, 8);

        assert!(!unlinked);
        assert!(in_draft(&harness.world, UID));
    }

    /// `linked`, saved and restored, then the login burst's hook, with the calls it forwarded.
    fn relogged() -> (Harness, Vec<ForwardPickCall>) {
        let mut harness = linked();
        let envelope = harness
            .registry
            .extract_player(&mut harness.world, UID)
            .unwrap();
        harness.player = harness
            .registry
            .restore_player(&mut harness.world, UID, &envelope, WorldRole::Owner)
            .unwrap();
        harness.settle();
        harness.sent();
        harness.captured().pick_calls.clear();

        let player = harness.player;
        on_login(&mut harness.world, player);
        harness.settle();
        let calls = harness.captured().pick_calls.clone();

        (harness, calls)
    }

    #[test]
    fn a_relogged_seat_asks_multi_to_rejoin_and_prompts_once_its_draft_answers() {
        let (mut harness, calls) = relogged();
        let prompted_at_login = harness.sent_of::<GCGPickInfoNotify>().len();
        let asked: Vec<(u32, PickCall)> = calls
            .iter()
            .map(|forward| (forward.draft_id, forward.call.clone()))
            .collect();

        let ctx = calls[0].ctx;
        on_call_reply(
            &mut harness.world,
            &ctx,
            9,
            &PickCall::Rejoin,
            Ok((Retcode::SUCC, Vec::new())),
        );
        harness.settle();

        assert_eq!(prompted_at_login, 0);
        assert_eq!(asked, [(9, PickCall::Rejoin)]);
        assert_eq!(harness.sent_of::<GCGPickInfoNotify>().len(), 1);
        assert!(in_draft(&harness.world, UID));
    }

    #[test]
    fn a_relogged_seat_whose_draft_is_gone_drops_its_saved_link_and_hears_no_prompt() {
        let (mut harness, calls) = relogged();
        let ctx = calls[0].ctx;
        let no_game = Ok((Retcode::GCG_PICK_BACK_NO_GAME, Vec::new()));

        on_call_reply(&mut harness.world, &ctx, 9, &PickCall::Rejoin, no_game);
        harness.settle();

        assert!(harness.sent_of::<GCGPickInfoNotify>().is_empty());
        assert!(!in_draft(&harness.world, UID));
        let envelope = harness
            .registry
            .extract_player(&mut harness.world, UID)
            .unwrap();
        let restored = harness
            .registry
            .restore_player(&mut harness.world, UID, &envelope, WorldRole::Owner)
            .unwrap();
        assert!(harness.world.get::<GcgPickLink>(restored).is_none());
    }

    #[test]
    fn a_link_to_multi_s_draft_refuses_no_duel_start_here() {
        let harness = linked();

        let free = crate::duel::check_free(&harness.world, harness.player);

        assert!(free.is_ok());
    }

    #[test]
    fn the_shared_business_types_match_the_protocol() {
        assert_eq!(
            i32::try_from(BUSINESS_MATCH).unwrap(),
            GCGGameBusinessType::MATCH.0
        );
        assert_eq!(
            i32::try_from(BUSINESS_ACTIVITY_JOURNEY).unwrap(),
            GCGGameBusinessType::ACTIVITY_JOURNEY.0
        );
    }

    #[test]
    fn a_draft_whose_business_type_has_no_duel_kind_is_closed() {
        let tables = tables_with(vec![rule(1, 1, 42, 6)], 6);
        let key = DraftKey::Match { match_id: 42, game_id: 1 };

        let closed = draft_rule(&tables, key, &every(6)).unwrap_err();

        assert_eq!(closed, PickError::NoDuelKind(1));
        assert_eq!(closed.retcode(), Retcode::FEATURE_CLOSED);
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
        open(
            &mut harness.world,
            player,
            UID,
            DraftKey::Game(1),
            &every(6),
        )
        .unwrap();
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
        confirm_here(&mut harness.world, &ctx, confirm);
        harness.settle();

        let updates = harness.sent_of::<GCGPickRoundInfoUpdateNotify>();
        let rounds: Vec<GCGPickRoundInfo> = updates
            .into_iter()
            .filter_map(|update| update.round_info)
            .collect();
        assert_eq!(rounds.len(), 2);
        assert_eq!((rounds[0].round, rounds[1].round), (2, 3));
        assert_eq!(rounds[1].player_pick_info_list[0].pick_list, [pick]);
        assert_eq!(rounds[1].player_pick_info_list[1].pick_list.len(), 2);
    }

    fn confirm_free(harness: &mut Harness) {
        let room = room_of(&harness.world, UID).unwrap();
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
        confirm_here(&mut harness.world, &ctx, confirm);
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
        assert!(room_of(&harness.world, UID).is_none());
        let creates = harness.captured().creates.clone();
        assert_eq!(creates.len(), 1);
        let plan = &creates[0].plan;
        assert_eq!(plan.business, BusinessType::ActivityJourney);
        assert_eq!(plan.game_id, GameId(1));
        assert!(plan.fixed_deck);
        assert_eq!(plan.deck.characters.len(), 2);
        assert_eq!(plan.deck.cards.len(), 4);
        let opponent = plan.opponent.as_ref().unwrap();
        assert_eq!(opponent.characters.len(), 3);
        assert_eq!(opponent.cards.len(), 6);
        assert!(
            opponent
                .characters
                .iter()
                .all(|card| !plan.deck.characters.contains(card))
        );
    }

    #[test]
    fn a_lone_match_draft_s_deck_draws_its_random_cards_from_groups_it_did_not_pick() {
        let mut harness = harness_with(vec![rule(BUSINESS_MATCH, 1, 109, 6)]);
        let player = harness.player;
        let key = DraftKey::Match { match_id: 109, game_id: 1 };
        open(&mut harness.world, player, UID, key, &every(6)).unwrap();
        harness.settle();

        confirm_free(&mut harness);
        confirm_free(&mut harness);

        let creates = harness.captured().creates.clone();
        let deck = &creates[0].plan.deck;
        let picked: Vec<u32> = deck.characters.iter().map(|card| card.0).collect();
        let from_unpicked = deck
            .cards
            .iter()
            .any(|card| !picked.contains(&(card.0 % 100)));
        assert_eq!(creates[0].plan.business, BusinessType::Match);
        assert!(from_unpicked, "{deck:?}");
    }

    #[test]
    fn a_finish_with_the_player_gone_sends_the_finish_and_starts_no_duel() {
        let mut harness = opened();
        confirm_free(&mut harness);
        let player = harness.player;
        harness.world.entity_mut(player).remove::<PlayerUid>();

        let room = room_of(&harness.world, UID).unwrap();
        let ai_picks = {
            let draft = &harness.world.get::<PickRoom>(room).unwrap().draft;
            draft.picks(AI_SEAT).to_vec()
        };

        let mine = harness
            .world
            .get::<PickRoom>(room)
            .unwrap()
            .draft
            .picks(UID)
            .to_vec();
        let free = (1..=6)
            .find(|id| !ai_picks.contains(id) && !mine.contains(id))
            .unwrap();
        let confirm = GCGPickConfirmReq {
            cur_pick_list: vec![free],
            ..GCGPickConfirmReq::default()
        };

        let ctx = harness.ctx(4);
        confirm_here(&mut harness.world, &ctx, confirm);
        harness.settle();

        assert_eq!(harness.sent_of::<GCGPickFinishNotify>().len(), 1);
        assert!(room_of(&harness.world, UID).is_none());
        assert!(harness.captured().creates.is_empty());
    }

    fn edition_group(id: u32) -> GcgPickGroupRow {
        GcgPickGroupRow {
            id,
            character_id: id % 10_000,
            cards: vec![311_101],
            weight: 100,
        }
    }

    /// Editions 161 and 171 with their monster blocks, and a 501 block of ten card decks.
    fn edition_tables() -> GcgTables {
        let ids = [
            161_101, 162_101, 171_101, 171_102, 171_103, 171_104, 172_101, 172_102, 501_101,
        ];
        let mut tables = gcg_tables();
        let groups = ids.map(edition_group).to_vec();
        tables.pick_groups = Table::from_rows("groups", groups).unwrap();

        tables
    }

    #[test]
    fn a_formed_pick_match_opens_its_draft_over_the_groups_multi_can_run() {
        let mut harness = Harness::new();
        let mut pack = test_pack();
        pack.set_gcg(edition_tables());
        harness.world.insert_resource(GameData(Arc::new(pack)));
        let start = PickStart {
            match_id: 109,
            game_id: 25,
            playable: [171_101, 171_102, 171_103, 171_104, 172_101, 172_102].into(),
            draft_id: 0,
        };

        on_match_formed(&mut harness.world, UID, &start);

        let detail = harness.sent_of::<GCGPickDetailNotify>();
        assert_eq!(detail.len(), 1);
        assert_eq!((detail[0].match_id, detail[0].game_id), (109, 25));
        assert_eq!(detail[0].business_type, GCGGameBusinessType::MATCH);
        assert_eq!(detail[0].candidate_pick_list.len(), 6);
    }

    #[test]
    fn every_other_duel_start_is_refused_while_a_draft_runs() {
        let mut harness = opened();
        let player = harness.player;
        harness.sent();

        let deck = enter_deck(&harness.world, player, None);
        let start = GCGStartChallengeReq {
            level_type: GCGLevelType::WORLD,
            level_id: 1,
            ..GCGStartChallengeReq::default()
        };

        let ctx = harness.ctx(5);
        crate::duel::on_start(&mut harness.world, &ctx, start);
        harness.settle();

        assert!(matches!(deck, Err(StartError::InDraft)));
        assert_eq!(
            StartError::InDraft.retcode(),
            Retcode::GCG_FESTIVAL_MODE_IN_PICK
        );
        let answered = harness.sent_of::<GCGStartChallengeRsp>();
        assert_eq!(answered.len(), 1);
        assert_eq!(
            Retcode(answered[0].retcode),
            Retcode::GCG_FESTIVAL_MODE_IN_PICK
        );
        assert!(harness.captured().creates.is_empty());
    }

    #[test]
    fn an_expired_round_picks_for_the_player_and_moves_on() {
        let mut harness = opened();
        harness.sent();

        harness.advance_to(UnixMillis(NOW.0 + 29_000));
        assert!(harness.sent_of::<GCGPickRoundInfoUpdateNotify>().is_empty());
        harness.advance_to(UnixMillis(NOW.0 + 30_000));

        let updates = harness.sent_of::<GCGPickRoundInfoUpdateNotify>();
        assert_eq!(updates.len(), 2);
        let round = updates[1].round_info.clone().unwrap();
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
        assert!(room_of(&harness.world, UID).is_none());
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
    fn without_a_draft_the_requests_change_nothing_and_are_answered_no_game() {
        let mut harness = harness_with(Vec::new());
        let player = harness.player;

        let ctx = harness.ctx(2);

        on_detail(&mut harness.world, &ctx, GCGPickDetailReq::default());
        let ctx = harness.ctx(3);
        on_give_up(&mut harness.world, &ctx, GCGPickGiveUpReq::default());
        on_login(&mut harness.world, player);
        let select = GCGPickSelectReq { pick_list: vec![1], ..GCGPickSelectReq::default() };
        let ctx = harness.ctx(4);
        let selected = select_here(&mut harness.world, &ctx, select);
        let confirm = GCGPickConfirmReq {
            cur_pick_list: vec![1],
            ..GCGPickConfirmReq::default()
        };

        let ctx = harness.ctx(5);
        let confirmed = confirm_here(&mut harness.world, &ctx, confirm);
        harness.settle();

        assert_eq!(Retcode(selected.retcode), Retcode::GCG_PICK_BACK_NO_GAME);
        assert_eq!(selected.cur_pick_list, [1]);
        assert_eq!(Retcode(confirmed.retcode), Retcode::GCG_PICK_BACK_NO_GAME);
        assert!(harness.sent().is_empty());
        assert!(harness.captured().creates.is_empty());
    }

    fn first_candidate(harness: &mut Harness) -> u32 {
        let detail = harness.sent_of::<GCGPickDetailNotify>();
        detail[0].candidate_pick_list[0]
    }

    #[test]
    fn a_select_answers_its_list_and_a_refused_one_the_round_s_list_as_held() {
        let mut harness = opened();
        let pick = first_candidate(&mut harness);
        let select = |pick_list| GCGPickSelectReq { pick_list, ..GCGPickSelectReq::default() };
        let ctx = harness.ctx(2);

        let chosen = select_here(&mut harness.world, &ctx, select(vec![pick]));
        let oversized = select_here(&mut harness.world, &ctx, select(vec![pick, pick]));

        assert_eq!(Retcode(chosen.retcode), Retcode::SUCC);
        assert_eq!(chosen.cur_pick_list, [pick]);
        assert_eq!(
            Retcode(oversized.retcode),
            Retcode::GCG_PICK_SELECT_PARAM_ERROR
        );
        assert_eq!(oversized.cur_pick_list, [pick]);
    }

    #[test]
    fn a_confirm_answers_success_with_its_list_or_the_refusal() {
        let mut harness = opened();
        let pick = first_candidate(&mut harness);
        let confirm =
            |cur_pick_list| GCGPickConfirmReq { cur_pick_list, ..GCGPickConfirmReq::default() };
        let ctx = harness.ctx(2);

        let empty = confirm_here(&mut harness.world, &ctx, confirm(vec![0]));
        let confirmed = confirm_here(&mut harness.world, &ctx, confirm(vec![pick]));

        assert_eq!(Retcode(empty.retcode), Retcode::GCG_PICK_CONFIRM_ERROR);
        assert_eq!(Retcode(confirmed.retcode), Retcode::SUCC);
        assert_eq!(confirmed.cur_pick_list, [pick]);
    }

    #[test]
    fn a_closed_draft_or_one_opened_in_a_duel_or_a_draft_is_refused() {
        let mut harness = harness_with(vec![rule(13, 1, 0, 6)]);
        let player = harness.player;

        let closed = open(
            &mut harness.world,
            player,
            UID,
            DraftKey::Game(2),
            &every(6),
        );
        assert_eq!(closed.unwrap_err().retcode(), Retcode::FEATURE_CLOSED);
        open(
            &mut harness.world,
            player,
            UID,
            DraftKey::Game(1),
            &every(6),
        )
        .unwrap();
        let again = open(
            &mut harness.world,
            player,
            UID,
            DraftKey::Game(1),
            &every(6),
        );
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
        let in_duel = open(
            &mut harness.world,
            player,
            UID,
            DraftKey::Game(1),
            &every(6),
        );
        assert_eq!(in_duel.unwrap_err().retcode(), Retcode::GCG_ALREADY_IN_DUEL);
        harness.settle();
        assert!(harness.sent_of::<GCGPickDetailNotify>().is_empty());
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

        open(
            &mut harness.world,
            player,
            UID,
            DraftKey::Game(1),
            &every(6),
        )
        .unwrap();

        let detail = harness.sent_of::<GCGPickDetailNotify>();
        assert_eq!(detail[0].player_info_list.len(), 1);
        assert_eq!(detail[0].player_info_list[0].nickname, "Traveler");
    }
}
