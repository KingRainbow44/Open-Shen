//! Two-player pick drafts, hosted beside the duel rooms until both seats have picked.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_proto::Packet;
use open_shen_proto::game::{
    GCGGameBusinessType, GCGPickDetailNotify, GCGPickFinishNotify, GCGPickPlayerInfo,
    GCGPickRoundInfo, GCGPickRoundInfoUpdateNotify, GCGPickSelectNotify, OnlinePlayerInfo,
    ProfilePicture,
};
use open_shen_resources::GcgTables;
use open_shen_resources::gcg_pick::{
    BUSINESS_MATCH, Below, DraftKey, PickDraft, PickRound, add_random_cards, draw_candidates,
    find_rule, picked_deck,
};
use open_shen_transport::ServerId;
use open_shen_transport::proto::{
    CreateGcgDuelReq, GcgPickAction, GcgPickCallReq, GcgPickCallRsp, GcgPlayerData,
};
use open_shen_types::{Retcode, Uid};

use super::room::Delivery;

/// What a seat's call left the draft in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DraftState {
    Running,
    /// Every round confirmed. The duel of the picks starts.
    Finished,
    /// A seat gave up. Nothing starts.
    Stopped,
}

/// A formed pick team's draft.
///
/// The first player picks first and starts the duel.
#[derive(Debug)]
pub(crate) struct DraftRoom {
    draft: PickDraft,
    game_id: u32,
    match_id: u32,
    /// The seats in draft order, each `game` the server it plays on.
    players: [GcgPlayerData; 2],
    /// Seats gone offline since their last call.
    away: BTreeSet<Uid>,
    /// Each seat's newest login a call came from. None before its first call.
    logins: BTreeMap<Uid, u64>,
}

impl DraftRoom {
    /// The match's rules over the groups the engine runs.
    ///
    /// Any refusal is a closed feature.
    /// Sends nothing: each seat's game asks for the detail once its link is set.
    pub(crate) fn open(
        tables: &GcgTables,
        request: &CreateGcgDuelReq,
        playable: &BTreeSet<u32>,
        sender: ServerId,
        now_s: u32,
        below: Below<'_>,
    ) -> Result<Self, Retcode> {
        let [first, second] = request.players.as_slice() else {
            return Err(Retcode::FEATURE_CLOSED);
        };

        let key = DraftKey::Match {
            match_id: request.pick_match_id,
            game_id: request.game_id,
        };
        let rule = find_rule(tables, key, playable).map_err(|_| Retcode::FEATURE_CLOSED)?;
        // Multi starts only `MATCH` duels from a draft, so a row naming another business is closed.
        if rule.row.business_type != BUSINESS_MATCH {
            return Err(Retcode::FEATURE_CLOSED);
        }

        let players = [first, second].map(|player| GcgPlayerData {
            game: if player.game == 0 {
                sender.get()
            } else {
                player.game
            },
            ..player.clone()
        });
        let seats = players.each_ref().map(|player| Uid(player.uid));
        let candidates = draw_candidates(&rule.pool, rule.row.candidates.count, below);
        let mut draft = PickDraft::new(rule.row.rounds, candidates, seats, now_s, below);
        draft.take_updates();

        Ok(Self {
            draft,
            game_id: rule.row.game_id,
            match_id: rule.row.match_id,
            players,
            away: BTreeSet::new(),
            logins: BTreeMap::new(),
        })
    }

    /// Answers one seat's call.
    ///
    /// A refusal changes nothing and carries back what the seat holds.
    pub(crate) fn call(
        &mut self,
        request: &GcgPickCallReq,
        now_s: u32,
        below: Below<'_>,
    ) -> (GcgPickCallRsp, Vec<Delivery>, DraftState) {
        let uid = Uid(request.uid);
        if !self.draft.seats().contains(&uid) {
            let rsp = reply(Retcode::GCG_PICK_BACK_NO_GAME, request.list.clone());
            return (rsp, Vec::new(), DraftState::Running);
        }

        self.away.remove(&uid);
        match request.action {
            GcgPickAction::SELECT => self.select(uid, &request.list),
            GcgPickAction::CONFIRM => self.confirm(uid, &request.list, now_s, below),
            GcgPickAction::DETAIL => {
                let detail = self.to_seat(uid, &self.detail());
                (
                    reply(Retcode::SUCC, Vec::new()),
                    detail,
                    DraftState::Running,
                )
            }
            GcgPickAction::GIVE_UP => (
                reply(Retcode::SUCC, Vec::new()),
                self.stop(Some(uid), now_s),
                DraftState::Stopped,
            ),
            GcgPickAction::REJOIN => (
                reply(Retcode::SUCC, Vec::new()),
                Vec::new(),
                DraftState::Running,
            ),
            _ => {
                let rsp = reply(Retcode::FAIL, request.list.clone());
                (rsp, Vec::new(), DraftState::Running)
            }
        }
    }

