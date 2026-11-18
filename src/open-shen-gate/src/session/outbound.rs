use std::collections::BTreeMap;
use std::sync::Mutex;

use metrics::counter;
use open_shen_proto::game::PacketHead;
use open_shen_proto::{CmdId, Message, Packet, Version};
use open_shen_types::{ClientSeq, UnixMillis};
use tracing::{debug, warn};

use crate::metrics::{self as gate_metrics, Direction, DropReason, RAW_INVOKE_DROPPED};
use crate::session::cipher::{Cipher, OutboundKey};
use crate::session::frame::write_frame;
use crate::session::{DriverCmd, Flush, SessionCore, SessionError};
use crate::throttle::Throttle;

/// Encodes base packets in this session's version, frames, seals and queues them on KCP.
pub(crate) struct Outbound<'s> {
    session: &'s SessionCore,
}

impl<'s> Outbound<'s> {
    pub fn new(session: &'s SessionCore) -> Self {
        Self { session }
    }

    /// A packet the session's version lacks is dropped with a `warn!`, never an error.
    pub async fn send(
        &self,
        packet: &Packet,
        client_seq: ClientSeq,
        flush: Flush,
        key: OutboundKey,
    ) -> Result<(), SessionError> {
        static NOT_IN_VERSION: Throttle = Throttle::new();
        let version = self.version()?;
        count_left_out(packet, version);
        let mut body = Vec::new();
        let cmd_id = match version.encode(packet, &mut body) {
            Ok(cmd_id) => cmd_id,
            Err(error) => {
                if let Some(count) = NOT_IN_VERSION.hit() {
                    warn!("game packet dropped for a {version:?} client ({count} so far): {error}");
                }
                gate_metrics::count_drop(DropReason::NotInVersion);
                return Ok(());
            }
        };
        let kind = packet.kind();
        self.session.shared.peaks.record_body(kind, body.len());
        if self.session.shared.log_packets {
            let dir = Direction::Outbound.label();
            let (cmd_id, len) = (cmd_id.0, body.len());
            debug!(dir, kind = ?kind, cmd_id, len, body = packet.to_json(), "server packet");
        }
        self.queue(version, cmd_id, &body, client_seq, flush, key)
            .await
    }

    /// Queues a body another task already encoded for this session's version (fan-out).
    pub async fn send_encoded(
        &self,
        cmd_id: CmdId,
        body: &[u8],
        client_seq: ClientSeq,
        flush: Flush,
    ) -> Result<(), SessionError> {
        let version = self.version()?;
        if self.session.shared.log_packets {
            let dir = Direction::Outbound.label();
            let (cmd_id, len) = (cmd_id.0, body.len());
            debug!(dir, cmd_id, len, "server packet, encoded elsewhere");
        }
        self.queue(
            version,
            cmd_id,
            body,
            client_seq,
            flush,
            OutboundKey::Current,
        )
        .await
    }

    fn version(&self) -> Result<Version, SessionError> {
        self.session
            .handle
            .version
            .get()
            .copied()
            .ok_or(SessionError::NoVersion)
    }

    async fn queue(
        &self,
        version: Version,
        cmd_id: CmdId,
        body: &[u8],
        client_seq: ClientSeq,
        flush: Flush,
        key: OutboundKey,
    ) -> Result<(), SessionError> {
        let message = seal_frame(&self.session.cipher, cmd_id, body, client_seq, key);
        gate_metrics::count_frame(Direction::Outbound, version.name());
        let command = DriverCmd::Send {
            conv: self.session.handle.conv,
            message,
            flush,
        };
        self.session
            .shared
            .driver
            .send(command)
            .await
            .map_err(|_| SessionError::DriverGone)
    }
}

/// Counts and logs the invoke entries `version`'s encoder will leave out of `packet`.
pub(crate) fn count_left_out(packet: &Packet, version: Version) {
    static LOGGED: Mutex<BTreeMap<&'static str, u32>> = Mutex::new(BTreeMap::new());
    for argument in left_out_arguments(packet, version) {
        counter!(RAW_INVOKE_DROPPED, "version" => version.name(), "argument" => argument)
            .increment(1);
        let mut logged = LOGGED.lock().expect("throttle lock is never poisoned");
        let count = logged.entry(argument).or_default();
        *count += 1;
        if *count == 1 || count.is_power_of_two() {
            warn!("raw {argument} entries left out for {version:?} ({count} so far)");
        }
    }
}

/// The argument name of each `Raw` invoke entry decoded under a version other than `version`.
fn left_out_arguments(packet: &Packet, version: Version) -> Vec<&'static str> {
    let origin = version.origin();
    let mut arguments = Vec::new();
    match packet {
        Packet::CombatInvocationsNotify(notify) => {
            for entry in &notify.invoke_list {
                if !entry.combat_data.deliverable_to(origin) {
                    arguments.push(entry.combat_data.argument().name().unwrap_or(UNKNOWN));
                }
            }
        }
        Packet::AbilityInvocationsNotify(notify) => {
            for entry in &notify.invokes {
                if !entry.ability_data.deliverable_to(origin) {
                    arguments.push(entry.ability_data.argument().name().unwrap_or(UNKNOWN));
                }
            }
        }
        _ => {}
    }
    arguments
}

/// The `argument` label for a value the base enum lacks.
const UNKNOWN: &str = "unknown";

