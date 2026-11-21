use std::num::NonZeroU32;
use std::time::Instant;

use open_shen_gcg_engine::proto::{DuelSetupBin, OperationBin};
use open_shen_gcg_engine::{
    CardCatalog, Controller, DeckId, DuelSetup, EndReason, Operation, StoreError,
};
use open_shen_protobuf::{DecodeError, Message};
use open_shen_transport::ServerId;
use open_shen_transport::proto::{GcgDuelStats, GcgSettle};
use open_shen_types::Uid;

use super::room::{DuelId, Link, NewRoom, ReplayError, Room, RoomTimes, Seat, Settle, VerifyCode};
use super::wire::{RoomMeta, SeatShow};
use crate::proto::{OpBin, RoomBin, SeatBin};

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
        ..SeatBin::default()
    }
}

/// Replays `bin` under the running catalog; every player is away from `now`.
pub(crate) fn restore(
    bin: RoomBin,
    catalog: &CardCatalog,
    times_for: impl Fn(&DuelSetup) -> RoomTimes,
    epoch_ms: u64,
    now: Instant,
) -> Result<Room, RestoreError> {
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
    Ok(Room::replayed(new, ops, server_seq, catalog, now)?)
}

/// A room that cannot be replayed ends for its players with no winner, as a disconnect.
pub(crate) fn failed_settles(bin: &RoomBin) -> Vec<Settle> {
    bin.seats
        .iter()
        .filter(|seat| seat.uid != 0)
        .map(|seat| Settle {
            uid: Uid(seat.uid),
            settle: GcgSettle {
                duel_id: bin.duel_id,
                verify_code: bin.verify_code,
                business_type: bin.business_type,
                game_id: bin.game_id,
                end_reason: EndReason::Disconnected.wire(),
                custom_params: bin.custom_params.clone(),
                stats: Some(GcgDuelStats::default()),
                ..GcgSettle::default()
            },
        })
        .collect()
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
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_gcg_engine::CardCatalog;

    use super::*;
    use crate::gcg::room::tests::{pvp, redraw, times};

    fn replay(bin: RoomBin, catalog: &CardCatalog, now: Instant) -> Result<Room, RestoreError> {
        restore(bin, catalog, |_| times(), 2_000_000, now)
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

    #[test]
    fn room_bin_encoding_matches_the_golden_bytes() {
        let bin = RoomBin {
            duel_id: 3,
            seed: 1,
            seats: vec![SeatBin {
                uid: 1,
                game: 4,
                ..SeatBin::default()
            }],
            ops: vec![OpBin {
                controller: 1,
                op: vec![0x3A, 0x00],
                ..OpBin::default()
            }],
            server_seq: vec![2, 0],
            rules_fingerprint: 5,
            ..RoomBin::default()
        };
        let golden = [
            0x08, 0x03, 0x38, 0x01, 0x42, 0x04, 0x08, 0x01, 0x10, 0x04, 0x4A, 0x06, 0x08, 0x01,
            0x12, 0x02, 0x3A, 0x00, 0x52, 0x02, 0x02, 0x00, 0x60, 0x05,
        ];

        assert_eq!(bin.encode_to_vec(), golden);
        assert_eq!(RoomBin::decode(&golden[..]).unwrap(), bin);
    }
}
