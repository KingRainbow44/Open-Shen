use std::num::NonZeroU32;
use std::time::Instant;

use open_shen_gcg_engine::proto::{DuelSetupBin, OperationBin};
use open_shen_gcg_engine::{
    CardCatalog, Controller, DeckId, DuelSetup, EndReason, Operation, StoreError,
};
use open_shen_protobuf::{DecodeError, Message};
use open_shen_transport::ServerId;
use open_shen_transport::proto::{GcgDuelChallenge, GcgDuelStats, GcgSettle};
use open_shen_types::Uid;
use tracing::error;

use super::room::{
    DuelId, Link, NewRoom, ReplayError, Room, RoomTimes, Seat, Settle, VerifyCode, shown_winner,
};
use super::wire::{RoomMeta, SeatShow};
use crate::proto::{OpBin, RoomBin, SeatBin, SettleBin};

#[derive(Debug, thiserror::Error)]
pub(crate) enum RestoreError {
    #[error("stored under rules {stored:#x}, running {running:#x}")]
    Fingerprint { stored: u64, running: u64 },
    #[error("decode: {0}")]
    Decode(#[from] DecodeError),
    #[error("store: {0}")]
    Store(#[from] StoreError),
    #[error("{0}")]
    Invalid(&'static str),
    #[error("replay: {0}")]
    Replay(#[from] ReplayError),
}

pub(crate) fn room_bin(room: &Room) -> RoomBin {
    let ops = room
        .ops
        .iter()
        .map(|(controller, op)| OpBin {
            controller: controller.wire(),
            op: op.to_bin().encode_to_vec(),
            ..OpBin::default()
        })
        .collect();
    let seats = Controller::ALL
        .into_iter()
        .map(|controller| {
            seat_bin(
                &room.seats[controller.index()],
                &room.meta.seats[controller.index()],
            )
        })
        .collect();

    RoomBin {
        duel_id: room.id.0.get(),
        verify_code: room.verify.0,
        business_type: room.meta.business,
        game_id: room.meta.game_id,
        custom_params: room.custom_params.clone(),
        setup: room.setup.to_bin().encode_to_vec(),
        seed: room.seed,
        seats,
        ops,
        server_seq: room.server_seq.to_vec(),
        started_at_ms: room.meta.epoch_ms,
        rules_fingerprint: room.rules_fingerprint,
        ..RoomBin::default()
    }
}

fn seat_bin(seat: &Seat, show: &SeatShow) -> SeatBin {
    let (uid, game, ai_deck) = match seat {
        Seat::Player { uid, game, .. } => (uid.0, game.get(), 0),
        Seat::Ai { deck } => (0, 0, deck.0),
    };

    SeatBin {
        uid,
        game,
        ai_deck,
        nickname: show.nickname.clone(),
        head_avatar_id: show.head_avatar_id,
        head_costume_id: show.head_costume_id,
        forbid_finish_challenges: show.forbid_finish_challenges.clone(),
        challenges: show.challenges.iter().map(Message::encode_to_vec).collect(),
        ..SeatBin::default()
    }
}

/// What a stored room comes back as at start.
#[derive(Debug)]
pub(crate) enum Restored {
    Room(Box<Room>),
    /// A finished room's settles not yet queued, appended again as they were computed.
    Settles(Vec<Settle>),
}

/// A finished room's snapshot: only the settles still to queue.
pub(crate) fn pending_bin(id: DuelId, settles: &[Settle]) -> RoomBin {
    let pending_settles = settles
        .iter()
        .map(|Settle { uid, settle }| SettleBin {
            uid: uid.0,
            settle: settle.encode_to_vec(),
            ..SettleBin::default()
        })
        .collect();

    RoomBin {
        duel_id: id.0.get(),
        pending_settles,
        ..RoomBin::default()
    }
}

/// Replays `bin` under the running catalog, every player away from `now`, unless it has settles.
pub(crate) fn restore(
    bin: RoomBin,
    catalog: &CardCatalog,
    times_for: impl Fn(&DuelSetup) -> RoomTimes,
    epoch_ms: u64,
    now: Instant,
) -> Result<Restored, RestoreError> {
    if !bin.pending_settles.is_empty() {
        return Ok(Restored::Settles(pending_settles(&bin.pending_settles)));
    }

    let running = catalog.fingerprint();
    if bin.rules_fingerprint != running {
        return Err(RestoreError::Fingerprint {
            stored: bin.rules_fingerprint,
            running,
        });
    }

    let id = NonZeroU32::new(bin.duel_id).ok_or(RestoreError::Invalid("duel id 0"))?;
    let setup = DuelSetup::from_bin(DuelSetupBin::decode(bin.setup.as_slice())?)?;
    let [first, second]: [SeatBin; 2] = bin
        .seats
        .try_into()
        .map_err(|_| RestoreError::Invalid("a room has two seats"))?;
    let shows = [show(&first), show(&second)];
    let seats = [seat(&first)?, seat(&second)?];
    let server_seq: [u32; 2] = bin
        .server_seq
        .try_into()
        .map_err(|_| RestoreError::Invalid("one server seq per seat"))?;
    let mut ops = Vec::with_capacity(bin.ops.len());
    for logged in bin.ops {
        let controller =
            Controller::from_wire(logged.controller).ok_or(RestoreError::Invalid("controller"))?;
        let op = Operation::from_bin(OperationBin::decode(logged.op.as_slice())?)?;
        ops.push((controller, op));
    }

    let new = NewRoom {
        id: DuelId(id),
        verify: VerifyCode(bin.verify_code),
        meta: RoomMeta {
            duel_id: bin.duel_id,
            verify_code: bin.verify_code,
            business: bin.business_type,
            game_id: bin.game_id,
            seats: shows,
            epoch_ms,
        },
        custom_params: bin.custom_params,
        times: times_for(&setup),
        setup,
        seats,
        seed: bin.seed,
    };
    let room = Room::replayed(new, ops, server_seq, catalog, now)?;
    Ok(Restored::Room(Box::new(room)))
}

/// A room that cannot be replayed ends for its players with no winner, as a disconnect.
pub(crate) fn failed_settles(bin: &RoomBin) -> Vec<Settle> {
    bin.seats
        .iter()
        .zip(Controller::ALL)
        .filter(|(seat, _)| seat.uid != 0)
        .map(|(seat, controller)| Settle {
            uid: Uid(seat.uid),
            settle: GcgSettle {
                duel_id: bin.duel_id,
                verify_code: bin.verify_code,
                business_type: bin.business_type,
                game_id: bin.game_id,
                end_reason: EndReason::Disconnected.wire(),
                custom_params: bin.custom_params.clone(),
                stats: Some(GcgDuelStats::default()),
                winner_controller: shown_winner(bin.business_type, None, controller)
                    .map_or(0, Controller::wire),
                forbid_finish_challenges: seat.forbid_finish_challenges.clone(),
                ..GcgSettle::default()
            },
        })
        .collect()
}

/// Skips an undecodable settle alone, so it cannot take its room's other seats down with it.
fn pending_settles(bins: &[SettleBin]) -> Vec<Settle> {
    let mut settles = Vec::with_capacity(bins.len());
    for bin in bins {
        match GcgSettle::decode(bin.settle.as_slice()) {
            Ok(settle) => settles.push(Settle {
                uid: Uid(bin.uid),
                settle,
            }),
            Err(error) => error!("stored card game settle for {} dropped: {error}", bin.uid),
        }
    }

    settles
}

fn seat(bin: &SeatBin) -> Result<Seat, RestoreError> {
    if bin.uid == 0 {
        return Ok(Seat::Ai {
            deck: DeckId(bin.ai_deck),
        });
    }

    let game = ServerId::new(bin.game).ok_or(RestoreError::Invalid("a player seat's game"))?;
    Ok(Seat::Player {
        uid: Uid(bin.uid),
        game,
        link: Link::Loading,
    })
}

fn show(bin: &SeatBin) -> SeatShow {
    SeatShow {
        uid: bin.uid,
        nickname: bin.nickname.clone(),
        head_avatar_id: bin.head_avatar_id,
        head_costume_id: bin.head_costume_id,
        forbid_finish_challenges: bin.forbid_finish_challenges.clone(),
        challenges: challenges(&bin.challenges),
    }
}

/// Skips an undecodable challenge alone; the duel goes on without showing it.
fn challenges(bins: &[Vec<u8>]) -> Vec<GcgDuelChallenge> {
    let mut challenges = Vec::with_capacity(bins.len());
    for bin in bins {
        match GcgDuelChallenge::decode(bin.as_slice()) {
            Ok(challenge) => challenges.push(challenge),
            Err(error) => error!("stored card game challenge dropped: {error}"),
        }
    }

    challenges
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_gcg_engine::{CardCatalog, TestCatalog};
    use open_shen_proto::game::GCGGameBusinessType;

    use super::*;
    use crate::gcg::room::tests::{gm_hp, pvp, redraw, round_challenge, times};

    fn restored(
        bin: RoomBin,
        catalog: &CardCatalog,
        now: Instant,
    ) -> Result<Restored, RestoreError> {
        restore(bin, catalog, |_| times(), 2_000_000, now)
    }

    fn replay(bin: RoomBin, catalog: &CardCatalog, now: Instant) -> Result<Room, RestoreError> {
        restored(bin, catalog, now).map(|restored| match restored {
            Restored::Room(room) => *room,
            Restored::Settles(settles) => panic!("settled instead of replayed: {settles:?}"),
        })
    }

    fn given_up(catalog: &CardCatalog, now: Instant) -> (Room, Vec<Settle>) {
        let mut room = pvp(catalog, now);
        room.give_up(Uid(1), catalog, now);
        let settles = room.take_settles();
        (room, settles)
    }

    #[test]
    fn pending_settles_survive_a_snapshot_round_trip() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let (room, settles) = given_up(&catalog, now);
        let stored = pending_bin(room.id, &settles).encode_to_vec();

        let decoded = RoomBin::decode(stored.as_slice()).unwrap();
        let restored = restored(decoded, &catalog, now);

        let Ok(Restored::Settles(pending)) = restored else {
            panic!("expected the stored settles, got {restored:?}");
        };
        assert_eq!(pending, settles);
        assert!(pending.iter().any(|settle| settle.settle.is_win));
    }

    #[test]
    fn a_snapshot_with_pending_settles_restores_them_instead_of_replaying() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let (room, settles) = given_up(&catalog, now);
        let mut bin = room_bin(&room);
        bin.pending_settles = pending_bin(room.id, &settles[1..]).pending_settles;
        bin.rules_fingerprint ^= 1;

        let restored = restored(bin, &catalog, now);

        let Ok(Restored::Settles(pending)) = restored else {
            panic!("expected the stored settle, got {restored:?}");
        };
        assert_eq!(pending, settles[1..]);
        assert_eq!(pending[0].uid, Uid(2));
        assert!(pending[0].settle.is_win);
        assert_eq!(pending[0].settle.end_reason, EndReason::GiveUp.wire());
    }

    #[test]
    fn an_undecodable_pending_settle_drops_only_itself() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let (room, settles) = given_up(&catalog, now);
        let mut bin = pending_bin(room.id, &settles);
        bin.pending_settles[0].settle = vec![0xFF];

        let restored = restored(bin, &catalog, now);

        let Ok(Restored::Settles(pending)) = restored else {
            panic!("expected the decodable settle, got {restored:?}");
        };
        assert_eq!(pending, settles[1..]);
    }

    #[test]
    fn settle_bin_encoding_matches_the_golden_bytes() {
        let settle = Settle {
            uid: Uid(2),
            settle: GcgSettle {
                duel_id: 3,
                is_win: true,
                ..GcgSettle::default()
            },
        };
        let golden = [
            0x08, 0x03, 0x6A, 0x08, 0x08, 0x02, 0x12, 0x04, 0x08, 0x03, 0x28, 0x01,
        ];

        let bin = pending_bin(DuelId(NonZeroU32::new(3).unwrap()), &[settle]);

        assert_eq!(bin.encode_to_vec(), golden);
        assert_eq!(RoomBin::decode(&golden[..]).unwrap(), bin);
    }

    #[test]
    fn a_seat_keeps_its_forbidden_challenges_into_its_settle_and_snapshot() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        room.meta.seats[0].forbid_finish_challenges = vec![13, 14];
        room.meta.seats[0].challenges = vec![round_challenge()];

        let restored = replay(room_bin(&room), &catalog, now).unwrap();
        let shown = room.ask(Uid(1), &catalog).and_then(|rsp| rsp.duel);
        room.give_up(Uid(2), &catalog, now);
        let settles = room.take_settles();

        assert_eq!(restored.meta.seats, room.meta.seats);
        assert_eq!(shown.unwrap().forbid_finish_challenge_list, [13, 14]);
        let forbidden: Vec<&[u32]> = settles
            .iter()
            .map(|settle| settle.settle.forbid_finish_challenges.as_slice())
            .collect();
        assert_eq!(forbidden, [&[13, 14][..], &[]]);
    }

