//! Client packets to the game's tunnel, game frames back to the client in its own version.

use bytes::Bytes;
use metrics::counter;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_proto::game::combat_invoke_entry::CombatData;
use open_shen_proto::{CmdId, MessageKind, Packet};
use open_shen_transport::tunnel::{FrameFlags, OutFrame, OutboundBatch, SessionId, TunnelTx};
use open_shen_types::ClientSeq;
use tracing::{debug, warn};

use crate::metrics::RAW_INVOKE_ENTRIES;
use crate::session::Flush;
use crate::session::cipher::OutboundKey;
use crate::session::inbound::ClientHead;
use crate::session::outbound::{Outbound, UNKNOWN};
use crate::throttle::Throttle;

/// A send error means the tunnel is gone as a whole.
///
/// The router's `Lost` closes the session.
pub(crate) fn to_game(tunnel: &TunnelTx, session: SessionId, packet: &Packet, head: ClientHead) {
    count_raw_invokes(packet);
    let mut batch = OutboundBatch::default();
    batch.frames(session, &[out_frame(packet, head)]);

    if let Err(error) = tunnel.send(batch) {
        static UNSENT: Throttle = Throttle::new();
        if let Some(count) = UNSENT.hit() {
            debug!("client packet not forwarded ({count} so far): {error}");
        }
    }
}

pub(crate) fn out_frame(packet: &Packet, head: ClientHead) -> OutFrame {
    OutFrame {
        sent_ms: head.sent_ms,
        rtt_ms: head.rtt_ms,
        ..OutFrame::encode(packet, head.seq)
    }
}

/// Decodes the game's base body and sends it in the client's version.
pub(crate) fn to_client(
    out: &mut Outbound<'_>,
    kind: MessageKind,
    client_seq: ClientSeq,
    body: &Bytes,
    flags: FrameFlags,
) {
    let packet = match Packet::decode_base(kind, body) {
        Ok(packet) => packet,
        Err(error) => {
            static UNDECODABLE: Throttle = Throttle::new();
            if let Some(count) = UNDECODABLE.hit() {
                warn!("game sent an undecodable {kind:?} ({count} so far): {error}");
            }
            return;
        }
    };

    packet_to_client(out, &packet, client_seq, Flush::after(flags));
}

pub(crate) fn packet_to_client(
    out: &mut Outbound<'_>,
    packet: &Packet,
    client_seq: ClientSeq,
    flush: Flush,
) {
    if let Err(error) = out.send(packet, client_seq, flush, OutboundKey::Current) {
        debug!("game packet not sent: {error}");
    }
}

pub(crate) fn encoded_to_client(
    out: &mut Outbound<'_>,
    cmd_id: CmdId,
    body: &Bytes,
    flags: FrameFlags,
) {
    let sent = out.send_encoded(cmd_id, body, ClientSeq::NONE, Flush::after(flags));
    if let Err(error) = sent {
        debug!("fan-out packet not sent: {error}");
    }
}

fn count_raw_invokes(packet: &Packet) {
    for argument in raw_invoke_arguments(packet) {
        counter!(RAW_INVOKE_ENTRIES, "argument" => argument).increment(1);
    }
}

/// The argument name of every `Raw` invoke entry in `packet`, `unknown` past the base enum.
fn raw_invoke_arguments(packet: &Packet) -> Vec<&'static str> {
    let mut arguments = Vec::new();
    match packet {
        Packet::CombatInvocationsNotify(notify) => {
            for entry in &notify.invoke_list {
                if let CombatData::Raw { argument, .. } = &entry.combat_data {
                    arguments.push(argument.name().unwrap_or(UNKNOWN));
                }
            }
        }
        Packet::AbilityInvocationsNotify(notify) => {
            for entry in &notify.invokes {
                if let AbilityData::Raw { argument, .. } = &entry.ability_data {
                    arguments.push(argument.name().unwrap_or(UNKNOWN));
                }
            }
        }
        _ => {}
    }

    arguments
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::combat_invoke_entry::CombatData;
    use open_shen_proto::game::{
        AbilityInvocationsNotify, AbilityInvokeArgument, AbilityInvokeEntry,
        CombatInvocationsNotify, CombatInvokeEntry, CombatTypeArgument, PingRsp,
    };
    use open_shen_transport::InProcessBus;

    use super::*;
    use crate::metrics::RAW_INVOKE_ENTRIES;
    use crate::metrics::testing::Counters;
    use crate::routing::testing::{Harness, deps};

    fn raw_combat(argument: i32) -> CombatInvokeEntry {
        CombatInvokeEntry {
            combat_data: CombatData::Raw {
                argument: CombatTypeArgument(argument),
                origin: 72,
                bytes: vec![1],
            },
            ..Default::default()
        }
    }

    fn typed_combat() -> CombatInvokeEntry {
        CombatInvokeEntry {
            combat_data: CombatData::EvtBeingHit(Default::default()),
            ..Default::default()
        }
    }

    #[test]
    fn raw_invoke_payloads_are_counted_per_argument() {
        let combat = Packet::CombatInvocationsNotify(Box::new(CombatInvocationsNotify {
            invoke_list: vec![raw_combat(1), raw_combat(9999), typed_combat()],
            ..Default::default()
        }));
        assert_eq!(raw_invoke_arguments(&combat), ["EVT_BEING_HIT", "unknown"]);
        let ability = Packet::AbilityInvocationsNotify(Box::new(AbilityInvocationsNotify {
            invokes: vec![AbilityInvokeEntry {
                ability_data: AbilityData::Raw {
                    argument: AbilityInvokeArgument(9999),
                    origin: 72,
                    bytes: vec![1],
                },
                ..Default::default()
            }],
            ..Default::default()
        }));
        assert_eq!(raw_invoke_arguments(&ability), ["unknown"]);

        let counters = Counters::default();
        metrics::with_local_recorder(&counters, || {
            count_raw_invokes(&combat);
            count_raw_invokes(&combat);
        });
        let count = |argument| counters.get(RAW_INVOKE_ENTRIES, &[("argument", argument)]);
        assert_eq!((count("EVT_BEING_HIT"), count("unknown")), (2, 2));
    }

    #[tokio::test]
    async fn a_game_frame_reaches_the_client_in_its_version_with_the_client_seq() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        let rsp = Packet::PingRsp(Box::new(PingRsp { seq: 6, ..Default::default() }));
        let mut body = Vec::new();
        rsp.encode_base(&mut body);
        let mut out = Outbound::new(&mut harness.core);
        let body = Bytes::from(body);
        to_client(
            &mut out,
            rsp.kind(),
            ClientSeq(8),
            &body,
            FrameFlags::BATCH_END,
        );
        assert_eq!(harness.packets().await, [(rsp, ClientSeq(8))]);
    }
}
