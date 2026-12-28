use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use open_shen_gcg_engine::ai::{AiTrees, PhaseKind, decide};
use open_shen_gcg_engine::{
    ActionKind, CardCatalog, CardGuid, CardId, CardSnapshot, Controller, DeckId, DieFace, Duel,
    DuelSetup, DuelTime, EndReason, GmChange, Msg, OpError, Operation, Outcome, Pack, SetupError,
};
use open_shen_proto::Packet;
use open_shen_proto::game::{
    GCGAskDuelRsp, GCGChallengeUpdateNotify, GCGDuel, GCGGameBusinessType, GCGHeartBeatNotify,
    GCGOperation,
};
use open_shen_transport::ServerId;
use open_shen_transport::proto::{
    GcgDuelStats, GcgGmHp, GcgGmHpLookup, GcgOperationAnswer, GcgSettle, gcg_gm_req,
};
use open_shen_types::{Retcode, Uid};
use tracing::debug;

use super::think::{ThinkTimes, Wait};
use super::wire::{self, RoomMeta};

/// `GCGGameBriefData.game_uid`.
///
/// A partition hands out only ids congruent to its own number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct DuelId(pub(crate) NonZeroU32);

/// Random per room, so a client still holding an older room's brief is told apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VerifyCode(pub(crate) u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Seat {
    Player {
        uid: Uid,
        game: ServerId,
        link: Link,
    },
    /// An NPC deck, played by its `DeckAi` tree, else the built-in `default`.
    Ai { deck: DeckId },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Link {
    Loading,
    Ready,
    Disconnected { since: Instant },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RoomTimes {
    /// The rule's `initTimeOut`. None waits for the clients forever.
    pub(crate) init: Option<Duration>,
    /// The rule's `disconnectTimeOut`, else `gcg.reconnect_window_ms`.
    pub(crate) disconnect: Duration,
    pub(crate) ai_think: ThinkTimes,
    pub(crate) heartbeat: Duration,
    pub(crate) linger: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum RoomState {
    WaitingInit { deadline: Option<Instant> },
    Running,
    Finished { linger_until: Instant },
}

/// Packets for one viewer, in client order. `answer` follows them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Delivery {
    pub(crate) uid: Uid,
    pub(crate) game: ServerId,
    pub(crate) packets: Vec<Packet>,
    pub(crate) answer: Option<GcgOperationAnswer>,
}

/// One player seat's result, for the `GcgSettle` offline op.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Settle {
    pub(crate) uid: Uid,
    pub(crate) settle: GcgSettle,
}

/// Everything a room is created or restored from.
#[derive(Clone, Debug)]
pub(crate) struct NewRoom {
    pub(crate) id: DuelId,
    pub(crate) verify: VerifyCode,
    pub(crate) meta: RoomMeta,
    pub(crate) custom_params: Vec<u32>,
    pub(crate) setup: DuelSetup,
    pub(crate) seats: [Seat; 2],
    pub(crate) seed: u64,
    pub(crate) times: RoomTimes,
}

/// One hosted duel: its seats, per-viewer sequence numbers, timers and the operation log.
#[derive(Debug)]
pub(crate) struct Room {
    pub(crate) id: DuelId,
    pub(crate) verify: VerifyCode,
    pub(crate) meta: RoomMeta,
    pub(crate) custom_params: Vec<u32>,
    pub(crate) setup: DuelSetup,
    pub(crate) seed: u64,
    pub(crate) rules_fingerprint: u64,
    duel: Duel,
    /// Every applied operation in order: player operations, timeout defaults and AI moves.
    pub(crate) ops: Vec<(Controller, Operation)>,
    /// Every pack since the start, unrendered.
    history: Vec<Pack>,
    /// Each viewer's cards once the duel started.
    start_cards: [Vec<CardSnapshot>; 2],
    pub(crate) seats: [Seat; 2],
    pub(crate) server_seq: [u32; 2],
    created: Instant,
    times: RoomTimes,
    ai_due: Option<Instant>,
    /// The round of the AI's last Action wait.
    ai_action_round: Option<u32>,
    next_heartbeat: Instant,
    state: RoomState,
    settled: bool,
    /// The round the seats' challenges were last updated to. Round 1 sends none.
    challenge_round: u32,
}

impl Room {
    pub(crate) fn create(
        new: NewRoom,
        catalog: &CardCatalog,
        now: Instant,
    ) -> Result<Self, SetupError> {
        let duel = Duel::new(catalog, new.setup.clone(), new.seed)?;
        let challenge_round = duel.round();
        let deadline = new.times.init.map(|wait| now + wait);

        Ok(Self {
            id: new.id,
            verify: new.verify,
            meta: new.meta,
            custom_params: new.custom_params,
            setup: new.setup,
            seed: new.seed,
            rules_fingerprint: catalog.fingerprint(),
            duel,
            ops: Vec::new(),
            history: Vec::new(),
            start_cards: Default::default(),
            seats: new.seats,
            server_seq: [0; 2],
            created: now,
            times: new.times,
            ai_due: None,
            ai_action_round: None,
            next_heartbeat: now + new.times.heartbeat,
            state: RoomState::WaitingInit { deadline },
            settled: false,
            challenge_round,
        })
    }

    /// A room rebuilt from its log: running, every player away from `now`, timers from `now`.
    pub(crate) fn replayed(
        new: NewRoom,
        ops: Vec<(Controller, Operation)>,
        server_seq: [u32; 2],
        catalog: &CardCatalog,
        now: Instant,
    ) -> Result<Self, ReplayError> {
        let mut room = Self::create(new, catalog, now)?;
        room.history = room.duel.start(catalog, DuelTime(0));
        room.record_start_cards();

        for (index, (who, op)) in ops.iter().enumerate() {
            match room.duel.apply(catalog, *who, op.clone(), DuelTime(0)) {
                Ok(packs) => room.history.extend(packs),
                Err(error) => return Err(ReplayError::Refused { index, error }),
            }
        }

        room.ops = ops;
        room.server_seq = server_seq;
        room.challenge_round = room.duel.round();
        room.state = RoomState::Running;

        for seat in &mut room.seats {
            if let Seat::Player { link, .. } = seat {
                *link = Link::Disconnected { since: now };
            }
        }

        room.finish_if_over(now);

        Ok(room)
    }

    pub(crate) fn outcome(&self) -> Option<&Outcome> {
        self.duel.outcome()
    }

    /// Finished and past its linger: the service drops it and its snapshot.
    pub(crate) fn expired(&self, now: Instant) -> bool {
        matches!(self.state, RoomState::Finished { linger_until } if linger_until <= now)
    }

