//! Two-player pick drafts, hosted beside the duel rooms until both seats have picked.

use std::collections::BTreeSet;

use open_shen_proto::Packet;
use open_shen_proto::game::{
    GCGGameBusinessType, GCGPickDetailNotify, GCGPickFinishNotify, GCGPickPlayerInfo,
    GCGPickRoundInfo, GCGPickRoundInfoUpdateNotify, GCGPickSelectNotify, OnlinePlayerInfo,
    ProfilePicture,
};
use open_shen_resources::GcgTables;
use open_shen_resources::gcg_pick::{
    BUSINESS_MATCH, Below, DraftKey, PickDraft, PickRound, draw_candidates, find_rule, picked_deck,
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
    /// Every round confirmed; the duel of the picks starts.
    Finished,
    /// A seat gave up; nothing starts.
    Stopped,
}

/// A formed pick team's draft; the first player picks first and starts the duel.
#[derive(Debug)]
pub(crate) struct DraftRoom {
    draft: PickDraft,
    game_id: u32,
    match_id: u32,
    /// The seats in draft order, each `game` the server it plays on.
    players: [GcgPlayerData; 2],
}

impl DraftRoom {
    /// The match's rules over the groups the engine runs; any refusal is a closed feature.
    pub(crate) fn open(
        tables: &GcgTables,
        request: &CreateGcgDuelReq,
        playable: &BTreeSet<u32>,
        sender: ServerId,
        now_s: u32,
        below: Below<'_>,
    ) -> Result<(Self, Vec<Delivery>), Retcode> {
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
        let room = Self {
            draft,
            game_id: rule.row.game_id,
            match_id: rule.row.match_id,
            players,
        };

        let deliveries = room.to_both(&room.detail());
        Ok((room, deliveries))
    }

    /// Answers one seat's call; a refusal changes nothing and carries back what the seat holds.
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
            GcgPickAction::GIVE_UP => {
                let stop = GCGPickFinishNotify {
                    force_stop_uid: uid.0,
                    is_force_stop: true,
                    close_time: now_s,
                    ..GCGPickFinishNotify::default()
                };
                (
                    reply(Retcode::SUCC, Vec::new()),
                    self.to_both(&stop),
                    DraftState::Stopped,
                )
            }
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

    /// Picks for whoever is late once the round's time ran out; nothing before.
    pub(crate) fn expire(&mut self, now_s: u32, below: Below<'_>) -> (Vec<Delivery>, DraftState) {
        let due = self.draft.expire_at().is_some_and(|at| at <= now_s);
        if !due {
            return (Vec::new(), DraftState::Running);
        }

        self.draft.expire(now_s, below);
        (self.updates(now_s), self.state())
    }

    /// Each picked group's character and cards as a fixed deck, the first seat's game the sender.
    pub(crate) fn duel_request(&self, tables: &GcgTables) -> CreateGcgDuelReq {
        let players = self.players.iter().map(|player| {
            let picked = picked_deck(tables, self.draft.picks(Uid(player.uid)));
            GcgPlayerData {
                characters: picked.characters,
                cards: picked.cards,
                fixed_deck: true,
                ..player.clone()
            }
        });

        CreateGcgDuelReq {
            business_type: BUSINESS_MATCH,
            game_id: self.game_id,
            players: players.collect(),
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
    const NOW_S: u32 = 1_795_003_200;

    /// Match 108's draft: the first seat picks one, then the second one, from two groups.
    fn tables() -> GcgTables {
        let round = |round, picker| GcgPickRoundRow {
            round,
            picker,
            pick_num: 1,
            duration_s: None,
        };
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

    fn opened() -> (DraftRoom, Vec<Delivery>) {
        let playable = [FIRST_GROUP, SECOND_GROUP].into();
        let sender = ServerId::new(SENDER).unwrap();

        DraftRoom::open(&tables(), &request(), &playable, sender, NOW_S, &mut below).unwrap()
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
    fn a_formed_pick_team_of_two_opens_one_draft_both_seats_see_on_their_games() {
        let (room, deliveries) = opened();

        let games: Vec<(Uid, u32)> = deliveries
            .iter()
            .map(|delivery| (delivery.uid, delivery.game.get()))
            .collect();
        assert_eq!(games, [(Uid(1), SENDER), (Uid(2), OTHER_GAME)]);
        let Packet::GCGPickDetailNotify(detail) = &deliveries[1].packets[0] else {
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
        let (mut room, _) = opened();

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
        let duel = room.duel_request(&tables());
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
        let (mut room, _) = opened();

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
        let (mut room, _) = opened();

        let (_, detail, _) = room.call(&call(GcgPickAction::DETAIL, 2, &[]), NOW_S, &mut below);

        assert!(packets_of(&detail, 1).is_empty());
        assert!(matches!(
            packets_of(&detail, 2)[..],
            [Packet::GCGPickDetailNotify(_)]
        ));
    }
}