    fn select(&mut self, uid: Uid, list: &[u32]) -> (GcgPickCallRsp, Vec<Delivery>, DraftState) {
        if let Err(refusal) = self.draft.select(uid, list) {
            let rsp = reply(refusal.retcode(), self.draft.held_list(uid));
            return (rsp, Vec::new(), DraftState::Running);
        }

        let shown = GCGPickSelectNotify {
            cur_pick_list: list.to_vec(),
            uid: uid.0,
            ..GCGPickSelectNotify::default()
        };
        let other = self.draft.humans().find(|&seat| seat != uid);
        let deliveries = other.map_or_else(Vec::new, |other| self.to_seat(other, &shown));

        (
            reply(Retcode::SUCC, list.to_vec()),
            deliveries,
            DraftState::Running,
        )
    }

    fn confirm(
        &mut self,
        uid: Uid,
        list: &[u32],
        now_s: u32,
        below: Below<'_>,
    ) -> (GcgPickCallRsp, Vec<Delivery>, DraftState) {
        let rsp = match self.draft.confirm(uid, list, now_s, below) {
            Ok(_) => reply(Retcode::SUCC, list.to_vec()),
            Err(refusal) => reply(refusal.retcode(), list.to_vec()),
        };

        (rsp, self.updates(now_s), self.state())
    }

    /// Picks for whoever is late once the round's time ran out. Nothing before.
    pub(crate) fn expire(&mut self, now_s: u32, below: Below<'_>) -> (Vec<Delivery>, DraftState) {
        let due = self.draft.expire_at().is_some_and(|at| at <= now_s);
        if !due {
            return (Vec::new(), DraftState::Running);
        }

        self.draft.expire(now_s, below);

        (self.updates(now_s), self.state())
    }

    /// The force stop for both seats, `by` none when multi stopped the draft itself.
    pub(crate) fn stop(&self, by: Option<Uid>, now_s: u32) -> Vec<Delivery> {
        let stop = GCGPickFinishNotify {
            force_stop_uid: by.map_or(0, |uid| uid.0),
            is_force_stop: true,
            close_time: now_s,
            ..GCGPickFinishNotify::default()
        };

        self.to_both(&stop)
    }

    /// A relog may move a seat to another server.
    ///
    /// An older login's late call or a stranger cannot.
    pub(crate) fn seat_on(&mut self, uid: Uid, game: ServerId, login_epoch: u64) {
        let Some(seat) = self.players.iter_mut().find(|player| player.uid == uid.0) else {
            return;
        };

        if self
            .logins
            .get(&uid)
            .is_some_and(|&newest| login_epoch < newest)
        {
            return;
        }

        seat.game = game.get();
        self.logins.insert(uid, login_epoch);
    }

    /// An older login's offline notice, landing after the relog's call, leaves the seat in.
    pub(crate) fn disconnected(&mut self, uid: Uid, login_epoch: u64) {
        let older = self
            .logins
            .get(&uid)
            .is_some_and(|&newest| login_epoch < newest);
        if self.draft.seats().contains(&uid) && !older {
            self.away.insert(uid);
        }
    }

    /// No seat is left to call, so nothing would ever move the draft on.
    pub(crate) fn is_abandoned(&self) -> bool {
        self.draft.humans().all(|uid| self.away.contains(&uid))
    }

    /// Each seat's picks and random shown cards as a fixed deck, the first seat's game the sender.
    pub(crate) fn duel_request(&self, tables: &GcgTables, below: Below<'_>) -> CreateGcgDuelReq {
        let shown = self.draft.candidate_ids();
        let mut players = Vec::new();

        for player in &self.players {
            let mut picked = picked_deck(tables, self.draft.picks(Uid(player.uid)));
            add_random_cards(&mut picked, tables, &shown, below);
            players.push(GcgPlayerData {
                characters: picked.characters,
                cards: picked.cards,
                fixed_deck: true,
                ..player.clone()
            });
        }

        CreateGcgDuelReq {
            business_type: BUSINESS_MATCH,
            game_id: self.game_id,
            players,
            ..CreateGcgDuelReq::default()
        }
    }

