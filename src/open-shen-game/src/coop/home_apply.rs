//! Asking an online home owner to let a friend in: official `NEED_CONFIRM` and the owner's answer.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::{
    Component, Entity, Fired, HandlerCtx, Outbox, PlayerCard, PlayerIndex, PlayerUid, Recipient,
    Registrar, Resource, WallClock, World, WorldKind, WorldOwner, send,
};
use open_shen_feature_home::EnterTarget;
use open_shen_feature_match::match_state::MatchState;
use open_shen_player_core::basic;
use open_shen_proto::game::player_apply_enter_home_result_notify::Reason;
use open_shen_proto::game::{
    FriendEnterHomeOption, PlayerApplyEnterHomeNotify, PlayerApplyEnterHomeResultNotify,
    PlayerApplyEnterHomeResultReq, PlayerApplyEnterHomeResultRsp,
};
use open_shen_transport::catalogue::game;
use open_shen_transport::proto::{
    ApplyKind, ApplyOutcome, GamePayload, MpApplyReq, MpApplyResultNotify, MpApplyRsp,
};
use open_shen_transport::{Context, ServerId};
use open_shen_types::{Retcode, Uid, UnixMillis};
use open_shen_world_home::edit::{EditMode, EditState};
use open_shen_world_home::root::home_root;
use open_shen_world_home::visitors::admission;
use tracing::{debug, warn};

use super::admit::AllowedGuests;
use super::apply::{APPLY_TIMEOUT, after, locate, nickname, publish_later, times};
use super::home_entry::{
    Entry, HomeArrivals, answer, home_key, is_friend, remember_return, visitor_refusal,
};
use super::judge::MpRefusal;
use super::{CoopTimes, Target};
use crate::runtime::{RuntimeEnv, WorldCx, WorldHandle, defer};
use crate::save::{LeaveReason, leave_world};
use crate::seam::home_world::owner_facts;

/// Official `home_apply_timer_` on the visitor and `getApplyPlayerAppId` on the owner: 10 s each.
const HOME_APPLY_WINDOW: Duration = Duration::from_secs(10);

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_result);
}