    #[test]
    fn a_replayed_snapshot_reaches_the_same_state_and_server_seq() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        room.operate(Uid(1), 1, &redraw(), &catalog, now);
        room.operate(Uid(2), 1, &redraw(), &catalog, now);
        let later = now + Duration::from_secs(30);

        let restored = replay(room_bin(&room), &catalog, later).unwrap();

        assert_eq!(restored.ops, room.ops);
        assert_eq!(restored.server_seq, room.server_seq);
        for uid in [Uid(1), Uid(2)] {
            assert_eq!(restored.ask(uid, &catalog), room.ask(uid, &catalog));
        }
        assert!(restored.seats.iter().all(|seat| matches!(
            seat,
            Seat::Player { link: Link::Disconnected { since }, .. } if *since == later
        )));
    }

    #[test]
    fn a_replayed_snapshot_repeats_a_gm_change() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut room = pvp(&catalog, now);
        let id = TestCatalog::deck().characters[0].0;
        room.gm(Uid(1), &gm_hp(id, 2), &catalog, now).unwrap();

        let restored = replay(room_bin(&room), &catalog, now).unwrap();

        assert_eq!(restored.ops, room.ops);
        assert_eq!(restored.ask(Uid(1), &catalog), room.ask(Uid(1), &catalog));
    }

    #[test]
    fn a_snapshot_whose_logged_op_the_engine_refuses_settles_as_disconnected() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let room = pvp(&catalog, now);
        let mut bin = room_bin(&room);
        bin.ops.push(OpBin {
            controller: Controller::A.wire(),
            op: Operation::Pass.to_bin().encode_to_vec(),
            ..OpBin::default()
        });

        let refused = replay(bin.clone(), &catalog, now);

        assert!(
            matches!(
                refused,
                Err(RestoreError::Replay(ReplayError::Refused { index: 0, .. }))
            ),
            "{refused:?}"
        );
        let settles = failed_settles(&bin);
        let uids: Vec<Uid> = settles.iter().map(|settle| settle.uid).collect();
        assert_eq!(uids, [Uid(1), Uid(2)]);
        assert!(settles.iter().all(|settle| !settle.settle.is_win
            && settle.settle.end_reason == EndReason::Disconnected.wire()));
        assert!(
            settles
                .iter()
                .all(|settle| settle.settle.winner_controller == 0)
        );
    }

    #[test]
    fn an_endless_swarm_room_that_cannot_replay_names_its_player_the_winner() {
        let endless_swarm = GCGGameBusinessType::ACTIVITY_PVE_INFINITE.0;
        let bin = RoomBin {
            business_type: u32::try_from(endless_swarm).unwrap(),
            seats: vec![
                SeatBin {
                    uid: 1,
                    ..SeatBin::default()
                },
                SeatBin::default(),
            ],
            ..RoomBin::default()
        };

        let settles = failed_settles(&bin);

        let shown: Vec<(bool, u32)> = settles
            .iter()
            .map(|settle| (settle.settle.is_win, settle.settle.winner_controller))
            .collect();
        assert_eq!(shown, [(false, 1)]);
    }

    #[test]
    fn a_snapshot_with_another_rules_fingerprint_settles_without_replaying() {
        let catalog = CardCatalog::for_tests().build();
        let now = Instant::now();
        let mut bin = room_bin(&pvp(&catalog, now));
        bin.rules_fingerprint ^= 1;

        let refused = replay(bin, &catalog, now);

        assert!(
            matches!(refused, Err(RestoreError::Fingerprint { .. })),
            "{refused:?}"
        );
    }
}