    /// Where each seat plays, in draft order.
    pub(crate) fn seats(&self) -> [(Uid, Option<ServerId>); 2] {
        self.players
            .each_ref()
            .map(|player| (Uid(player.uid), ServerId::new(player.game)))
    }

    fn state(&self) -> DraftState {
        if self.draft.is_finished() {
            DraftState::Finished
        } else {
            DraftState::Running
        }
    }

    /// The round updates since the last call, then the finish once every round is in.
    fn updates(&mut self, now_s: u32) -> Vec<Delivery> {
        let mut deliveries = Vec::new();

        for round in self.draft.take_updates() {
            let update = GCGPickRoundInfoUpdateNotify {
                round_info: Some(round_info(round)),
                ..GCGPickRoundInfoUpdateNotify::default()
            };
            deliveries.extend(self.to_both(&update));
        }

        if self.draft.is_finished() {
            let finish = GCGPickFinishNotify {
                close_time: now_s,
                ..GCGPickFinishNotify::default()
            };
            deliveries.extend(self.to_both(&finish));
        }

        deliveries
    }

    /// The 7.2 client tells its own card from the other's by `uid`.
    fn detail(&self) -> GCGPickDetailNotify {
        let [first_hand, _] = self.draft.seats();

        GCGPickDetailNotify {
            round_info: Some(round_info(self.draft.round_info())),
            candidate_pick_list: self.draft.candidate_ids(),
            game_id: self.game_id,
            match_id: self.match_id,
            first_hand_uid: first_hand.0,
            business_type: GCGGameBusinessType::MATCH,
            player_info_list: self.players.iter().map(player_card).collect(),
            ..GCGPickDetailNotify::default()
        }
    }

    fn to_both(&self, message: &(impl Clone + Into<Packet>)) -> Vec<Delivery> {
        let seats = self.draft.humans();
        seats.flat_map(|uid| self.to_seat(uid, message)).collect()
    }

    /// Nothing for a seat whose game is unknown.
    fn to_seat(&self, uid: Uid, message: &(impl Clone + Into<Packet>)) -> Vec<Delivery> {
        let player = self.players.iter().find(|player| player.uid == uid.0);
        let game = player.and_then(|player| ServerId::new(player.game));

        game.map(|game| Delivery {
            uid,
            game,
            packets: vec![message.clone().into()],
            answer: None,
        })
        .into_iter()
        .collect()
    }
}