/// On the owner's world: applicants waiting for the owner's answer; official `apply_uid_app_id_map_`.
#[derive(Resource, Debug, Default)]
struct HomeApplies(BTreeMap<Uid, OwnerPending>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OwnerPending {
    reply_game: ServerId,
    since: UnixMillis,
}

impl HomeApplies {
    /// Official `onBeApplied`: a repeat apply replaces the earlier one; run out ones are dropped.
    fn record(&mut self, applicant: Uid, reply_game: ServerId, now: UnixMillis) {
        self.0.retain(|_, pending| pending.answerable(now));
        self.0.insert(
            applicant,
            OwnerPending {
                reply_game,
                since: now,
            },
        );
    }

    /// Official `getApplyPlayerAppId` then `removeApplyPlayer`: gone either way, `None` when late.
    fn take(&mut self, applicant: Uid, now: UnixMillis) -> Option<ServerId> {
        let pending = self.0.remove(&applicant)?;
        pending.answerable(now).then_some(pending.reply_game)
    }
}

impl OwnerPending {
    /// Whole seconds, as official `getNow`: 10 to 11 s after the apply, by its fraction.
    fn answerable(self, now: UnixMillis) -> bool {
        now.as_secs() <= self.since.as_secs() + HOME_APPLY_WINDOW.as_secs()
    }
}

/// On the home: visitors whose owner was asked, with where they asked to arrive.
#[derive(Resource, Debug, Default)]
struct PendingVisits(BTreeMap<Uid, PendingVisit>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PendingVisit {
    target: EnterTarget,
    visitor_game: ServerId,
    until: UnixMillis,
}

impl PendingVisits {
    /// Drops the visits that ran out, else every ignored prompt stays for the world's life.
    fn insert(&mut self, visitor: Uid, visit: PendingVisit, now: UnixMillis) {
        self.0.retain(|_, pending| now < pending.until);
        self.0.insert(visitor, visit);
    }

    fn take(&mut self, visitor: Uid, now: UnixMillis) -> Option<PendingVisit> {
        let visit = self.0.remove(&visitor)?;
        (now < visit.until).then_some(visit)
    }
}

/// On the visitor: official `is_applying_enter_home_`, which its 10 s timer clears.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ApplyingHome {
    pub(super) owner: Uid,
    pub(super) until: UnixMillis,
}

impl ApplyingHome {
    pub(super) fn new(owner: Uid, now: UnixMillis) -> Self {
        Self {
            owner,
            until: now.saturating_add(HOME_APPLY_WINDOW),
        }
    }

    fn awaits(self, owner: Uid, now: UnixMillis) -> bool {
        self.owner == owner && now < self.until
    }
}

/// Beyond official, which sends nothing and leaves the 7.2 visitor on "Pending Approval".
pub(super) fn refuse_when_run_out(world: &mut World, player: Entity) {
    if times(world).refuse_home_apply_run_out {
        after(world, player, HOME_APPLY_WINDOW, 0, run_out);
    }
}

/// An answered wait has no `ApplyingHome` left, and a later apply's own timer answers that one.
fn run_out(world: &mut World, fired: Fired) {
    let player = fired.owner;
    let now = world.resource::<WallClock>().now();
    let applying = world.get::<ApplyingHome>(player).copied();
    let Some(applying) = applying.filter(|applying| now >= applying.until) else {
        return;
    };
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    world.entity_mut(player).remove::<ApplyingHome>();

    // `PLAYER_JUDGE` would toast the owner's nickname, which this game does not know.
    let reason = Reason::SYSTEM_JUDGE;
    let notify = PlayerApplyEnterHomeResultNotify {
        target_uid: applying.owner.0,
        is_agreed: false,
        reason,
        ..PlayerApplyEnterHomeResultNotify::default()
    };
    send(world, Recipient::Player(uid), notify);

    let refusal = MpRefusal {
        retcode: refusal_retcode(reason),
        params: Vec::new(),
    };
    answer(world, uid, applying.owner, Err(refusal));
}

/// What the owner's game makes of an apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OwnerVerdict {
    Ask,
    Agree(Reason),
    Refuse(Reason),
}

/// The owner's side of official `onPlayerApplyEnterHomeNotify`; no PS or audit checks here.
#[derive(Clone, Copy, Debug)]
struct OwnerState {
    home_open: bool,
    friend: bool,
    option: FriendEnterHomeOption,
    in_match: bool,
    editing: bool,
}

fn owner_judges(state: OwnerState) -> OwnerVerdict {
    if !state.home_open {
        return OwnerVerdict::Refuse(Reason::OPEN_STATE_NOT_OPEN);
    }
    if !state.friend {
        return OwnerVerdict::Refuse(Reason::PLAYER_ENTER_OPTION_REFUSE);
    }

    match state.option {
        FriendEnterHomeOption::REFUSE => OwnerVerdict::Refuse(Reason::PLAYER_ENTER_OPTION_REFUSE),
        FriendEnterHomeOption::DIRECT => OwnerVerdict::Agree(Reason::PLAYER_ENTER_OPTION_DIRECT),
        FriendEnterHomeOption::NEED_CONFIRM if state.in_match => {
            OwnerVerdict::Refuse(Reason::HOST_IN_MATCH)
        }
        FriendEnterHomeOption::NEED_CONFIRM if state.editing => {
            OwnerVerdict::Refuse(Reason::HOST_IN_EDIT_MODE)
        }
        FriendEnterHomeOption::NEED_CONFIRM => OwnerVerdict::Ask,
        _ => OwnerVerdict::Refuse(Reason::SYSTEM_JUDGE),
    }
}

/// Official `onPlayerApplyEnterHomeResultNotify`'s answer to a refusal.
fn refusal_retcode(reason: Reason) -> Retcode {
    if reason == Reason::PRIOR_CHECK {
        Retcode::HOME_WAITING_PRIOR_CHECK
    } else {
        Retcode::HOME_APPLY_ENTER_OTHER_HOME_FAIL
    }
}