fn seal_frame(
    cipher: &Cipher,
    cmd_id: CmdId,
    body: &[u8],
    client_seq: ClientSeq,
    key: OutboundKey,
) -> Vec<u8> {
    let head = PacketHead {
        client_sequence_id: client_seq.0,
        sent_ms: UnixMillis::now().0,
        ..Default::default()
    };
    let mut frame = Vec::new();
    write_frame(cmd_id, &head.encode_to_vec(), body, &mut frame);
    cipher.seal(&mut frame, key);
    frame
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::combat_invoke_entry::CombatData;
    use open_shen_proto::game::{
        CombatInvocationsNotify, CombatInvokeEntry, CombatTypeArgument, PacketHead, PingRsp,
    };
    use open_shen_proto::{Message, MessageKind};
    use open_shen_transport::tunnel::FrameFlags;
    use open_shen_types::UnixMillis;
    use tokio::sync::mpsc;

    use super::*;
    use crate::config::LimitsConfig;
    use crate::session::DriverCmd;
    use crate::session::testing::{core, region_pad, shared};

    fn detected() -> (SessionCore, mpsc::Receiver<DriverCmd>) {
        let (shared, commands) = shared(LimitsConfig::default());
        let core = core(&shared);
        core.handle.version.set(Version::V72).unwrap();
        (core, commands)
    }

    fn raw_combat(argument: i32, origin: u16) -> CombatInvokeEntry {
        CombatInvokeEntry {
            combat_data: CombatData::Raw {
                argument: CombatTypeArgument(argument),
                origin,
                bytes: vec![1, 2],
            },
            ..Default::default()
        }
    }

    fn combat(entries: Vec<CombatInvokeEntry>) -> Packet {
        Packet::CombatInvocationsNotify(Box::new(CombatInvocationsNotify {
            invoke_list: entries,
            ..Default::default()
        }))
    }

    #[tokio::test]
    async fn packet_missing_from_the_receivers_version_is_dropped() {
        let (core, mut commands) = detected();
        let missing = MessageKind::ALL
            .iter()
            .copied()
            .find(|kind| Version::V72.cmd_id(*kind).is_none())
            .unwrap();
        let packet = Packet::decode_base(missing, &[]).unwrap();
        let outbound = Outbound::new(&core);
        outbound
            .send(&packet, ClientSeq(1), Flush::Now, OutboundKey::Current)
            .await
            .unwrap();
        assert!(commands.try_recv().is_err());
    }

    #[tokio::test]
    async fn head_carries_the_client_seq_and_sent_ms() {
        let (core, mut commands) = detected();
        let before = UnixMillis::now();
        let rsp = Packet::PingRsp(Box::new(PingRsp {
            seq: 4,
            ..Default::default()
        }));
        Outbound::new(&core)
            .send(&rsp, ClientSeq(12), Flush::Now, OutboundKey::Region)
            .await
            .unwrap();
        let Ok(DriverCmd::Send {
            conv,
            mut message,
            flush,
        }) = commands.try_recv()
        else {
            panic!("nothing queued");
        };
        assert_eq!((conv, flush), (core.handle.conv, Flush::Now));
        let mut cipher = Cipher::new(region_pad());
        let frame = cipher.open(&mut message, &LimitsConfig::default()).unwrap();
        assert_eq!(
            Some(frame.cmd_id),
            Version::V72.cmd_id(MessageKind::PingRsp)
        );
        let head = PacketHead::decode(frame.head).unwrap();
        assert_eq!(head.client_sequence_id, 12);
        assert!(head.sent_ms >= before.0 && head.sent_ms <= UnixMillis::now().0);
        assert_eq!((head.decompressed_len, head.total_chunks_count), (0, 0));
        let decoded = Version::V72.decode(frame.cmd_id, frame.body).unwrap();
        assert_eq!(decoded, rsp);
    }

    #[tokio::test]
    async fn an_encoded_body_is_framed_under_the_current_key() {
        let (core, mut commands) = detected();
        Outbound::new(&core)
            .send_encoded(CmdId(9), &[0x08, 0x01], ClientSeq(3), Flush::NextTick)
            .await
            .unwrap();
        let Ok(DriverCmd::Send { mut message, .. }) = commands.try_recv() else {
            panic!("nothing queued");
        };
        let mut cipher = Cipher::new(region_pad());
        let frame = cipher.open(&mut message, &LimitsConfig::default()).unwrap();
        assert_eq!((frame.cmd_id, frame.body), (CmdId(9), &[0x08, 0x01][..]));
    }

    #[tokio::test]
    async fn a_session_without_a_version_cannot_send() {
        let (shared, _commands) = shared(LimitsConfig::default());
        let core = core(&shared);
        let result = Outbound::new(&core)
            .send_encoded(CmdId(9), &[], ClientSeq(3), Flush::Now)
            .await;
        assert!(matches!(result, Err(SessionError::NoVersion)));
    }

    #[test]
    fn batch_end_flushes_now() {
        assert_eq!(Flush::after(FrameFlags::BATCH_END), Flush::Now);
        assert_eq!(Flush::after(FrameFlags::default()), Flush::NextTick);
    }

    #[test]
    fn raw_entry_from_another_version_is_counted_per_argument() {
        let packet = combat(vec![
            raw_combat(1, 70),
            raw_combat(1, 72),
            raw_combat(9999, 66),
        ]);
        let left_out = left_out_arguments(&packet, Version::V72);
        assert_eq!(left_out, ["EVT_BEING_HIT", "unknown"]);
        count_left_out(&packet, Version::V72);
    }

    #[test]
    fn raw_entry_from_the_same_version_is_not_counted() {
        let packet = combat(vec![raw_combat(1, 72), CombatInvokeEntry::default()]);
        assert!(left_out_arguments(&packet, Version::V72).is_empty());
    }
}