    pub(crate) fn players(&self) -> impl Iterator<Item = Uid> + '_ {
        self.seats.iter().filter_map(|seat| match seat {
            Seat::Player { uid, .. } => Some(*uid),
            Seat::Ai { .. } => None,
        })
    }

    pub(crate) fn controller_of(&self, uid: Uid) -> Option<Controller> {
        Controller::ALL.into_iter().find(|controller| {
            matches!(self.seats[controller.index()], Seat::Player { uid: seated, .. } if seated == uid)
        })
    }

    /// Marks the seat ready.
    ///
    /// `Duel::start` once every player seat is, unless an ask started it.
    pub(crate) fn init_finished(
        &mut self,
        uid: Uid,
        catalog: &CardCatalog,
        now: Instant,
    ) -> Vec<Delivery> {
        let Some(controller) = self.controller_of(uid) else {
            debug!("init from {uid}, who is not seated in duel {:?}", self.id);
            return Vec::new();
        };

        if let Seat::Player { link, .. } = &mut self.seats[controller.index()] {
            *link = Link::Ready;
        }

        let loading = self
            .seats
            .iter()
            .any(|seat| matches!(seat, Seat::Player { link, .. } if *link != Link::Ready));
        if loading {
            return Vec::new();
        }

        self.start(catalog, now)
    }

    /// The 7.2 client leaves `START` while loading only through an asked snapshot.
    pub(crate) fn start_on_ask(
        &mut self,
        uid: Uid,
        catalog: &CardCatalog,
        now: Instant,
    ) -> Vec<Delivery> {
        if self.controller_of(uid).is_none() {
            return Vec::new();
        }

        // The asker's snapshot holds the start; a second copy stops its client on the VS page.
        let mut deliveries = self.start(catalog, now);
        deliveries.retain(|delivery| delivery.uid != uid);
        deliveries
    }

    fn start(&mut self, catalog: &CardCatalog, now: Instant) -> Vec<Delivery> {
        if !matches!(self.state, RoomState::WaitingInit { .. }) {
            return Vec::new();
        }

        self.state = RoomState::Running;
        let packs = self.duel.start(catalog, self.duel_time(now));
        self.record_start_cards();
        self.arm_ai(now);

        let deliveries = self.broadcast(&packs, catalog);
        self.finish_if_over(now);

        deliveries
    }

    /// Every pack it caused for each viewer, then the operator's `GCGOperationRsp` answer.
    pub(crate) fn operate(
        &mut self,
        uid: Uid,
        op_seq: u32,
        op: &GCGOperation,
        catalog: &CardCatalog,
        now: Instant,
    ) -> Vec<Delivery> {
        let Some(who) = self.controller_of(uid) else {
            debug!(
                "operation from {uid}, who is not seated in duel {:?}",
                self.id
            );
            return Vec::new();
        };

        if self.state != RoomState::Running {
            return self.answer_only(who, op_seq, Retcode::GCG_GAME_NOT_RUNNING);
        }

        let operation = match wire::operation_from(op) {
            Ok(operation) => operation,
            Err(error) => {
                debug!("operation from {uid} refused: {error}");
                return self.answer_only(who, op_seq, Retcode::GCG_OPERATION_PARAM_ERROR);
            }
        };

        let (operation, packs) = match self.apply_wire(who, operation, catalog, now) {
            Ok(applied) => applied,
            Err(error) => {
                debug!("operation from {uid} refused: {error}");
                return self.answer_only(who, op_seq, op_retcode(&error));
            }
        };

        self.ops.push((who, operation));
        self.arm_ai(now);

        let mut deliveries = self.broadcast(&packs, catalog);
        self.add_answer(&mut deliveries, who, uid, op_seq);
        self.finish_if_over(now);

        deliveries
    }

    /// Applies the client's operation, returning it with dice by position and the packs it caused.
    fn apply_wire(
        &mut self,
        who: Controller,
        operation: Operation,
        catalog: &CardCatalog,
        now: Instant,
    ) -> Result<(Operation, Vec<Pack>), OpError> {
        // The client names dice by the slot each kept through costs; the engine by position.
        let dice = &self.duel.field(who).dice;
        operation
            .map_dice(|slots| dice.positions(slots))
            .and_then(|operation| {
                let packs =
                    self.duel
                        .apply(catalog, who, operation.clone(), self.duel_time(now))?;
                Ok((operation, packs))
            })
    }

    /// Puts the operator's `GCGOperationRsp` answer on its own delivery, or sends one alone.
    fn add_answer(&self, deliveries: &mut Vec<Delivery>, who: Controller, uid: Uid, op_seq: u32) {
        let answer = GcgOperationAnswer { op_seq, ..GcgOperationAnswer::default() };
        match deliveries.iter_mut().find(|delivery| delivery.uid == uid) {
            Some(own) => own.answer = Some(answer),
            None => deliveries.extend(self.answer_only(who, op_seq, Retcode::SUCC)),
        }
    }

    /// The console's change on `uid`'s side, logged and pushed as an operation's packs are.
    pub(crate) fn gm(
        &mut self,
        uid: Uid,
        change: &gcg_gm_req::Change,
        catalog: &CardCatalog,
        now: Instant,
    ) -> Result<Vec<Delivery>, Retcode> {
        let who = self
            .controller_of(uid)
            .ok_or(Retcode::GCG_BACK_DUEL_NO_GAME)?;
        if self.state != RoomState::Running {
            return Err(Retcode::GCG_GAME_NOT_RUNNING);
        }

        let change = self
            .gm_change(who, change)
            .ok_or(Retcode::GCG_OPERATION_PARAM_ERROR)?;

        let op = Operation::Gm(change);
        let packs = self
            .duel
            .apply(catalog, who, op.clone(), self.duel_time(now))
            .map_err(|error| op_retcode(&error))?;

        self.ops.push((who, op));
        self.arm_ai(now);
        let deliveries = self.broadcast(&packs, catalog);
        self.finish_if_over(now);

        Ok(deliveries)
    }

    fn gm_change(&self, who: Controller, change: &gcg_gm_req::Change) -> Option<GmChange> {
        let change = match change {
            gcg_gm_req::Change::Hp(hp) => {
                GmChange::SetHp { character: self.hp_character(who, hp)?, hp: hp.hp }
            }
            gcg_gm_req::Change::Dice(dice) => GmChange::SetDice {
                faces: dice
                    .faces
                    .iter()
                    .map(|face| DieFace::from_wire(*face))
                    .collect::<Option<_>>()?,
            },
            gcg_gm_req::Change::Hand(hand) => GmChange::AddHand { card: CardId(hand.card_id) },
        };

        Some(change)
    }

    fn hp_character(&self, who: Controller, hp: &GcgGmHp) -> Option<CardGuid> {
        let by_guid = || CardGuid::new(hp.card).and_then(|guid| self.duel.character_by_guid(guid));
        let id = CardId(hp.card);

        match hp.lookup {
            GcgGmHpLookup::GUID => by_guid(),
            GcgGmHpLookup::ID => self.duel.character_by_id(who, id),
            GcgGmHpLookup::OPPONENT_ID => self.duel.character_on(who.other(), id),
            GcgGmHpLookup::GUID_OR_ID => by_guid().or_else(|| self.duel.character_by_id(who, id)),
            _ => None,
        }
    }

    /// The board as `uid` sees it, after every pack already pushed.
    pub(crate) fn ask(&self, uid: Uid, catalog: &CardCatalog) -> Option<GCGAskDuelRsp> {
        let viewer = self.controller_of(uid)?;
        let server_seq = self.server_seq[viewer.index()];
        let allowed = self.allowed();
        let mut duel = wire::duel_snapshot(
            &self.duel, catalog, viewer, &self.meta, server_seq, &allowed,
        );

        let loading = matches!(
            self.seats[viewer.index()],
            Seat::Player { link: Link::Loading, .. }
        );
        if !loading {
            self.fill_history(&mut duel, viewer, catalog);
        }

        Some(GCGAskDuelRsp { duel: Some(duel), ..GCGAskDuelRsp::default() })
    }

    /// The history a seat past loading is shown.
    ///
    /// A loading seat has been sent nothing yet.
    fn fill_history(&self, duel: &mut GCGDuel, viewer: Controller, catalog: &CardCatalog) {
        duel.history_msg_pack_list = self
            .history
            .iter()
            .map(|pack| {
                let rendered = self.render(pack, viewer);
                wire::message_pack(&rendered, catalog, self.meta.epoch_ms)
            })
            .collect();
        duel.history_card_list = self.start_cards[viewer.index()]
            .iter()
            .map(|card| wire::shown_card(card, catalog))
            .collect();
    }

    fn record_start_cards(&mut self) {
        self.start_cards = Controller::ALL.map(|viewer| self.duel.view(viewer).cards);
    }

    /// Each seat is allowed until it is ready, the AI at once. Then the waits.
    fn allowed(&self) -> Vec<Controller> {
        let starting = matches!(self.state, RoomState::WaitingInit { .. });
        Controller::ALL
            .into_iter()
            .filter(|controller| match &self.seats[controller.index()] {
                Seat::Player { link, .. } if starting => *link != Link::Ready,
                Seat::Ai { .. } if starting => false,
                _ => self.duel.awaiting().waits_for(*controller),
            })
            .collect()
    }

    /// A reconnect, maybe through another game server.
    ///
    /// False for a uid not seated here.
    pub(crate) fn back(&mut self, uid: Uid, game: ServerId) -> bool {
        let Some(controller) = self.controller_of(uid) else {
            return false;
        };

        if let Seat::Player { game: seated, link, .. } = &mut self.seats[controller.index()] {
            *seated = game;
            // Before the start the client loads the table again; its own ask carries the start.
            *link = match self.state {
                RoomState::WaitingInit { .. } => Link::Loading,
                _ => Link::Ready,
            };
        }

        true
    }

    /// An init or operation from a seat away since a restart is that player back.
    pub(crate) fn rejoin(&mut self, uid: Uid, game: Option<ServerId>) {
        let Some(controller) = self.controller_of(uid) else {
            return;
        };

        if let Seat::Player { game: seated, link, .. } = &mut self.seats[controller.index()] {
            if let Some(game) = game {
                *seated = game;
            }
            if matches!(link, Link::Disconnected { .. }) {
                *link = Link::Ready;
            }
        }
    }

    pub(crate) fn give_up(
        &mut self,
        uid: Uid,
        catalog: &CardCatalog,
        now: Instant,
    ) -> Vec<Delivery> {
        let Some(loser) = self.controller_of(uid) else {
            return Vec::new();
        };

        self.end(Some(loser.other()), EndReason::GiveUp, catalog, now)
    }

    pub(crate) fn disconnected(&mut self, uid: Uid, now: Instant) {
        let Some(controller) = self.controller_of(uid) else {
            return;
        };

        if let Seat::Player { link, .. } = &mut self.seats[controller.index()]
            && !matches!(link, Link::Disconnected { .. })
        {
            *link = Link::Disconnected { since: now };
        }
    }

    /// Init and disconnect timeouts, timer defaults, the AI seat's move and heartbeats.
    pub(crate) fn tick(
        &mut self,
        catalog: &CardCatalog,
        trees: &AiTrees,
        now: Instant,
    ) -> Vec<Delivery> {
        match self.state {
            RoomState::WaitingInit { deadline: Some(deadline) } if deadline <= now => {
                return self.end(None, EndReason::InitTimeout, catalog, now);
            }
            RoomState::Finished { .. } => return Vec::new(),
            _ => {}
        }

        if let Some(loser) = self.gone_too_long(now) {
            let winner = loser.map(Controller::other);
            return self.end(winner, EndReason::Disconnected, catalog, now);
        }

        if self.state != RoomState::Running {
            return Vec::new();
        }

        let mut deliveries = Vec::new();
        for (who, op, packs) in self.duel.tick(catalog, self.duel_time(now)) {
            self.ops.push((who, op));
            deliveries.extend(self.broadcast(&packs, catalog));
        }

        deliveries.extend(self.ai_move(catalog, trees, now));
        self.finish_if_over(now);

        if self.next_heartbeat <= now {
            self.next_heartbeat = now + self.times.heartbeat;
            deliveries.extend(self.heartbeats());
        }

        deliveries
    }

    /// The settles once the duel is over, each player seat's once.
    pub(crate) fn take_settles(&mut self) -> Vec<Settle> {
        if self.settled {
            return Vec::new();
        }

        let Some(outcome) = self.duel.outcome().cloned() else {
            return Vec::new();
        };

        self.settled = true;
        let mut settles = Vec::new();

        for controller in Controller::ALL {
            let Seat::Player { uid, .. } = self.seats[controller.index()] else {
                continue;
            };
            settles.push(self.settle_of(uid, controller, &outcome));
        }

        settles
    }

    fn settle_of(&self, uid: Uid, controller: Controller, outcome: &Outcome) -> Settle {
        let deck = &self.setup.seats[controller.index()].deck;
        let defeated = &outcome.stats[controller.other().index()].defeated_cards;

        Settle {
            uid,
            settle: GcgSettle {
                duel_id: self.id.0.get(),
                verify_code: self.verify.0,
                business_type: self.meta.business,
                game_id: self.meta.game_id,
                is_win: outcome.winner == Some(controller),
                end_reason: outcome.reason.wire(),
                rounds: outcome.rounds,
                custom_params: self.custom_params.clone(),
                stats: Some(stats_bin(outcome, controller)),
                character_cards: deck.characters.iter().map(|card| card.0).collect(),
                winner_controller: shown_winner(self.meta.business, outcome.winner, controller)
                    .map_or(0, Controller::wire),
                forbid_finish_challenges: self.meta.seats[controller.index()]
                    .forbid_finish_challenges
                    .clone(),
                defeated_opponent_cards: defeated.iter().map(|card| card.0).collect(),
                ..GcgSettle::default()
            },
        }
    }

    fn end(
        &mut self,
        winner: Option<Controller>,
        reason: EndReason,
        catalog: &CardCatalog,
        now: Instant,
    ) -> Vec<Delivery> {
        let packs = self.duel.end(winner, reason);

        let deliveries = self.broadcast(&packs, catalog);
        self.finish_if_over(now);

        deliveries
    }

    /// The AI seat plays what its deck's tree picks, once its think time passed.
    fn ai_move(&mut self, catalog: &CardCatalog, trees: &AiTrees, now: Instant) -> Vec<Delivery> {
        self.arm_ai(now);
        let (Some((ai, deck)), Some(due)) = (self.awaited_ai(), self.ai_due) else {
            return Vec::new();
        };

        if due > now {
            return Vec::new();
        }

        self.ai_due = None;
        let op = decide(&self.duel, catalog, trees.for_deck(deck), ai);
        let deliveries = match self
            .duel
            .apply(catalog, ai, op.clone(), self.duel_time(now))
        {
            Ok(packs) => {
                self.ops.push((ai, op));
                self.broadcast(&packs, catalog)
            }
            Err(error) => {
                debug!("AI {op:?} refused in duel {:?}: {error}", self.id);
                Vec::new()
            }
        };

        self.arm_ai(now);

        deliveries
    }

    fn awaited_ai(&self) -> Option<(Controller, DeckId)> {
        Controller::ALL
            .into_iter()
            .find_map(|controller| match self.seats[controller.index()] {
                Seat::Ai { deck } if self.duel.awaiting().waits_for(controller) => {
                    Some((controller, deck))
                }
                _ => None,
            })
    }

    /// Draws the AI seat's think the moment the duel starts waiting on it, not at the next pass.
    fn arm_ai(&mut self, now: Instant) {
        let Some((ai, _)) = self.awaited_ai() else {
            self.ai_due = None;
            return;
        };

        if self.ai_due.is_some() {
            return;
        }

        let phase = PhaseKind::of(self.duel.awaiting());
        let first_action =
            first_action_of_round(&mut self.ai_action_round, self.duel.round(), phase);
        let wait = Wait {
            phase,
            first_action,
            monster: self.duel.is_monster(ai),
        };

        self.ai_due = Some(now + self.times.ai_think.draw(wait));
    }

    /// `Some(None)` when both seats are gone, so neither wins.
    fn gone_too_long(&self, now: Instant) -> Option<Option<Controller>> {
        let gone: Vec<Controller> = Controller::ALL
            .into_iter()
            .filter(|controller| match self.seats[controller.index()] {
                Seat::Player { link: Link::Disconnected { since }, .. } => {
                    since + self.times.disconnect <= now
                }
                _ => false,
            })
            .collect();

        match gone.as_slice() {
            [] => None,
            [loser] => Some(Some(*loser)),
            _ => Some(None),
        }
    }

    fn finish_if_over(&mut self, now: Instant) {
        if self.duel.outcome().is_some() && !matches!(self.state, RoomState::Finished { .. }) {
            self.state = RoomState::Finished { linger_until: now + self.times.linger };
        }
    }

    /// `pack` as `viewer` sees it, its game over naming the winner the settle names.
    fn render(&self, pack: &Pack, viewer: Controller) -> Pack {
        let mut rendered = self.duel.render(pack, viewer);

        for msg in &mut rendered.msgs {
            if let Msg::GameOver { winner, .. } = msg {
                *winner = shown_winner(self.meta.business, *winner, viewer);
            }
        }

        rendered
    }

    /// One notify per player seat.
    ///
    /// The sequence advances for a seat that is away too.
    fn broadcast(&mut self, packs: &[Pack], catalog: &CardCatalog) -> Vec<Delivery> {
        if packs.is_empty() {
            return Vec::new();
        }

        self.history.extend_from_slice(packs);
        let round = self.duel.round();
        let new_round = round != self.challenge_round;
        self.challenge_round = round;

        let mut deliveries = Vec::new();

        for viewer in Controller::ALL {
            let Seat::Player { uid, game, link } = self.seats[viewer.index()] else {
                continue;
            };

            self.server_seq[viewer.index()] += 1;
            let pack_seq = self.server_seq[viewer.index()];
            let updates = match new_round {
                true => self.challenge_updates(viewer),
                false => Vec::new(),
            };

            if link != Link::Ready {
                continue;
            }

            let rendered: Vec<Pack> = packs.iter().map(|pack| self.render(pack, viewer)).collect();
            let notify = wire::pack_notify(&rendered, catalog, self.meta.epoch_ms, pack_seq);
            let mut packets = vec![Packet::from(notify)];
            packets.extend(self.skill_preview(packs, viewer, catalog));
            packets.extend(updates);
            deliveries.push(Delivery { uid, game, packets, answer: None });
        }

        deliveries
    }

    /// Each round challenge's update, each on its own sequence.
    fn challenge_updates(&mut self, viewer: Controller) -> Vec<Packet> {
        let round = self.challenge_round;
        let mut packets = Vec::new();

        for challenge in &self.meta.seats[viewer.index()].challenges {
            if wire::challenge_progress(challenge, round) == 0 {
                continue;
            }

            self.server_seq[viewer.index()] += 1;
            let notify = GCGChallengeUpdateNotify {
                challenge: Some(wire::duel_challenge(challenge, round)),
                server_seq: self.server_seq[viewer.index()],
                ..GCGChallengeUpdateNotify::default()
            };
            packets.push(Packet::from(notify));
        }

        packets
    }

    /// The skill preview that follows the `NotifyCost` pack opening a turn.
    fn skill_preview(
        &self,
        packs: &[Pack],
        viewer: Controller,
        catalog: &CardCatalog,
    ) -> Option<Packet> {
        let opened = packs
            .last()
            .is_some_and(|pack| pack.action == ActionKind::NotifyCost);
        if !opened {
            return None;
        }

        let preview = self.duel.skill_preview(catalog, viewer)?;

        Some(Packet::from(wire::skill_preview_notify(&preview)))
    }

    fn answer_only(&self, who: Controller, op_seq: u32, retcode: Retcode) -> Vec<Delivery> {
        let Seat::Player { uid, game, .. } = self.seats[who.index()] else {
            return Vec::new();
        };

        vec![Delivery {
            uid,
            game,
            packets: Vec::new(),
            answer: Some(GcgOperationAnswer {
                op_seq,
                retcode: retcode.0,
                ..GcgOperationAnswer::default()
            }),
        }]
    }

    fn heartbeats(&self) -> Vec<Delivery> {
        let mut deliveries = Vec::new();

        for viewer in Controller::ALL {
            let Seat::Player { uid, game, link: Link::Ready } = self.seats[viewer.index()] else {
                continue;
            };
            let beat = GCGHeartBeatNotify {
                server_seq: self.server_seq[viewer.index()],
                ..GCGHeartBeatNotify::default()
            };
            deliveries.push(Delivery {
                uid,
                game,
                packets: vec![Packet::from(beat)],
                answer: None,
            });
        }

        deliveries
    }

    fn duel_time(&self, now: Instant) -> DuelTime {
        let elapsed = now.saturating_duration_since(self.created);
        DuelTime(u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum ReplayError {
    #[error("setup refused: {0}")]
    Setup(#[from] SetupError),
    #[error("logged operation {index} refused: {error}")]
    Refused { index: usize, error: OpError },
}

/// The retcode the client reads for a refused operation.
fn op_retcode(error: &OpError) -> Retcode {
    match error {
        OpError::Finished => Retcode::GCG_GAME_NOT_RUNNING,
        OpError::NotYourTurn => Retcode::GCG_OP_NOT_ALLOW,
        OpError::WrongPhase(_) => Retcode::GCG_OP_NOT_MATCH_PHASE,
        OpError::BadCard(_) | OpError::BadTarget | OpError::BadOrder | OpError::CannotAdd(_) => {
            Retcode::GCG_OPERATION_PARAM_ERROR
        }
        OpError::CannotPay => Retcode::GCG_SELECT_DICE_NOT_MATCH,
        OpError::BadDie(_) => Retcode::GCG_DICE_INDEX_INVALID,
        OpError::SkillUnavailable(_) => Retcode::GCG_SKILL_CAN_NOT_ACTIVE_USE,
        OpError::Defeated => Retcode::GCG_CHARACTER_ALREADY_DIE,
        OpError::NoRefresh => Retcode::GCG_OP_NOT_ALLOW,
    }
}

fn stats_bin(outcome: &Outcome, controller: Controller) -> GcgDuelStats {
    let stats = &outcome.stats[controller.index()];
    GcgDuelStats {
        defeated_characters: stats.defeated_characters,
        alive_hp_sum: stats.alive_hp_sum,
        damage_taken: stats.damage_taken,
        healing_received: stats.healing_received,
        shield_absorbed: stats.shield_absorbed,
        reactions: stats.reactions,
        max_single_hit: stats.max_single_hit,
        cards_played: stats.cards_played,
        summons_created: stats.summons_created,
        bursts_used: stats.bursts_used,
        ..GcgDuelStats::default()
    }
}

/// The faces of each seat's characters.
///
/// The game info lists no action card face.
pub(crate) fn seat_faces(setup: &DuelSetup) -> [BTreeMap<u32, u32>; 2] {
    setup.seats.each_ref().map(|seat| {
        seat.card_faces
            .iter()
            .filter(|(card, _)| seat.deck.characters.contains(card))
            .map(|(CardId(card), face)| (*card, *face))
            .collect()
    })
}

/// Each seat's characters: the 7.2 versus screen shows every card the brief lists.
pub(crate) fn seat_characters(setup: &DuelSetup) -> [Vec<u32>; 2] {
    setup
        .seats
        .each_ref()
        .map(|seat| seat.deck.characters.iter().map(|card| card.0).collect())
}

/// True for the AI's first Action wait of `round`.
fn first_action_of_round(last: &mut Option<u32>, round: u32, phase: Option<PhaseKind>) -> bool {
    if phase != Some(PhaseKind::Action) {
        return false;
    }

    let first = *last != Some(round);
    *last = Some(round);

    first
}

/// The 7.2 settle page draws an Endless Swarm score only for its winner, and every run end scores.
pub(super) fn shown_winner(
    business: u32,
    winner: Option<Controller>,
    seat: Controller,
) -> Option<Controller> {
    if is_endless_swarm(business) {
        return Some(seat);
    }

    winner
}

pub(super) fn is_endless_swarm(business: u32) -> bool {
    u32::try_from(GCGGameBusinessType::ACTIVITY_PVE_INFINITE.0).ok() == Some(business)
}

#[cfg(test)]
pub(crate) mod tests {
    use open_shen_gcg_engine::{
        Awaiting, CostKind, DeckList, DuelMode, FirstHand, Phase, SeatKind, SeatSetup, SkillTag,
        TestCatalog,
    };
    use open_shen_proto::game::{
        GCGCard, GCGDiceSideType, GCGDuelChallenge, GCGMessagePack, GCGOperationDiscover,
        GCGOperationOnStageSelect, GCGOperationPass, GCGOperationPlayCard, GCGOperationReboot,
        GCGOperationRedraw, GCGOperationReroll, GCGPhaseType, gcg_message, gcg_operation,
    };
    use open_shen_resources::{GcgCardType, GcgDeckAiRow, GcgRuleAiRow, Table};
    use open_shen_transport::proto::{GcgDuelChallenge, GcgGmDice};

    use super::*;
    use crate::gcg::wire::SeatShow;

    pub(crate) const GAME: u32 = 4;

    pub(crate) fn player(uid: u32) -> Seat {
        Seat::Player {
            uid: Uid(uid),
            game: ServerId::new(GAME).unwrap(),
            link: Link::Loading,
        }
    }

    pub(crate) fn times() -> RoomTimes {
        RoomTimes {
            init: Some(Duration::from_secs(100)),
            disconnect: Duration::from_secs(120),
            ai_think: ThinkTimes::Fixed(Duration::from_secs(1)),
            heartbeat: Duration::from_secs(10),
            linger: Duration::from_secs(60),
        }
    }

    pub(crate) fn seat_setup(kind: SeatKind) -> SeatSetup {
        SeatSetup {
            kind,
            deck: TestCatalog::deck(),
            card_faces: BTreeMap::new(),
            card_back: 0,
            field_show: 0,
            hp_override: Vec::new(),
            pve_rule: None,
            reserve: Vec::new(),
            opening: None,
            fixed_rolls: Vec::new(),
            starting_cards: Vec::new(),
        }
    }

    pub(crate) fn new_room(seats: [Seat; 2]) -> NewRoom {
        let second = match seats[1] {
            Seat::Ai { .. } => SeatKind::Fixed,
            Seat::Player { .. } => SeatKind::Built,
        };
        let uid = |seat: &Seat| match seat {
            Seat::Player { uid, .. } => uid.0,
            Seat::Ai { .. } => 0,
        };
        let shows = seats
            .each_ref()
            .map(|seat| SeatShow { uid: uid(seat), ..SeatShow::default() });

        NewRoom {
            id: DuelId(NonZeroU32::new(3).unwrap()),
            verify: VerifyCode(77),
            meta: RoomMeta {
                duel_id: 3,
                verify_code: 77,
                business: 6,
                game_id: 1101,
                seats: shows,
                epoch_ms: 1_000_000,
            },
            custom_params: vec![9],
            setup: DuelSetup {
                rule: TestCatalog::RULE,
                first: FirstHand::Fixed(Controller::A),
                seats: [seat_setup(SeatKind::Built), seat_setup(second)],
                timers: None,
                mode: DuelMode::default(),
                last_round: None,
            },
            seats,
            seed: 1,
            times: times(),
        }
    }

    fn op(op: gcg_operation::Op) -> GCGOperation {
        GCGOperation { op: Some(op), ..GCGOperation::default() }
    }

    pub(crate) fn redraw() -> GCGOperation {
        op(gcg_operation::Op::OpRedraw(GCGOperationRedraw::default()))
    }

    fn pass() -> GCGOperation {
        op(gcg_operation::Op::OpPass(GCGOperationPass::default()))
    }

    fn notify_seqs(deliveries: &[Delivery], uid: u32) -> Vec<u32> {
        deliveries
            .iter()
            .filter(|delivery| delivery.uid == Uid(uid))
            .flat_map(|delivery| &delivery.packets)
            .filter_map(|packet| match packet {
                Packet::GCGMessagePackNotify(notify) => Some(notify.server_seq),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn pvp(catalog: &CardCatalog, now: Instant) -> Room {
        let mut room = Room::create(new_room([player(1), player(2)]), catalog, now).unwrap();
        room.init_finished(Uid(1), catalog, now);
        room.init_finished(Uid(2), catalog, now);
        room
    }

    pub(crate) fn gm_dice(faces: &[GCGDiceSideType]) -> gcg_gm_req::Change {
        let faces = faces
            .iter()
            .map(|face| u32::try_from(face.0).unwrap())
            .collect();

        gcg_gm_req::Change::Dice(GcgGmDice { faces, ..GcgGmDice::default() })
    }

    pub(crate) fn gm_hp(id: u32, hp: u32) -> gcg_gm_req::Change {
        gm_hp_by(GcgGmHpLookup::ID, id, hp)
    }

    fn gm_hp_by(lookup: GcgGmHpLookup, card: u32, hp: u32) -> gcg_gm_req::Change {
        gcg_gm_req::Change::Hp(GcgGmHp { card, hp, lookup, ..GcgGmHp::default() })
    }

    #[test]
    fn a_gm_change_reaches_both_seats_and_is_logged_for_the_replay() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        let pyro = GCGDiceSideType::PYRO;

        let deliveries = room
            .gm(Uid(1), &gm_dice(&[pyro, pyro]), &catalog, now)
            .unwrap();

        let uids: Vec<Uid> = deliveries.iter().map(|delivery| delivery.uid).collect();
        assert_eq!(uids, [Uid(1), Uid(2)]);
        let faces = vec![DieFace::from_wire(3).unwrap(); 2];
        let logged = (Controller::A, Operation::Gm(GmChange::SetDice { faces }));
        assert_eq!(room.ops, [logged]);
    }

    #[test]
    fn a_gm_hp_names_the_character_by_id_on_the_callers_side_first() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        let id = TestCatalog::deck().characters[1];
        let own = room.duel.field(Controller::B).characters[1];

        room.gm(Uid(2), &gm_hp(id.0, 4), &catalog, now).unwrap();

        let hp = Operation::Gm(GmChange::SetHp { character: own, hp: 4 });
        assert_eq!(room.ops, [(Controller::B, hp)]);
    }

    #[test]
    fn a_gm_hp_names_a_card_by_guid_or_an_id_on_the_opponents_side() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        let id = TestCatalog::deck().characters[1];
        let theirs = room.duel.field(Controller::A).characters[1];
        let mine = room.duel.field(Controller::B).characters[1];

        let by_guid = gm_hp_by(GcgGmHpLookup::GUID, theirs.get(), 5);
        room.gm(Uid(2), &by_guid, &catalog, now).unwrap();
        let opponent = gm_hp_by(GcgGmHpLookup::OPPONENT_ID, id.0, 3);
        room.gm(Uid(2), &opponent, &catalog, now).unwrap();
        let unset = gm_hp_by(GcgGmHpLookup::GUID_OR_ID, mine.get(), 2);
        room.gm(Uid(2), &unset, &catalog, now).unwrap();

        let set = |character, hp| {
            (
                Controller::B,
                Operation::Gm(GmChange::SetHp { character, hp }),
            )
        };
        assert_eq!(room.ops, [set(theirs, 5), set(theirs, 3), set(mine, 2)]);
    }

    #[test]
    fn a_gm_change_from_no_seat_naming_nothing_or_out_of_phase_is_refused_unlogged() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        let mut refused = |uid, change| room.gm(Uid(uid), &change, &catalog, now).err();
        let id = TestCatalog::deck().characters[0].0;

        assert_eq!(
            refused(9, gm_dice(&[GCGDiceSideType::PYRO])),
            Some(Retcode::GCG_BACK_DUEL_NO_GAME)
        );
        assert_eq!(
            refused(1, gm_dice(&[GCGDiceSideType::INVALID])),
            Some(Retcode::GCG_OPERATION_PARAM_ERROR)
        );
        assert_eq!(
            refused(1, gm_hp(999_999, 1)),
            Some(Retcode::GCG_OPERATION_PARAM_ERROR)
        );
        assert_eq!(
            refused(1, gm_hp_by(GcgGmHpLookup::GUID, id, 1)),
            Some(Retcode::GCG_OPERATION_PARAM_ERROR)
        );
        assert_eq!(
            refused(1, gm_hp_by(GcgGmHpLookup(9), id, 1)),
            Some(Retcode::GCG_OPERATION_PARAM_ERROR)
        );
        assert_eq!(
            refused(1, gm_hp(id, 0)),
            Some(Retcode::GCG_OP_NOT_MATCH_PHASE)
        );
        assert!(room.ops.is_empty());
    }

    #[test]
    fn room_waits_for_every_player_seat_before_starting() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = Room::create(new_room([player(1), player(2)]), &catalog, now).unwrap();

        assert!(room.init_finished(Uid(1), &catalog, now).is_empty());
        assert_eq!(room.duel.phase(), Phase::Start);
        let started = room.init_finished(Uid(2), &catalog, now);

        assert_eq!(room.duel.phase(), Phase::Redraw);
        let viewers: Vec<Uid> = started.iter().map(|delivery| delivery.uid).collect();
        assert_eq!(viewers, [Uid(1), Uid(2)]);
    }

    #[test]
    fn the_asked_start_allows_each_player_seat_still_loading() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = Room::create(new_room([player(1), player(2)]), &catalog, now).unwrap();
        let allowed = |room: &Room| {
            let phase = room
                .ask(Uid(1), &catalog)
                .unwrap()
                .duel
                .unwrap()
                .phase
                .unwrap();
            (phase.phase_type, phase.allow_controller_map)
        };

        assert_eq!(
            allowed(&room),
            (GCGPhaseType::START, BTreeMap::from([(1, 1), (2, 1)]))
        );
        room.init_finished(Uid(1), &catalog, now);
        assert_eq!(
            allowed(&room),
            (GCGPhaseType::START, BTreeMap::from([(2, 1)]))
        );
        room.init_finished(Uid(2), &catalog, now);

        assert_eq!(
            allowed(&room),
            (GCGPhaseType::REDRAW, BTreeMap::from([(1, 1), (2, 1)]))
        );
    }

    #[test]
    fn the_asked_start_never_allows_the_ai_seat() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let room = Room::create(
            new_room([player(1), Seat::Ai { deck: DeckId(7) }]),
            &catalog,
            now,
        )
        .unwrap();

        let phase = room
            .ask(Uid(1), &catalog)
            .unwrap()
            .duel
            .unwrap()
            .phase
            .unwrap();

        assert_eq!(phase.allow_controller_map, BTreeMap::from([(1, 1)]));
    }

    #[test]
    fn the_first_ask_starts_the_duel_so_its_snapshot_is_past_start() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = Room::create(
            new_room([player(1), Seat::Ai { deck: DeckId(7) }]),
            &catalog,
            now,
        )
        .unwrap();

        let started = room.start_on_ask(Uid(1), &catalog, now);
        let duel = room.ask(Uid(1), &catalog).unwrap().duel.unwrap();

        assert!(
            started.is_empty(),
            "a loading seat gets the snapshot, not the packs"
        );
        assert_eq!(duel.phase.unwrap().phase_type, GCGPhaseType::REDRAW);
        assert_eq!(duel.server_seq, 1);
    }

    #[test]
    fn the_init_after_an_asked_start_starts_nothing_again() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = Room::create(
            new_room([player(1), Seat::Ai { deck: DeckId(7) }]),
            &catalog,
            now,
        )
        .unwrap();
        room.start_on_ask(Uid(1), &catalog, now);

        assert!(room.start_on_ask(Uid(1), &catalog, now).is_empty());
        assert!(room.init_finished(Uid(1), &catalog, now).is_empty());
        assert_eq!(room.duel.phase(), Phase::Redraw);
        assert_eq!(room.server_seq, [1, 0]);
    }

    #[test]
    fn a_back_before_the_start_leaves_the_seat_loading_so_the_first_ask_pushes_nothing() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = Room::create(new_room([player(1), player(2)]), &catalog, now).unwrap();
        let game = ServerId::new(GAME).unwrap();
        assert!(room.back(Uid(1), game) && room.back(Uid(2), game));

        let started = room.start_on_ask(Uid(2), &catalog, now);

        assert!(
            started.is_empty(),
            "the asked snapshot already holds the start"
        );
        assert_eq!(room.duel.phase(), Phase::Redraw);
    }

    #[test]
    fn an_ask_that_starts_the_duel_pushes_nothing_to_a_ready_asker() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = Room::create(new_room([player(1), player(2)]), &catalog, now).unwrap();
        for uid in [Uid(1), Uid(2)] {
            room.disconnected(uid, now);
            room.rejoin(uid, None);
        }

        let started = room.start_on_ask(Uid(2), &catalog, now);

        let pushed: Vec<Uid> = started.iter().map(|delivery| delivery.uid).collect();
        assert_eq!(
            pushed,
            [Uid(1)],
            "the asked snapshot already holds the start"
        );
    }

    #[test]
    fn an_ask_from_a_uid_not_seated_starts_nothing() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = Room::create(new_room([player(1), player(2)]), &catalog, now).unwrap();

        assert!(room.start_on_ask(Uid(9), &catalog, now).is_empty());
        assert_eq!(room.duel.phase(), Phase::Start);
    }

    #[test]
    fn init_timeout_ends_the_duel_with_init_timeout() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = Room::create(new_room([player(1), player(2)]), &catalog, now).unwrap();
        room.init_finished(Uid(1), &catalog, now);

        room.tick(&catalog, &AiTrees::default(), now + Duration::from_secs(99));
        assert!(room.outcome().is_none());
        let ended = room.tick(
            &catalog,
            &AiTrees::default(),
            now + Duration::from_secs(100),
        );

        assert_eq!(room.outcome().unwrap().reason, EndReason::InitTimeout);
        assert_eq!(ended.len(), 1, "only the loaded seat sees the end");
        let settles = room.take_settles();
        assert_eq!(settles.len(), 2);
        assert!(settles.iter().all(|settle| !settle.settle.is_win));
        assert!(room.take_settles().is_empty());
    }

    #[test]
    fn operator_receives_message_packs_before_the_operation_rsp() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        let first = room.operate(Uid(1), 4, &redraw(), &catalog, now);

        let deliveries = room.operate(Uid(2), 5, &redraw(), &catalog, now);

        let viewers: Vec<(Uid, bool)> = first
            .iter()
            .map(|delivery| (delivery.uid, delivery.answer.is_some()))
            .collect();
        assert_eq!(
            viewers,
            [(Uid(1), true), (Uid(2), false)],
            "both see who is left"
        );
        let own: Vec<&Delivery> = deliveries.iter().filter(|d| d.uid == Uid(2)).collect();
        assert_eq!(own.len(), 1);
        assert!(!own[0].packets.is_empty());
        let answer = own[0]
            .answer
            .as_ref()
            .map(|answer| (answer.op_seq, answer.retcode));
        assert_eq!(answer, Some((5, 0)));
        assert!(
            deliveries
                .iter()
                .filter(|d| d.uid == Uid(1))
                .all(|d| d.answer.is_none())
        );
        let redraw = Operation::Redraw { cards: Vec::new() };
        assert_eq!(
            room.ops,
            [(Controller::A, redraw.clone()), (Controller::B, redraw)]
        );
    }

    #[test]
    fn a_refused_operation_answers_its_retcode_and_logs_nothing() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);

        let deliveries = room.operate(Uid(2), 6, &pass(), &catalog, now);

        assert_eq!(deliveries.len(), 1);
        assert!(deliveries[0].packets.is_empty());
        let answer = deliveries[0].answer.as_ref().unwrap();
        assert_eq!(Retcode(answer.retcode), Retcode::GCG_OP_NOT_MATCH_PHASE);
        assert!(room.ops.is_empty());
        let empty = room.operate(Uid(2), 7, &GCGOperation::default(), &catalog, now);
        let answer = empty[0].answer.as_ref().unwrap();
        assert_eq!(Retcode(answer.retcode), Retcode::GCG_OPERATION_PARAM_ERROR);
    }

    #[test]
    fn server_seq_increases_by_one_per_pack_notify_per_viewer() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = Room::create(new_room([player(1), player(2)]), &catalog, now).unwrap();
        room.init_finished(Uid(1), &catalog, now);
        let started = room.init_finished(Uid(2), &catalog, now);

        let first = room.operate(Uid(1), 1, &redraw(), &catalog, now);
        let second = room.operate(Uid(2), 1, &redraw(), &catalog, now);

        assert_eq!(
            (notify_seqs(&started, 1), notify_seqs(&started, 2)),
            (vec![1], vec![1])
        );
        assert_eq!(
            (notify_seqs(&first, 1), notify_seqs(&first, 2)),
            (vec![2], vec![2])
        );
        assert_eq!(
            (notify_seqs(&second, 1), notify_seqs(&second, 2)),
            (vec![3], vec![3])
        );
        assert_eq!(room.server_seq, [3, 3]);
    }

    pub(crate) fn round_challenge() -> GcgDuelChallenge {
        GcgDuelChallenge {
            id: 16,
            challenge_type: "GCG_CHALLENGE_ROUND_NUM".into(),
            progress: 7,
            ..GcgDuelChallenge::default()
        }
    }

    /// Each `GCGChallengeUpdateNotify` to `uid`: the challenge's progress and the sequence.
    fn challenge_updates(deliveries: &[Delivery], uid: u32) -> Vec<(u32, u32)> {
        deliveries
            .iter()
            .filter(|delivery| delivery.uid == Uid(uid))
            .flat_map(|delivery| &delivery.packets)
            .filter_map(|packet| match packet {
                Packet::GCGChallengeUpdateNotify(notify) => {
                    let challenge = notify.challenge.clone().unwrap_or_default();
                    Some((challenge.cur_progress, notify.server_seq))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_seats_round_challenge_updates_from_the_first_round_change_on_its_own_sequence() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut new = new_room([player(1), player(2)]);
        new.meta.seats[0].challenges = vec![round_challenge()];
        let mut room = Room::create(new, &catalog, now).unwrap();
        room.init_finished(Uid(1), &catalog, now);
        let started = room.init_finished(Uid(2), &catalog, now);
        let first = to_first_turn(&mut room, &catalog, now);

        let mut passed = Vec::new();
        for controller in [first, first.other()] {
            let uid = if controller == Controller::A { 1 } else { 2 };
            passed.extend(room.operate(Uid(uid), 4, &pass(), &catalog, now));
        }
        let asked = room.ask(Uid(1), &catalog).and_then(|rsp| rsp.duel).unwrap();

        assert_eq!(notify_seqs(&started, 1), [1]);
        assert_eq!(challenge_updates(&started, 1), []);
        assert_eq!(challenge_updates(&started, 2), []);
        assert_eq!(room.duel.round(), 2);
        let [(progress, seq)] = challenge_updates(&passed, 1)[..] else {
            panic!("one update expected: {:?}", challenge_updates(&passed, 1));
        };
        assert_eq!(progress, 2);
        assert_eq!(seq, room.server_seq[0]);
        assert_eq!(challenge_updates(&passed, 2), []);
        let listed = GCGDuelChallenge {
            challenge_id: 16,
            cur_progress: 2,
            total_progress: 7,
            ..GCGDuelChallenge::default()
        };
        assert_eq!(asked.challenge_list, [listed]);
    }

    #[test]
    fn a_round_challenge_counts_round_one_while_the_opening_shows_round_zero() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut new = new_room([player(1), player(2)]);
        new.meta.seats[0].challenges = vec![round_challenge()];
        let mut room = Room::create(new, &catalog, now).unwrap();
        room.init_finished(Uid(1), &catalog, now);
        room.init_finished(Uid(2), &catalog, now);

        let asked = room.ask(Uid(1), &catalog).and_then(|rsp| rsp.duel).unwrap();

        assert_eq!(asked.round, 0);
        assert_eq!(asked.challenge_list[0].cur_progress, 1);
    }

    /// Keeps both hands, puts both first characters on stage and keeps both rolls.
    fn to_first_turn(room: &mut Room, catalog: &CardCatalog, now: Instant) -> Controller {
        for uid in [1, 2] {
            room.operate(Uid(uid), 1, &redraw(), catalog, now);
        }
        for (uid, controller) in [(1, Controller::A), (2, Controller::B)] {
            let card_guid = room.duel.field(controller).characters[0].get();
            let select = op(gcg_operation::Op::OpSelectOnStage(
                GCGOperationOnStageSelect { card_guid, ..GCGOperationOnStageSelect::default() },
            ));
            room.operate(Uid(uid), 2, &select, catalog, now);
        }
        let reroll = op(gcg_operation::Op::OpReroll(GCGOperationReroll::default()));
        room.operate(Uid(1), 3, &reroll, catalog, now);
        room.operate(Uid(2), 3, &reroll, catalog, now);
        room.duel.current()
    }

    #[test]
    fn a_die_keeps_the_index_the_client_knows_it_by_after_a_cost() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        let current = to_first_turn(&mut room, &catalog, now);
        let uid = Uid(current.wire());
        let hand = room.duel.field(current).hand.clone();
        let play = op(gcg_operation::Op::OpPlayCard(GCGOperationPlayCard {
            cost_dice_index_list: vec![0],
            card_guid: hand[0].get(),
            ..GCGOperationPlayCard::default()
        }));
        room.operate(uid, 4, &play, &catalog, now);

        let tune = op(gcg_operation::Op::OpReboot(GCGOperationReboot {
            dice_index_list: vec![7],
            cost_card_guid_list: vec![hand[1].get()],
            ..GCGOperationReboot::default()
        }));
        let tuned = room.operate(uid, 5, &tune, &catalog, now);

        let answer = tuned.iter().find_map(|delivery| delivery.answer.clone());
        assert_eq!(answer.map(|answer| answer.retcode), Some(Retcode::SUCC.0));
        assert_eq!(room.duel.field(current).dice.slots().len(), 7);
        assert!(!room.duel.field(current).dice.slots().contains(&0));
    }

    #[test]
    fn a_snapshot_after_a_cost_lists_each_die_at_the_index_the_client_pays_with() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        let current = to_first_turn(&mut room, &catalog, now);
        let uid = Uid(current.wire());
        let hand = room.duel.field(current).hand.clone();
        let play = op(gcg_operation::Op::OpPlayCard(GCGOperationPlayCard {
            cost_dice_index_list: vec![0],
            card_guid: hand[0].get(),
            ..GCGOperationPlayCard::default()
        }));
        room.operate(uid, 4, &play, &catalog, now);

        let duel = room.ask(uid, &catalog).unwrap().duel.unwrap();
        let field = duel
            .field_list
            .iter()
            .find(|field| field.controller_id == current.wire())
            .unwrap();
        let mut expected = vec![GCGDiceSideType::INVALID; 8];
        for (slot, face) in room.duel.field(current).dice.slot_faces() {
            expected[slot as usize] = GCGDiceSideType(i32::try_from(face.wire()).unwrap());
        }
        assert_eq!(field.dice_side_list, expected);
        assert_eq!(field.dice_count, 7);

        let last = u32::try_from(field.dice_side_list.len() - 1).unwrap();
        let tune = op(gcg_operation::Op::OpReboot(GCGOperationReboot {
            dice_index_list: vec![last],
            cost_card_guid_list: vec![hand[1].get()],
            ..GCGOperationReboot::default()
        }));
        let tuned = room.operate(uid, 5, &tune, &catalog, now);
        let answer = tuned.iter().find_map(|delivery| delivery.answer.clone());
        assert_eq!(answer.map(|answer| answer.retcode), Some(Retcode::SUCC.0));
    }

    #[test]
    fn the_side_whose_turn_opens_gets_a_skill_preview_after_its_packs() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        for uid in [1, 2] {
            room.operate(Uid(uid), 1, &redraw(), &catalog, now);
        }
        for (uid, controller) in [(1, Controller::A), (2, Controller::B)] {
            let card_guid = room.duel.field(controller).characters[0].get();
            let select = op(gcg_operation::Op::OpSelectOnStage(
                GCGOperationOnStageSelect { card_guid, ..GCGOperationOnStageSelect::default() },
            ));
            room.operate(Uid(uid), 2, &select, &catalog, now);
        }
        let reroll = op(gcg_operation::Op::OpReroll(GCGOperationReroll::default()));
        room.operate(Uid(1), 3, &reroll, &catalog, now);

        let opened = room.operate(Uid(2), 3, &reroll, &catalog, now);

        let current = room.duel.current();
        let active = room.duel.field(current).characters[0].get();
        let packets = |uid: u32| -> Vec<&Packet> {
            opened
                .iter()
                .filter(|delivery| delivery.uid == Uid(uid))
                .flat_map(|delivery| &delivery.packets)
                .collect()
        };
        let (acting, waiting) = match current {
            Controller::A => (1, 2),
            Controller::B => (2, 1),
        };
        let sent_to_acting = packets(acting);
        let [
            Packet::GCGMessagePackNotify(_),
            Packet::GCGSkillPreviewNotify(sent),
        ] = sent_to_acting.as_slice()
        else {
            panic!("{sent_to_acting:?}");
        };
        assert_eq!(
            (sent.onstage_card_guid, sent.controller_id),
            (active, current.wire())
        );
        let skills: Vec<u32> = sent
            .skill_preview_list
            .iter()
            .map(|skill| skill.skill_id)
            .collect();
        assert_eq!(skills, [11011, 11012, 11013]);
        let normal = &sent.skill_preview_list[0].hp_info_map;
        let target = room.duel.field(current.other()).characters[0].get();
        assert_eq!(normal[&target].hp_change_value, 2);
        assert_eq!(sent.change_onstage_preview_list.len(), 2);
        assert!(matches!(
            packets(waiting)[..],
            [Packet::GCGMessagePackNotify(_)]
        ));
    }

    #[test]
    fn against_the_ai_the_player_gets_a_skill_preview_when_their_turn_opens() {
        let catalog = CardCatalog::for_tests().build();
        let start = Instant::now();
        let seats = [player(1), Seat::Ai { deck: DeckId(7) }];
        let mut room = Room::create(new_room(seats), &catalog, start).unwrap();
        let mut sent = room.init_finished(Uid(1), &catalog, start);
        sent.extend(room.operate(Uid(1), 1, &redraw(), &catalog, start));
        let card_guid = room.duel.field(Controller::A).characters[0].get();
        let select = op(gcg_operation::Op::OpSelectOnStage(
            GCGOperationOnStageSelect { card_guid, ..GCGOperationOnStageSelect::default() },
        ));
        let reroll = op(gcg_operation::Op::OpReroll(GCGOperationReroll::default()));
        let pass = op(gcg_operation::Op::OpPass(GCGOperationPass::default()));
        let mut previews = 0;
        for step in 1..60 {
            let now = start + Duration::from_secs(step);
            sent.extend(room.tick(&catalog, &AiTrees::default(), now));
            sent.extend(room.operate(Uid(1), 2, &select, &catalog, now));
            sent.extend(room.operate(Uid(1), 3, &reroll, &catalog, now));
            let turns = sent
                .iter()
                .filter(|delivery| delivery.uid == Uid(1))
                .flat_map(|delivery| &delivery.packets)
                .filter(|packet| matches!(packet, Packet::GCGSkillPreviewNotify(_)))
                .count();
            previews += turns;
            sent.clear();
            if turns > 0 {
                sent.extend(room.operate(Uid(1), 4, &pass, &catalog, now));
            }
            if previews >= 2 {
                break;
            }
        }

        assert!(previews >= 2, "{previews} previews");
    }

    #[test]
    fn an_ai_seat_acts_once_its_think_time_passes() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let seats = [player(1), Seat::Ai { deck: DeckId(7) }];
        let mut room = Room::create(new_room(seats), &catalog, now).unwrap();
        room.init_finished(Uid(1), &catalog, now);
        room.operate(Uid(1), 1, &redraw(), &catalog, now);

        room.tick(&catalog, &AiTrees::default(), now);
        room.tick(
            &catalog,
            &AiTrees::default(),
            now + Duration::from_millis(999),
        );
        assert_eq!(room.ops.len(), 1);
        let moved = room.tick(&catalog, &AiTrees::default(), now + Duration::from_secs(1));

        assert!(matches!(
            room.ops[1],
            (Controller::B, Operation::Redraw { .. })
        ));
        assert_eq!(notify_seqs(&moved, 1), [3]);
    }

    #[test]
    fn an_ai_seat_waits_its_rules_think_time_for_the_wait() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut new = new_room([player(1), Seat::Ai { deck: DeckId(7) }]);
        new.times.ai_think = ThinkTimes::Rule(GcgRuleAiRow {
            rule_id: TestCatalog::RULE.0,
            swap_think_secs: [3, 3],
            ..GcgRuleAiRow::default()
        });
        let mut room = Room::create(new, &catalog, now).unwrap();
        room.init_finished(Uid(1), &catalog, now);
        room.operate(Uid(1), 1, &redraw(), &catalog, now);
        let trees = AiTrees::default();

        room.tick(&catalog, &trees, now);
        room.tick(&catalog, &trees, now + Duration::from_millis(2999));
        assert_eq!(room.ops.len(), 1);
        room.tick(&catalog, &trees, now + Duration::from_secs(3));

        assert!(matches!(
            room.ops[1],
            (Controller::B, Operation::Redraw { .. })
        ));
    }

    #[test]
    fn only_the_first_action_wait_of_each_round_counts_as_first() {
        let mut last = None;
        let mut first = |round, phase| first_action_of_round(&mut last, round, Some(phase));

        let waits = [
            first(1, PhaseKind::Reroll),
            first(1, PhaseKind::Action),
            first(1, PhaseKind::Action),
            first(2, PhaseKind::Reroll),
            first(2, PhaseKind::Action),
            first(2, PhaseKind::Action),
        ];

        assert_eq!(waits, [false, true, false, false, true, false]);
    }

    /// Each range at its top, where a late start shows past the rule. Every other wait none.
    fn slowest_actions() -> ThinkTimes {
        ThinkTimes::Rule(GcgRuleAiRow {
            rule_id: TestCatalog::RULE.0,
            first_action_think_secs: [5, 5],
            later_action_think_secs: [4, 4],
            ..GcgRuleAiRow::default()
        })
    }

    /// The player's default operation, as a client keeping everything and passing at once sends.
    fn players_default(room: &Room) -> Option<GCGOperation> {
        if !room.duel.awaiting().waits_for(Controller::A) {
            return None;
        }

        let wire = match room.duel.default_operation(Controller::A) {
            Operation::Redraw { .. } => redraw(),
            Operation::Reroll { .. } => {
                op(gcg_operation::Op::OpReroll(GCGOperationReroll::default()))
            }
            Operation::SelectOnStage { character, .. } => op(gcg_operation::Op::OpSelectOnStage(
                GCGOperationOnStageSelect {
                    card_guid: character.get(),
                    ..GCGOperationOnStageSelect::default()
                },
            )),
            Operation::Pass => pass(),
            other => panic!("the player never sends {other:?}"),
        };

        Some(wire)
    }

    /// An AI move, the operation before it and the wait between them.
    struct AiWait {
        phase: Option<PhaseKind>,
        after: Option<(Controller, Operation)>,
        op: Operation,
        wait: Duration,
    }

    /// Ticks the room as the shard does through `rounds` rounds, the player answering at once.
    fn ai_waits(rounds: u32) -> Vec<AiWait> {
        let catalog = CardCatalog::for_tests().build();
        let trees = AiTrees::default();
        let start = Instant::now();
        let mut new = new_room([player(1), Seat::Ai { deck: DeckId(7) }]);
        new.times.ai_think = slowest_actions();
        let mut room = Room::create(new, &catalog, start).unwrap();
        room.init_finished(Uid(1), &catalog, start);

        let mut waits = Vec::new();
        let mut last_op_at = start;
        for step in 1..10_000 {
            let now = start + crate::gcg::TICK_EVERY * step;
            let before = room.ops.len();
            let phase = PhaseKind::of(room.duel.awaiting());
            room.tick(&catalog, &trees, now);
            if let Some((_, op)) = room.ops.get(before) {
                waits.push(AiWait {
                    phase,
                    after: room.ops[..before].last().cloned(),
                    op: op.clone(),
                    wait: now - last_op_at,
                });
                last_op_at = now;
            }
            if room.duel.round() > rounds || room.outcome().is_some() {
                break;
            }

            if let Some(operation) = players_default(&room) {
                room.operate(Uid(1), step, &operation, &catalog, now);
                last_op_at = now;
            }
        }

        waits
    }

    #[test]
    fn the_ai_seats_first_action_of_a_round_is_timed_from_the_players_pass() {
        let waits = ai_waits(3);

        let first_actions: Vec<Duration> = waits
            .iter()
            .filter(|wait| wait.after == Some((Controller::A, Operation::Pass)))
            .map(|wait| wait.wait)
            .collect();

        assert!(first_actions.len() >= 2, "{first_actions:?}");
        assert!(
            first_actions
                .iter()
                .all(|wait| *wait == Duration::from_secs(5)),
            "{first_actions:?}"
        );
    }

    #[test]
    fn each_later_action_is_timed_from_the_ai_seats_own_last_move() {
        let waits = ai_waits(3);

        let later: Vec<(&Operation, Duration)> = waits
            .iter()
            .filter(|wait| wait.phase == Some(PhaseKind::Action))
            .filter(
                |wait| matches!(&wait.after, Some((Controller::B, op)) if *op != Operation::Pass),
            )
            .map(|wait| (&wait.op, wait.wait))
            .collect();

        assert!(
            later
                .iter()
                .any(|(op, _)| matches!(op, Operation::Attack { .. })),
            "{later:?}"
        );
        assert!(
            later
                .iter()
                .all(|(_, wait)| *wait == Duration::from_secs(4)),
            "{later:?}"
        );
    }

    #[test]
    fn an_action_after_the_players_forced_choice_is_timed_from_the_choice() {
        let waits = ai_waits(5);

        let after_choice: Vec<(&Operation, Duration)> = waits
            .iter()
            .filter(|wait| wait.phase == Some(PhaseKind::Action))
            .filter(|wait| {
                matches!(
                    wait.after,
                    Some((Controller::A, Operation::SelectOnStage { .. }))
                )
            })
            .map(|wait| (&wait.op, wait.wait))
            .collect();

        assert!(!after_choice.is_empty(), "the player never had to choose");
        assert!(
            after_choice
                .iter()
                .all(|(_, wait)| *wait == Duration::from_secs(4)),
            "{after_choice:?}"
        );
    }

    /// Redraws the whole hand, where the built-in default keeps it.
    const REDRAW_ALL: &str = r#"<root entry_id="main"><BehaviorTree ID="main"><Selector>
        <Sequence><Condition name="ConditionCheckIsDrawPhase"/><Action name="ActionRedraw"/>
        </Sequence></Selector></BehaviorTree></root>"#;

    #[test]
    fn an_ai_seat_plays_its_decks_tree() {
        let mut tables = CardCatalog::for_tests().tables();
        let row = GcgDeckAiRow {
            deck_id: 7,
            behavior_tree: "redraw_all".to_owned(),
            protect_priority: Vec::new(),
        };
        tables.deck_ais = Table::from_rows("deck ai", vec![row]).unwrap();
        tables.ai_trees = BTreeMap::from([("redraw_all".to_owned(), REDRAW_ALL.as_bytes().into())]);
        let catalog = CardCatalog::load(&tables).unwrap();
        let (trees, errors) = AiTrees::load(&tables, &catalog);
        assert!(errors.is_empty(), "{errors:?}");
        let now = Instant::now();
        let seats = [player(1), Seat::Ai { deck: DeckId(7) }];
        let mut room = Room::create(new_room(seats), &catalog, now).unwrap();
        room.init_finished(Uid(1), &catalog, now);
        room.operate(Uid(1), 1, &redraw(), &catalog, now);

        room.tick(&catalog, &trees, now);
        room.tick(&catalog, &trees, now + Duration::from_secs(1));

        let hand = room.duel.field(Controller::B).hand.len();
        let (who, Operation::Redraw { cards }) = &room.ops[1] else {
            panic!("{:?} is not a redraw", room.ops[1]);
        };
        assert_eq!(*who, Controller::B);
        assert_eq!(cards.len(), hand);
    }

    #[test]
    fn timer_defaults_and_ai_moves_are_logged_in_the_order_they_ran() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut new = new_room([player(1), Seat::Ai { deck: DeckId(7) }]);
        new.setup.timers = Some(open_shen_gcg_engine::PhaseTimers {
            turn_ms: 500,
            ..open_shen_gcg_engine::PhaseTimers::default()
        });
        let mut room = Room::create(new, &catalog, now).unwrap();
        room.init_finished(Uid(1), &catalog, now);

        room.tick(&catalog, &AiTrees::default(), now);
        room.tick(&catalog, &AiTrees::default(), now + Duration::from_secs(1));

        let redraw = Operation::Redraw { cards: Vec::new() };
        assert_eq!(
            room.ops[..2],
            [(Controller::A, redraw.clone()), (Controller::B, redraw)]
        );
        assert!(matches!(
            room.ops[2],
            (Controller::B, Operation::SelectOnStage { .. })
        ));
        assert_eq!(room.ops.len(), 3);
    }

    #[test]
    fn a_disconnected_player_loses_after_the_rules_disconnect_timeout() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);

        room.disconnected(Uid(2), now);
        room.tick(
            &catalog,
            &AiTrees::default(),
            now + Duration::from_secs(119),
        );
        assert!(room.outcome().is_none());
        room.tick(
            &catalog,
            &AiTrees::default(),
            now + Duration::from_secs(120),
        );

        let outcome = room.outcome().unwrap();
        assert_eq!(
            (outcome.winner, outcome.reason),
            (Some(Controller::A), EndReason::Disconnected)
        );
        let settles = room.take_settles();
        let wins: Vec<(Uid, bool)> = settles
            .iter()
            .map(|settle| (settle.uid, settle.settle.is_win))
            .collect();
        assert_eq!(wins, [(Uid(1), true), (Uid(2), false)]);
        let winners: Vec<u32> = settles.iter().map(|s| s.settle.winner_controller).collect();
        assert_eq!(winners, [1, 1]);
    }

    #[test]
    fn back_to_duel_rebinds_the_seat_to_the_new_game_server() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        room.disconnected(Uid(2), now);
        let away = room.operate(Uid(1), 1, &redraw(), &catalog, now);
        assert!(away.iter().all(|delivery| delivery.uid == Uid(1)));

        let moved = ServerId::new(9).unwrap();
        assert!(room.back(Uid(2), moved));
        assert!(!room.back(Uid(3), moved));
        let back = room.operate(Uid(2), 1, &redraw(), &catalog, now);

        let to_two = back.iter().find(|delivery| delivery.uid == Uid(2)).unwrap();
        assert_eq!(to_two.game, moved);
        assert_eq!(notify_seqs(&back, 2), [3]);
        let asked = room.ask(Uid(2), &catalog).unwrap();
        assert_eq!(asked.duel.unwrap().server_seq, 3);
    }

    fn pushed_packs(deliveries: &[Delivery], uid: u32) -> Vec<GCGMessagePack> {
        deliveries
            .iter()
            .filter(|delivery| delivery.uid == Uid(uid))
            .flat_map(|delivery| &delivery.packets)
            .filter_map(|packet| match packet {
                Packet::GCGMessagePackNotify(notify) => Some(notify.msg_pack_list.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    #[test]
    fn an_ask_after_a_reconnect_carries_every_pack_and_the_cards_shown_at_the_start() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = Room::create(new_room([player(1), player(2)]), &catalog, now).unwrap();
        room.init_finished(Uid(1), &catalog, now);
        let mut pushed = room.init_finished(Uid(2), &catalog, now);
        let started = room.ask(Uid(2), &catalog).unwrap().duel.unwrap();

        room.disconnected(Uid(2), now);
        pushed.extend(room.operate(Uid(1), 1, &redraw(), &catalog, now));
        room.back(Uid(2), ServerId::new(GAME).unwrap());
        pushed.extend(room.operate(Uid(2), 1, &redraw(), &catalog, now));
        let own = room.ask(Uid(1), &catalog).unwrap().duel.unwrap();
        let asked = room.ask(Uid(2), &catalog).unwrap().duel.unwrap();

        assert_eq!(asked.history_card_list, started.card_list);
        assert_eq!(own.history_msg_pack_list, pushed_packs(&pushed, 1));
        let history = &asked.history_msg_pack_list;
        assert_eq!(history.len(), own.history_msg_pack_list.len());
        assert!(pushed_packs(&pushed, 2).len() < history.len());
        assert_ne!(
            *history, own.history_msg_pack_list,
            "rendered for its own viewer"
        );
    }

    #[test]
    fn a_shown_card_lists_its_tags_in_client_order_live_and_when_asked() {
        let tagged =
            (0..TestCatalog::FILLER_EVENTS).fold(CardCatalog::for_tests(), |catalog, n| {
                catalog.tags(
                    TestCatalog::EVENT.0 + n,
                    &["GCG_TAG_FOOD", "GCG_TAG_SLOWLY"],
                )
            });
        let catalog = tagged.build();
        let now = Instant::now();
        let mut room = Room::create(new_room([player(1), player(2)]), &catalog, now).unwrap();
        room.init_finished(Uid(1), &catalog, now);
        let pushed = room.init_finished(Uid(2), &catalog, now);

        let asked = room.ask(Uid(1), &catalog).unwrap().duel.unwrap().card_list;
        let drawn = pushed_packs(&pushed, 1)
            .into_iter()
            .flat_map(|pack| pack.msg_list)
            .find_map(|msg| match msg.message {
                Some(gcg_message::Message::NewCard(new)) => new.card,
                _ => None,
            })
            .unwrap();

        let cryo = asked.iter().find(|card| card.id == 1101).unwrap();
        assert_eq!(cryo.tag_list, [301]);
        let in_hand = asked.iter().find(|card| card.guid == drawn.guid).unwrap();
        assert_eq!(in_hand.tag_list, [2, 101]);
        assert_eq!(drawn.tag_list, [2, 101]);
    }

    #[test]
    fn the_ask_that_starts_the_duel_carries_no_history() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = Room::create(
            new_room([player(1), Seat::Ai { deck: DeckId(7) }]),
            &catalog,
            now,
        )
        .unwrap();

        room.start_on_ask(Uid(1), &catalog, now);
        let duel = room.ask(Uid(1), &catalog).unwrap().duel.unwrap();

        assert!(duel.history_msg_pack_list.is_empty());
        assert!(duel.history_card_list.is_empty());
    }

    #[test]
    fn a_picker_back_mid_discover_is_shown_the_offer_and_can_finish_the_pick() {
        let (skill, offers) = (900_020, [900_021, 900_022]);
        let script = r#"{"name": "Test_Discover", "on_use": [{"type": "Discover",
            "cards": [900021, 900022], "offer": 2, "place": {"type": "Hand"}}]}"#;
        let catalog = offers
            .into_iter()
            .fold(CardCatalog::for_tests(), |catalog, offer| {
                catalog.card(offer, GcgCardType::Event, &[], &[])
            })
            .skill(skill, "Test_Discover", SkillTag::Passive, &[], 0)
            .script("Test_Discover", script);
        let discovering = (0..TestCatalog::FILLER_EVENTS).fold(catalog, |catalog, n| {
            let cost = [(CostKind::Unaligned, 1)];
            catalog.card(
                TestCatalog::EVENT.0 + n,
                GcgCardType::Event,
                &cost,
                &[skill],
            )
        });
        let catalog = discovering.build();

        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        let current = to_first_turn(&mut room, &catalog, now);
        let (picker, opponent) = (Uid(current.wire()), Uid(current.other().wire()));
        let play = op(gcg_operation::Op::OpPlayCard(GCGOperationPlayCard {
            cost_dice_index_list: vec![0],
            card_guid: room.duel.field(current).hand[0].get(),
            ..GCGOperationPlayCard::default()
        }));
        room.operate(picker, 4, &play, &catalog, now);
        let Awaiting::Discover { offered, .. } = room.duel.awaiting().clone() else {
            panic!("no discover wait: {:?}", room.duel.awaiting());
        };

        room.disconnected(picker, now);
        room.back(picker, ServerId::new(GAME).unwrap());
        let on_offer = |uid| -> Vec<GCGCard> {
            let duel = room.ask(uid, &catalog).unwrap().duel.unwrap();
            let offer = |card: &GCGCard| offered.iter().any(|guid| guid.get() == card.guid);
            duel.card_list.into_iter().filter(offer).collect()
        };
        let own = on_offer(picker);
        let theirs = on_offer(opponent);

        let ids: Vec<u32> = own.iter().map(|card| card.id).collect();
        assert_eq!(ids, offers);
        assert!(own.iter().all(|card| card.is_show));
        assert_eq!(theirs.len(), 2);
        assert!(theirs.iter().all(|card| card.id == 0 && !card.is_show));
        let pick = op(gcg_operation::Op::OpDiscover(GCGOperationDiscover {
            card_guid: offered[0].get(),
            ..GCGOperationDiscover::default()
        }));
        let picked = room.operate(picker, 5, &pick, &catalog, now);
        let answer = picked.iter().find_map(|delivery| delivery.answer.clone());
        assert_eq!(answer.map(|answer| answer.retcode), Some(Retcode::SUCC.0));
        assert!(!matches!(room.duel.awaiting(), Awaiting::Discover { .. }));
    }

    #[test]
    fn an_operation_from_a_seat_away_since_a_restore_is_that_player_back() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        room.disconnected(Uid(2), now);
        let moved = ServerId::new(9).unwrap();

        room.rejoin(Uid(2), Some(moved));
        room.rejoin(Uid(1), None);
        room.operate(Uid(1), 1, &redraw(), &catalog, now);
        let back = room.operate(Uid(2), 1, &redraw(), &catalog, now);

        let to_two = back.iter().find(|delivery| delivery.uid == Uid(2)).unwrap();
        assert_eq!(to_two.game, moved);
        room.tick(
            &catalog,
            &AiTrees::default(),
            now + Duration::from_secs(120),
        );
        assert!(room.outcome().is_none());
    }

    #[test]
    fn giving_up_ends_the_duel_for_the_other_side_with_give_up() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);

        room.give_up(Uid(1), &catalog, now);

        let outcome = room.outcome().unwrap();
        assert_eq!(
            (outcome.winner, outcome.reason),
            (Some(Controller::B), EndReason::GiveUp)
        );
        assert!(!room.expired(now + Duration::from_secs(59)));
        assert!(room.expired(now + Duration::from_secs(60)));
        let settle = &room.take_settles()[1].settle;
        assert_eq!(
            (settle.duel_id, settle.verify_code, settle.game_id),
            (3, 77, 1101)
        );
        assert_eq!(settle.custom_params, [9]);
        assert_eq!(settle.character_cards, [1101, 1201, 1301]);
    }

    #[test]
    fn an_endless_swarm_give_up_names_its_player_the_winner_on_the_settle_page() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut new = new_room([player(1), Seat::Ai { deck: DeckId(7) }]);
        new.meta.business = u32::try_from(GCGGameBusinessType::ACTIVITY_PVE_INFINITE.0).unwrap();
        let mut room = Room::create(new, &catalog, now).unwrap();

        room.give_up(Uid(1), &catalog, now);

        let settle = &room.take_settles()[0].settle;
        assert_eq!((settle.is_win, settle.winner_controller), (false, 1));
    }

    #[test]
    fn a_give_up_outside_endless_swarm_names_the_other_side_the_winner() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let new = new_room([player(1), Seat::Ai { deck: DeckId(7) }]);
        let mut room = Room::create(new, &catalog, now).unwrap();

        room.give_up(Uid(1), &catalog, now);

        let settle = &room.take_settles()[0].settle;
        assert_eq!((settle.is_win, settle.winner_controller), (false, 2));
    }

    fn game_over_winners(packs: &[GCGMessagePack]) -> Vec<u32> {
        packs
            .iter()
            .flat_map(|pack| &pack.msg_list)
            .filter_map(|msg| match &msg.message {
                Some(gcg_message::Message::GameOver(over)) => Some(over.win_controller_id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_endless_swarm_give_up_names_its_player_the_winner_of_the_game_over() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut new = new_room([player(1), Seat::Ai { deck: DeckId(7) }]);
        new.meta.business = u32::try_from(GCGGameBusinessType::ACTIVITY_PVE_INFINITE.0).unwrap();
        let mut room = Room::create(new, &catalog, now).unwrap();
        room.init_finished(Uid(1), &catalog, now);

        let pushed = room.give_up(Uid(1), &catalog, now);

        assert_eq!(game_over_winners(&pushed_packs(&pushed, 1)), [1]);
        let asked = room.ask(Uid(1), &catalog).unwrap().duel.unwrap();
        assert_eq!(game_over_winners(&asked.history_msg_pack_list), [1]);
    }

    #[test]
    fn a_give_up_outside_endless_swarm_names_the_other_side_the_winner_of_the_game_over() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let new = new_room([player(1), Seat::Ai { deck: DeckId(7) }]);
        let mut room = Room::create(new, &catalog, now).unwrap();
        room.init_finished(Uid(1), &catalog, now);

        let pushed = room.give_up(Uid(1), &catalog, now);

        assert_eq!(game_over_winners(&pushed_packs(&pushed, 1)), [2]);
        let asked = room.ask(Uid(1), &catalog).unwrap().duel.unwrap();
        assert_eq!(game_over_winners(&asked.history_msg_pack_list), [2]);
    }

    #[test]
    fn heartbeats_repeat_the_latest_server_seq_to_ready_players() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);

        let early = room.tick(&catalog, &AiTrees::default(), now + Duration::from_secs(9));
        let beat = room.tick(&catalog, &AiTrees::default(), now + Duration::from_secs(10));

        assert!(early.is_empty());
        let seqs: Vec<u32> = beat
            .iter()
            .flat_map(|delivery| &delivery.packets)
            .filter_map(|packet| match packet {
                Packet::GCGHeartBeatNotify(beat) => Some(beat.server_seq),
                _ => None,
            })
            .collect();
        assert_eq!(seqs, [1, 1]);
    }

    #[test]
    fn the_brief_lists_only_each_seats_characters_and_their_faces() {
        let mut setup = new_room([player(1), player(2)]).setup;
        setup.seats[1].deck = DeckList {
            characters: vec![CardId(1101), CardId(1201)],
            cards: vec![CardId(330_001)],
        };
        setup.seats[1].card_faces = BTreeMap::from([(CardId(1101), 2), (CardId(330_001), 1)]);

        assert_eq!(seat_characters(&setup)[1], [1101, 1201]);
        assert_eq!(seat_faces(&setup)[1], BTreeMap::from([(1101, 2)]));
    }
}