/// The visitor's card for the owner's prompt, built on the visitor's game.
pub(super) fn apply_notify(world: &World, player: Entity) -> GamePayload {
    let card = world.get::<PlayerCard>(player).map(|card| card.0.clone());
    let notify = PlayerApplyEnterHomeNotify {
        src_player_info: card,
        ..PlayerApplyEnterHomeNotify::default()
    };
    GamePayload::from_packet(&notify.into())
}

/// A visitor the home's option says to ask the owner about.
pub(super) struct HomeAsk {
    pub(super) uid: Uid,
    pub(super) owner: Uid,
    pub(super) target: EnterTarget,
    pub(super) visitor_game: Option<ServerId>,
    pub(super) notify: Option<GamePayload>,
}

/// On the home's game: the owner's game asked; `Asked` while the owner decides.
pub(super) async fn ask_owner(
    env: &RuntimeEnv,
    home: &WorldHandle,
    ask: HomeAsk,
) -> Result<Entry, Retcode> {
    let HomeAsk {
        uid,
        owner,
        target,
        visitor_game,
        notify,
    } = ask;
    let (Some(notify), Some(visitor_game)) = (notify, visitor_game) else {
        debug!("{uid} asked for the home of {owner} without a card or a game, refused");
        return Err(Retcode::FAIL);
    };
    let expect = home.run(move |cx| expect_answer(cx.world, uid, target, visitor_game));
    expect.await.map_err(|_| Retcode::FAIL)?;

    let rsp = request_owner(env, uid, owner, notify).await;
    match rsp.map(|rsp| (rsp.outcome, rsp.reason)) {
        Ok((ApplyOutcome::QUEUED, _)) => Ok(Entry::Asked),
        Ok((ApplyOutcome::ACCEPTED, _)) => {
            let allowed = home.run(move |cx| allow_answered(cx.world, uid));
            allowed
                .await
                .unwrap_or(Err(Retcode::FAIL))
                .map(|()| Entry::Allowed)
        }
        refused => {
            let forget = home.run(move |cx| forget_answer(cx.world, uid));
            if let Err(error) = forget.await {
                debug!("pending visit of {uid} not dropped: {error}");
            }
            match refused {
                Ok((_, reason)) => Err(refusal_retcode(reason_of(reason))),
                Err(retcode) => Err(retcode),
            }
        }
    }
}

/// `mp.apply` to the owner's game; an owner no game holds is offline.
async fn request_owner(
    env: &RuntimeEnv,
    uid: Uid,
    owner: Uid,
    notify: GamePayload,
) -> Result<MpApplyRsp, Retcode> {
    let context = Context::for_player(uid);
    let game = locate(env, owner, &context)
        .await
        .ok_or(Retcode::HOME_OWNER_OFFLINE)?;
    let req = MpApplyReq {
        kind: ApplyKind::HOME,
        applicant_uid: uid.0,
        target_uid: owner.0,
        reply_game_id: env.broker.identity().id.get(),
        notify: Some(notify),
        ..MpApplyReq::default()
    };
    let route = env.broker.route_to(&game::MP_APPLY, game);
    let asked = env
        .broker
        .request_with_timeout(&route, &req, &context, APPLY_TIMEOUT)
        .await;
    asked.map_err(|error| {
        warn!("home apply of {uid} to {owner} on game {game:?} failed: {error}");
        Retcode::FAIL
    })
}

/// A dropped home lets nobody in, so a visitor reaching it before the stop falls back home.
pub(super) fn turn_away_visitors(world: &mut World) {
    world.remove_resource::<AllowedGuests>();
    world.remove_resource::<HomeArrivals>();
    world.remove_resource::<PendingVisits>();
}

fn expect_answer(world: &mut World, uid: Uid, target: EnterTarget, visitor_game: ServerId) {
    let now = world.resource::<WallClock>().now();
    let ttl = world
        .get_resource::<CoopTimes>()
        .copied()
        .unwrap_or_default();
    let visit = PendingVisit {
        target,
        visitor_game,
        until: now.saturating_add(ttl.apply_ttl),
    };
    world
        .get_resource_or_init::<PendingVisits>()
        .insert(uid, visit, now);
}