fn reply(retcode: Retcode, list: Vec<u32>) -> GcgPickCallRsp {
    GcgPickCallRsp {
        retcode: retcode.0,
        list,
        ..GcgPickCallRsp::default()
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

fn player_card(player: &GcgPlayerData) -> OnlinePlayerInfo {
    let picture = ProfilePicture {
        avatar_id: player.head_avatar_id,
        costume_id: player.head_costume_id,
        ..ProfilePicture::default()
    };

    OnlinePlayerInfo {
        uid: player.uid,
        nickname: player.nickname.clone(),
        profile_picture: Some(picture),
        ..OnlinePlayerInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        GcgPickCandidates, GcgPickDraftRow, GcgPickGroupRow, GcgPickRoundRow, GcgPickSource,
        GcgPicker, Table,
    };

    use super::*;

    const MATCH: u32 = 108;
    const GAME: u32 = 24;
    const FIRST_GROUP: u32 = 171_101;
    const SECOND_GROUP: u32 = 171_102;
    const SENDER: u32 = 4;
    const OTHER_GAME: u32 = 5;
    const MOVED_GAME: u32 = 6;
    const NOW_S: u32 = 1_795_003_200;

    const ROUND_S: u32 = 30;
    const WIKI_MATCH: u32 = 109;

    fn tables() -> GcgTables {
        tables_timed(None)
    }

    /// Match 108's draft: the first seat picks one, then the second one, from two groups.
    fn tables_timed(duration_s: Option<u32>) -> GcgTables {
        let round = |round, picker| GcgPickRoundRow { round, picker, pick_num: 1, duration_s };
        let draft = GcgPickDraftRow {
            business_type: BUSINESS_MATCH,
            game_id: GAME,
            match_id: MATCH,
            rounds: vec![round(1, GcgPicker::First), round(2, GcgPicker::Second)],
            candidates: GcgPickCandidates {
                source: GcgPickSource::PickGroup,
                count: 2,
                seen: Vec::new(),
            },
            drafts: 1,
        };
        let group = |id, character_id, card| GcgPickGroupRow {
            id,
            character_id,
            cards: vec![card],
            weight: 100,
        };
        let groups = vec![
            group(FIRST_GROUP, 1101, 311_101),
            group(SECOND_GROUP, 1102, 311_102),
        ];
        GcgTables {
            pick_drafts: Table::from_rows("drafts", vec![draft]).unwrap(),
            pick_groups: Table::from_rows("groups", groups).unwrap(),
            ..GcgTables::default()
        }
    }

    fn request() -> CreateGcgDuelReq {
        let player = |uid, game, nickname: &str| GcgPlayerData {
            uid,
            game,
            nickname: nickname.to_owned(),
            characters: vec![1301],
            cards: vec![330_001],
            ..GcgPlayerData::default()
        };

        CreateGcgDuelReq {
            game_id: GAME,
            players: vec![player(1, 0, "first"), player(2, OTHER_GAME, "second")],
            pick_match_id: MATCH,
            ..CreateGcgDuelReq::default()
        }
    }

    fn below(bound: u32) -> u32 {
        bound / 2
    }

    fn opened() -> DraftRoom {
        opened_with(&tables(), &request())
    }

    fn opened_with(tables: &GcgTables, request: &CreateGcgDuelReq) -> DraftRoom {
        let playable = tables.pick_groups.iter().map(|group| group.id).collect();
        let sender = ServerId::new(SENDER).unwrap();

        DraftRoom::open(tables, request, &playable, sender, NOW_S, &mut below).unwrap()
    }

    fn call(action: GcgPickAction, uid: u32, list: &[u32]) -> GcgPickCallReq {
        GcgPickCallReq {
            draft_id: 9,
            uid,
            action,
            list: list.to_vec(),
            ..GcgPickCallReq::default()
        }
    }

    fn packets_of(deliveries: &[Delivery], uid: u32) -> Vec<Packet> {
        deliveries
            .iter()
            .filter(|delivery| delivery.uid == Uid(uid))
            .flat_map(|delivery| delivery.packets.clone())
            .collect()
    }

    #[test]
    fn a_formed_pick_team_of_two_opens_one_draft_each_seat_asks_for_on_its_game() {
        let mut room = opened();

        let (_, deliveries, _) = room.call(&call(GcgPickAction::DETAIL, 2, &[]), NOW_S, &mut below);

        let games: Vec<(Uid, u32)> = deliveries
            .iter()
            .map(|delivery| (delivery.uid, delivery.game.get()))
            .collect();
        assert_eq!(games, [(Uid(2), OTHER_GAME)]);
        let Packet::GCGPickDetailNotify(detail) = &deliveries[0].packets[0] else {
            panic!("the draft opens on its detail");
        };
        assert_eq!(detail.first_hand_uid, 1);
        assert_eq!(
            (detail.match_id, detail.game_id, detail.business_type),
            (MATCH, GAME, GCGGameBusinessType::MATCH)
        );
        assert_eq!(detail.candidate_pick_list, [FIRST_GROUP, SECOND_GROUP]);
        let names: Vec<&str> = detail
            .player_info_list
            .iter()
            .map(|card| card.nickname.as_str())
            .collect();
        assert_eq!(names, ["first", "second"]);
        assert_eq!(room.seats()[0].1, ServerId::new(SENDER));
    }

    #[test]
    fn two_seats_pick_in_turn_and_the_finish_names_each_seat_s_picked_deck() {
        let mut room = opened();

        let (early, ..) = room.call(
            &call(GcgPickAction::SELECT, 2, &[SECOND_GROUP]),
            NOW_S,
            &mut below,
        );
        let (selected, shown, _) = room.call(
            &call(GcgPickAction::SELECT, 1, &[FIRST_GROUP]),
            NOW_S,
            &mut below,
        );
        let (first, first_updates, first_state) = room.call(
            &call(GcgPickAction::CONFIRM, 1, &[FIRST_GROUP]),
            NOW_S,
            &mut below,
        );
        let (second, last_updates, last_state) = room.call(
            &call(GcgPickAction::CONFIRM, 2, &[SECOND_GROUP]),
            NOW_S,
            &mut below,
        );

        assert_eq!(Retcode(early.retcode), Retcode::GCG_PICK_CUR_UID_NOT_MATCH);
        assert_eq!(Retcode(selected.retcode), Retcode::SUCC);
        assert!(packets_of(&shown, 1).is_empty());
        assert!(matches!(
            packets_of(&shown, 2)[..],
            [Packet::GCGPickSelectNotify(_)]
        ));
        assert_eq!(
            (Retcode(first.retcode), first_state),
            (Retcode::SUCC, DraftState::Running)
        );
        assert_eq!(packets_of(&first_updates, 2).len(), 1);
        assert_eq!(
            (Retcode(second.retcode), last_state),
            (Retcode::SUCC, DraftState::Finished)
        );
        assert!(matches!(
            packets_of(&last_updates, 1)[..],
            [
                Packet::GCGPickRoundInfoUpdateNotify(_),
                Packet::GCGPickFinishNotify(_)
            ]
        ));
        let duel = room.duel_request(&tables(), &mut below);
        let decks: Vec<(u32, Vec<u32>, Vec<u32>, bool)> = duel
            .players
            .iter()
            .map(|player| {
                let (characters, cards) = (player.characters.clone(), player.cards.clone());
                (player.uid, characters, cards, player.fixed_deck)
            })
            .collect();
        assert_eq!(
            decks,
            [
                (1, vec![1101], vec![311_101], true),
                (2, vec![1102], vec![311_102], true),
            ]
        );
        assert_eq!((duel.business_type, duel.game_id), (BUSINESS_MATCH, GAME));
    }

    #[test]
    fn a_give_up_stops_the_draft_for_both_seats_and_a_stranger_has_no_game() {
        let mut room = opened();

        let (stranger, ..) = room.call(&call(GcgPickAction::SELECT, 3, &[0]), NOW_S, &mut below);
        let (_, stops, state) = room.call(&call(GcgPickAction::GIVE_UP, 2, &[]), NOW_S, &mut below);

        assert_eq!(Retcode(stranger.retcode), Retcode::GCG_PICK_BACK_NO_GAME);
        assert_eq!(state, DraftState::Stopped);
        for uid in [1, 2] {
            let [Packet::GCGPickFinishNotify(stop)] = &packets_of(&stops, uid)[..] else {
                panic!("{uid} hears the stop");
            };
            assert!(stop.is_force_stop);
            assert_eq!(stop.force_stop_uid, 2);
        }
    }

    #[test]
    fn a_detail_call_resends_the_detail_to_its_seat_only() {
        let mut room = opened();

        let (_, detail, _) = room.call(&call(GcgPickAction::DETAIL, 2, &[]), NOW_S, &mut below);

        assert!(packets_of(&detail, 1).is_empty());
        assert!(matches!(
            packets_of(&detail, 2)[..],
            [Packet::GCGPickDetailNotify(_)]
        ));
    }

    #[test]
    fn a_seat_back_on_another_game_hears_the_draft_there_and_a_stranger_moves_nothing() {
        let mut room = opened();
        let moved = ServerId::new(MOVED_GAME).unwrap();

        room.seat_on(Uid(2), moved, 0);
        room.seat_on(Uid(3), moved, 0);
        let (_, detail, _) = room.call(&call(GcgPickAction::DETAIL, 2, &[]), NOW_S, &mut below);

        let games: Vec<(Uid, u32)> = detail
            .iter()
            .map(|delivery| (delivery.uid, delivery.game.get()))
            .collect();
        assert_eq!(games, [(Uid(2), MOVED_GAME)]);
        let seats = room.seats();
        assert_eq!(
            seats,
            [(Uid(1), ServerId::new(SENDER)), (Uid(2), Some(moved))]
        );
    }

    #[test]
    fn a_round_past_its_time_picks_for_the_late_seat_and_nothing_before() {
        let mut room = opened_with(&tables_timed(Some(ROUND_S)), &request());

        let (early, early_state) = room.expire(NOW_S + ROUND_S - 1, &mut below);
        let (late, late_state) = room.expire(NOW_S + ROUND_S, &mut below);

        assert!(early.is_empty());
        assert_eq!(early_state, DraftState::Running);
        assert_eq!(late_state, DraftState::Running);
        let [Packet::GCGPickRoundInfoUpdateNotify(update)] = &packets_of(&late, 2)[..] else {
            panic!("the other seat hears the round end");
        };
        let round = update.round_info.as_ref().unwrap();
        assert_eq!((round.round, round.cur_uid), (2, 2));
        assert_eq!(round.player_pick_info_list[0].pick_list.len(), 1);
    }

    #[test]
    fn two_late_rounds_finish_the_draft_on_expiry() {
        let mut room = opened_with(&tables_timed(Some(ROUND_S)), &request());

        room.expire(NOW_S + ROUND_S, &mut below);
        let (last, state) = room.expire(NOW_S + 2 * ROUND_S, &mut below);

        assert_eq!(state, DraftState::Finished);
        assert!(matches!(
            packets_of(&last, 1)[..],
            [
                Packet::GCGPickRoundInfoUpdateNotify(_),
                Packet::GCGPickFinishNotify(_)
            ]
        ));
    }

    /// Six groups of six characters in edition block 171, and no overlay row.
    fn wiki_tables() -> GcgTables {
        let group = |index: u32| GcgPickGroupRow {
            id: FIRST_GROUP + index,
            character_id: 1101 + index,
            cards: vec![311_101 + index],
            weight: 100,
        };

        let mut tables = GcgTables {
            pick_groups: Table::from_rows("groups", (0..6).map(group).collect()).unwrap(),
            ..GcgTables::default()
        };
        tables.limits.copy_limit = 2;
        tables
    }

    #[test]
    fn the_wiki_draft_runs_first_one_second_two_first_two_second_one() {
        let mut request = request();
        request.pick_match_id = WIKI_MATCH;
        let mut room = opened_with(&wiki_tables(), &request);
        let candidates = room.detail().candidate_pick_list;
        let turns = [(1, 2, 0..1), (2, 1, 1..3), (1, 2, 3..5), (2, 1, 5..6)];

        let mut states = Vec::new();
        for (uid, other, picks) in turns {
            let confirm = |uid| call(GcgPickAction::CONFIRM, uid, &candidates[picks.clone()]);
            let (early, ..) = room.call(&confirm(other), NOW_S, &mut below);
            let (rsp, _, state) = room.call(&confirm(uid), NOW_S, &mut below);
            states.push((Retcode(early.retcode), Retcode(rsp.retcode), state));
        }

        let not_yours = Retcode::GCG_PICK_CUR_UID_NOT_MATCH;
        let running = (not_yours, Retcode::SUCC, DraftState::Running);
        let finished = (not_yours, Retcode::SUCC, DraftState::Finished);
        assert_eq!(states, [running, running, running, finished]);
        let duel = room.duel_request(&wiki_tables(), &mut below);
        let sizes: Vec<(usize, usize)> = duel
            .players
            .iter()
            .map(|player| (player.characters.len(), player.cards.len()))
            .collect();
        assert_eq!(sizes, [(3, 12), (3, 12)]);
        let every_shown_card_twice: Vec<u32> =
            (311_101..311_107).flat_map(|card| [card, card]).collect();
        for player in &duel.players {
            let mut cards = player.cards.clone();
            cards.sort_unstable();
            assert_eq!(cards, every_shown_card_twice);
        }
    }

    #[test]
    fn a_rejoin_answers_success_and_delivers_nothing() {
        let mut room = opened();

        let (rsp, deliveries, state) =
            room.call(&call(GcgPickAction::REJOIN, 2, &[]), NOW_S, &mut below);

        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        assert!(deliveries.is_empty());
        assert_eq!(state, DraftState::Running);
    }

    #[test]
    fn an_older_login_s_call_or_offline_neither_moves_a_relogged_seat_back_nor_parts_it() {
        let mut room = opened();
        let old = ServerId::new(SENDER).unwrap();
        let moved = ServerId::new(MOVED_GAME).unwrap();

        room.seat_on(Uid(2), moved, 8);
        room.seat_on(Uid(2), old, 7);
        room.disconnected(Uid(1), 0);
        room.disconnected(Uid(2), 7);

        assert_eq!(room.seats()[1], (Uid(2), Some(moved)));
        assert!(!room.is_abandoned());
        room.disconnected(Uid(2), 8);
        assert!(room.is_abandoned());
    }

    #[test]
    fn a_draft_is_abandoned_only_while_both_seats_are_away() {
        let mut room = opened();

        room.disconnected(Uid(1), 0);
        let one_away = room.is_abandoned();
        room.disconnected(Uid(3), 0);
        room.disconnected(Uid(2), 0);
        let both_away = room.is_abandoned();
        room.call(&call(GcgPickAction::DETAIL, 1, &[]), NOW_S, &mut below);

        assert!(!one_away);
        assert!(both_away);
        assert!(!room.is_abandoned(), "a call brings its seat back");
    }
}