fn forget_answer(world: &mut World, uid: Uid) {
    world.get_resource_or_init::<PendingVisits>().0.remove(&uid);
}

/// An agreed visitor passes official `canTryEnter` again, then takes its allowance.
fn allow_answered(world: &mut World, uid: Uid) -> Result<(), Retcode> {
    let now = world.resource::<WallClock>().now();
    let visit = world
        .get_resource_or_init::<PendingVisits>()
        .take(uid, now)
        .ok_or(Retcode::FAIL)?;
    let allowed = world.get_resource_or_init::<AllowedGuests>().uids(now);
    admission(world, uid, &allowed)?;

    let until = now.saturating_add(times(world).enter_ttl);
    world.resource_mut::<AllowedGuests>().allow(uid, until);
    world
        .get_resource_or_init::<HomeArrivals>()
        .0
        .insert(uid, visit.target);
    Ok(())
}

/// On the owner's game: the owner's world judges, or the owner is asked.
pub(super) async fn serve(env: &RuntimeEnv, req: MpApplyReq) -> MpApplyRsp {
    let owner = Uid(req.target_uid);
    let reply_game = ServerId::new(req.reply_game_id);
    let world = env.login.locator.world_of(owner);
    let (Some(world), Some(reply_game)) = (world, reply_game) else {
        return refused(Reason::SYSTEM_JUDGE, String::new());
    };
    let judged = world.run(move |cx| judge_apply(cx.world, req, reply_game));
    judged.await.unwrap_or_else(|error| {
        debug!("home apply to {owner} not judged: {error}");
        refused(Reason::SYSTEM_JUDGE, String::new())
    })
}

fn judge_apply(world: &mut World, req: MpApplyReq, reply_game: ServerId) -> MpApplyRsp {
    let (owner, applicant) = (Uid(req.target_uid), Uid(req.applicant_uid));
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return refused(Reason::SYSTEM_JUDGE, String::new());
    };
    let name = nickname(world, player);

    match owner_judges(owner_state(world, player, applicant)) {
        OwnerVerdict::Refuse(reason) => refused(reason, name),
        OwnerVerdict::Agree(reason) => MpApplyRsp {
            retcode: Retcode::SUCC.0,
            outcome: ApplyOutcome::ACCEPTED,
            reason: reason_code(reason),
            target_nickname: name,
            ..MpApplyRsp::default()
        },
        OwnerVerdict::Ask => {
            let Some(notify) = req
                .notify
                .as_ref()
                .and_then(|notify| notify.to_packet().ok())
            else {
                return refused(Reason::SYSTEM_JUDGE, name);
            };
            let now = world.resource::<WallClock>().now();
            world
                .get_resource_or_init::<HomeApplies>()
                .record(applicant, reply_game, now);
            world
                .resource_mut::<Outbox>()
                .send_packet(Recipient::Player(owner), notify);
            MpApplyRsp {
                retcode: Retcode::SUCC.0,
                outcome: ApplyOutcome::QUEUED,
                target_nickname: name,
                ..MpApplyRsp::default()
            }
        }
    }
}

fn owner_state(world: &World, player: Entity, applicant: Uid) -> OwnerState {
    let option = owner_facts(world, player).enter_option;
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    let world_owner = world.resource::<WorldOwner>();
    let at_home = world_owner.kind == WorldKind::Home && Some(world_owner.uid) == uid;
    let editing = at_home
        && home_root(world)
            .and_then(|root| world.get::<EditState>(root))
            .is_some_and(|state| state.mode != EditMode::Normal);
    OwnerState {
        home_open: basic::is_open(world, player, open_shen_feature_home::OPEN_STATE),
        friend: is_friend(world, player, applicant),
        option: FriendEnterHomeOption(option as i32),
        in_match: world
            .get::<MatchState>(player)
            .is_some_and(|state| !state.is_idle()),
        editing,
    }
}

/// `PlayerApplyEnterHomeResultReq`: official `judgeApplyEnterHome` with the owner's answer.
fn on_result(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerApplyEnterHomeResultReq,
) -> PlayerApplyEnterHomeResultRsp {
    let applicant = Uid(req.apply_uid);
    let now = world.resource::<WallClock>().now();
    let pending = world
        .get_resource_or_init::<HomeApplies>()
        .take(applicant, now);
    let rsp = |retcode: Retcode| PlayerApplyEnterHomeResultRsp {
        retcode: retcode.0,
        apply_uid: req.apply_uid,
        is_agreed: req.is_agreed,
        ..PlayerApplyEnterHomeResultRsp::default()
    };
    let Some(reply_game) = pending else {
        return rsp(Retcode::FAIL);
    };

    let result = MpApplyResultNotify {
        kind: ApplyKind::HOME,
        applicant_uid: applicant.0,
        target_uid: ctx.uid.0,
        agreed: req.is_agreed,
        reason: reason_code(Reason::PLAYER_JUDGE),
        target_nickname: nickname(world, ctx.player),
        ..MpApplyResultNotify::default()
    };
    publish_later(world, reply_game, result);
    rsp(Retcode::SUCC)
}

/// A home result: to the home asked for when it waits here, else to the visitor.
pub(super) async fn deliver(env: &RuntimeEnv, result: MpApplyResultNotify) {
    let owner = Uid(result.target_uid);
    if let Some(home) = env.directory.get(home_key(owner)) {
        let answered = result.clone();
        let taken = home.run(move |cx| home_answered(cx.world, answered)).await;
        if let Ok(Some((visitor_game, result))) = taken {
            return forward(env, visitor_game, result).await;
        }
    }
    visitor_answered(env, result).await;
}

/// The home's half: an agreed visitor that still fits is allowed in, else the answer is a no.
fn home_answered(
    world: &mut World,
    mut result: MpApplyResultNotify,
) -> Option<(ServerId, MpApplyResultNotify)> {
    let uid = Uid(result.applicant_uid);
    let visit = world
        .get_resource::<PendingVisits>()?
        .0
        .get(&uid)
        .copied()?;
    if !result.agreed {
        forget_answer(world, uid);
    } else if let Err(retcode) = allow_answered(world, uid) {
        debug!("{uid}, agreed in, no longer fits the home ({retcode:?})");
        result.agreed = false;
        result.reason = reason_code(Reason::SYSTEM_JUDGE);
    }

    Some((visit.visitor_game, result))
}

async fn forward(env: &RuntimeEnv, game: ServerId, result: MpApplyResultNotify) {
    if game == env.broker.identity().id {
        return visitor_answered(env, result).await;
    }

    let route = env.broker.topic_to(&game::MP_APPLY_RESULT, game);
    let context = Context::for_player(Uid(result.applicant_uid));
    if let Err(error) = env.broker.publish(&route, &result, &context).await {
        warn!(
            "home apply result for {} not published: {error}",
            result.applicant_uid
        );
    }
}

async fn visitor_answered(env: &RuntimeEnv, result: MpApplyResultNotify) {
    let visitor = Uid(result.applicant_uid);
    let Some(world) = env.login.locator.world_of(visitor) else {
        return debug!("home apply result for {visitor}, who is gone, dropped");
    };
    if let Err(error) = world.run(move |cx| visitor_result(cx, result)).await {
        debug!("home apply result for {visitor} not delivered: {error}");
    }
}

/// Official `onPlayerApplyEnterHomeResultNotify`: the notify, then the move or the refusal.
fn visitor_result(cx: &mut WorldCx<'_>, result: MpApplyResultNotify) {
    let (uid, owner) = (Uid(result.applicant_uid), Uid(result.target_uid));
    let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let now = cx.world.resource::<WallClock>().now();
    let applying = cx.world.get::<ApplyingHome>(player).copied();
    if !applying.is_some_and(|applying| applying.awaits(owner, now)) {
        return debug!("home apply result for {uid} after its window, dropped");
    }
    cx.world.entity_mut(player).remove::<ApplyingHome>();

    let reason = reason_of(result.reason);
    let notify = PlayerApplyEnterHomeResultNotify {
        target_uid: owner.0,
        target_nickname: result.target_nickname,
        is_agreed: result.agreed,
        reason,
        ..PlayerApplyEnterHomeResultNotify::default()
    };
    send(cx.world, Recipient::Player(uid), notify);

    let outcome = if result.agreed {
        visitor_refusal(cx.world, player, owner)
    } else {
        Err(MpRefusal {
            retcode: refusal_retcode(reason),
            params: Vec::new(),
        })
    };
    let allowed = outcome.is_ok();
    if allowed {
        remember_return(cx.world, player);
    }
    answer(cx.world, uid, owner, outcome);
    if allowed {
        let home = LeaveReason::Transfer(Target::Home(owner));
        defer(cx.world, move |cx| leave_world(cx, uid, home));
    }
}

fn refused(reason: Reason, target_nickname: String) -> MpApplyRsp {
    MpApplyRsp {
        retcode: Retcode::SUCC.0,
        outcome: ApplyOutcome::REFUSED,
        reason: reason_code(reason),
        target_nickname,
        ..MpApplyRsp::default()
    }
}

fn reason_code(reason: Reason) -> u32 {
    u32::try_from(reason.0).unwrap_or_default()
}

fn reason_of(code: u32) -> Reason {
    Reason(i32::try_from(code).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    const APPLICANT: Uid = Uid(20);
    const OWNER: Uid = Uid(10);
    const NOW: UnixMillis = UnixMillis(1_000_000);

    fn game(id: u32) -> ServerId {
        ServerId::new(id).unwrap()
    }

    fn later(secs: u64) -> UnixMillis {
        NOW.saturating_add(Duration::from_secs(secs))
    }

    fn open_owner() -> OwnerState {
        OwnerState {
            home_open: true,
            friend: true,
            option: FriendEnterHomeOption::NEED_CONFIRM,
            in_match: false,
            editing: false,
        }
    }

    #[test]
    fn the_owners_answer_counts_for_ten_seconds_and_only_once() {
        let mut applies = HomeApplies::default();
        applies.record(APPLICANT, game(3), NOW);

        let first = applies.take(APPLICANT, later(10));
        let second = applies.take(APPLICANT, later(10));

        assert_eq!(first, Some(game(3)));
        assert_eq!(second, None);
    }

    #[test]
    fn an_answer_past_ten_seconds_finds_no_apply_and_drops_it() {
        let mut applies = HomeApplies::default();
        applies.record(APPLICANT, game(3), NOW);

        let late = applies.take(APPLICANT, later(11));

        assert_eq!(late, None);
        assert!(applies.0.is_empty());
    }

    #[test]
    fn an_answer_in_the_eleventh_whole_second_still_counts() {
        let asked = NOW.saturating_add(Duration::from_millis(486));
        let mut applies = HomeApplies::default();
        applies.record(APPLICANT, game(3), asked);

        let answer = applies.take(
            APPLICANT,
            asked.saturating_add(Duration::from_millis(10_115)),
        );

        assert_eq!(answer, Some(game(3)));
    }

    #[test]
    fn an_answer_in_the_twelfth_whole_second_finds_no_apply() {
        let asked = NOW.saturating_add(Duration::from_millis(999));
        let mut applies = HomeApplies::default();
        applies.record(APPLICANT, game(3), asked);
        applies.record(OWNER, game(4), asked);

        let inside = applies.take(
            APPLICANT,
            later(10).saturating_add(Duration::from_millis(999)),
        );
        let late = applies.take(OWNER, later(11));

        assert_eq!(inside, Some(game(3)));
        assert_eq!(late, None);
    }

    #[test]
    fn a_repeat_apply_replaces_the_earlier_one() {
        let mut applies = HomeApplies::default();
        applies.record(APPLICANT, game(3), NOW);
        applies.record(APPLICANT, game(4), later(8));

        assert_eq!(applies.take(APPLICANT, later(15)), Some(game(4)));
    }

    #[test]
    fn a_new_apply_drops_the_applies_that_ran_out() {
        let mut applies = HomeApplies::default();
        applies.record(APPLICANT, game(3), NOW);

        applies.record(OWNER, game(4), later(11));

        assert_eq!(applies.0.keys().copied().collect::<Vec<_>>(), [OWNER]);
    }

    #[test]
    fn a_new_pending_visit_drops_the_visits_that_ran_out() {
        let visit = |until| PendingVisit {
            target: EnterTarget::MainHouse,
            visitor_game: game(2),
            until,
        };
        let mut visits = PendingVisits::default();
        visits.insert(APPLICANT, visit(later(15)), NOW);

        visits.insert(OWNER, visit(later(30)), later(15));

        assert_eq!(visits.0.keys().copied().collect::<Vec<_>>(), [OWNER]);
    }

    #[test]
    fn a_pending_visit_is_taken_once_and_not_after_it_runs_out() {
        let visit = PendingVisit {
            target: EnterTarget::MainHouse,
            visitor_game: game(2),
            until: later(15),
        };
        let mut visits = PendingVisits::default();
        visits.0.insert(APPLICANT, visit);
        visits.0.insert(OWNER, visit);

        let taken = visits.take(APPLICANT, later(14));
        let again = visits.take(APPLICANT, later(14));
        let expired = visits.take(OWNER, later(15));

        assert_eq!(taken, Some(visit));
        assert_eq!(again, None);
        assert_eq!(expired, None);
        assert!(visits.0.is_empty());
    }

    #[test]
    fn the_visitor_awaits_only_its_owners_answer_inside_ten_seconds() {
        let applying = ApplyingHome::new(OWNER, NOW);

        assert!(applying.awaits(OWNER, later(9)));
        assert!(!applying.awaits(OWNER, later(10)));
        assert!(!applying.awaits(APPLICANT, later(1)));
    }

    #[test]
    fn an_owner_who_must_confirm_is_asked() {
        assert_eq!(owner_judges(open_owner()), OwnerVerdict::Ask);
    }

    #[test]
    fn the_owners_checks_refuse_in_official_order() {
        let closed = OwnerState {
            home_open: false,
            friend: false,
            ..open_owner()
        };
        let stranger = OwnerState {
            friend: false,
            option: FriendEnterHomeOption::DIRECT,
            ..open_owner()
        };
        let refusing = OwnerState {
            option: FriendEnterHomeOption::REFUSE,
            in_match: true,
            ..open_owner()
        };
        let matching = OwnerState {
            in_match: true,
            editing: true,
            ..open_owner()
        };
        let editing = OwnerState {
            editing: true,
            ..open_owner()
        };

        let refuse = OwnerVerdict::Refuse;
        assert_eq!(owner_judges(closed), refuse(Reason::OPEN_STATE_NOT_OPEN));
        assert_eq!(
            owner_judges(stranger),
            refuse(Reason::PLAYER_ENTER_OPTION_REFUSE)
        );
        assert_eq!(
            owner_judges(refusing),
            refuse(Reason::PLAYER_ENTER_OPTION_REFUSE)
        );
        assert_eq!(owner_judges(matching), refuse(Reason::HOST_IN_MATCH));
        assert_eq!(owner_judges(editing), refuse(Reason::HOST_IN_EDIT_MODE));
    }

    #[test]
    fn a_direct_owner_agrees_even_in_a_match() {
        let direct = OwnerState {
            option: FriendEnterHomeOption::DIRECT,
            in_match: true,
            editing: true,
            ..open_owner()
        };

        let verdict = owner_judges(direct);

        assert_eq!(
            verdict,
            OwnerVerdict::Agree(Reason::PLAYER_ENTER_OPTION_DIRECT)
        );
    }

    #[test]
    fn only_a_prior_check_refusal_answers_waiting_prior_check() {
        assert_eq!(
            refusal_retcode(Reason::PRIOR_CHECK),
            Retcode::HOME_WAITING_PRIOR_CHECK
        );
        for reason in [
            Reason::PLAYER_JUDGE,
            Reason::HOST_IN_EDIT_MODE,
            Reason::SYSTEM_JUDGE,
        ] {
            assert_eq!(
                refusal_retcode(reason),
                Retcode::HOME_APPLY_ENTER_OTHER_HOME_FAIL
            );
        }
    }
}
