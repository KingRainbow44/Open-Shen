use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Instant;

use metrics::counter;
use open_shen_crypto::XorPad;
use open_shen_proto::game::{CombatInvocationsNotify, PacketHead};
use open_shen_proto::{CmdId, MessageKind, Packet, Version};
use open_shen_types::{ClientSeq, CloseReason, UnixMillis};
use tracing::{debug, warn};

use crate::metrics::{self as gate_metrics, Direction, DropReason, RAW_INVOKE_DROPPED};
use crate::session::chunk::plain_frames;
use crate::session::cipher::{Cipher, OutboundKey};
use crate::session::{DriverCmd, Flush, SessionCore, SessionError};
use crate::table::SessionHandle;
use crate::throttle::Throttle;

/// What routing's handlers write through: sync, queued on the session, sent once they return.
pub(crate) struct Outbound<'s> {
    session: &'s mut SessionCore,
}

impl<'s> Outbound<'s> {
    pub fn new(session: &'s mut SessionCore) -> Self {
        Self { session }
    }

    /// A packet the session's version lacks is dropped with a `warn!`, never an error.
    pub fn send(
        &mut self,
        packet: &Packet,
        client_seq: ClientSeq,
        flush: Flush,
        key: OutboundKey,
    ) -> Result<(), SessionError> {
        static NOT_IN_VERSION: Throttle = Throttle::new();
        let version = self.require_version()?;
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
        let head_seq = self.queue(version, cmd_id, &body, client_seq, flush, key);
        if self.session.shared.log_packets {
            let dir = Direction::Outbound.label();
            let (cmd_id, len, head_seq) = (cmd_id.0, body.len(), head_seq.0);
            // `body` is pre-stamp; a pushed CombatInvocationsNotify carries head_seq too.
            debug!(dir, kind = ?kind, cmd_id, len, head_seq, body = packet.to_json(), "server packet");
        }
        Ok(())
    }

    /// Queues a body another task already encoded for this session's version (fan-out).
    pub fn send_encoded(
        &mut self,
        cmd_id: CmdId,
        body: &[u8],
        client_seq: ClientSeq,
        flush: Flush,
    ) -> Result<(), SessionError> {
        let version = self.require_version()?;
        let key = OutboundKey::Current;
        let head_seq = self.queue(version, cmd_id, body, client_seq, flush, key);
        if self.session.shared.log_packets {
            let dir = Direction::Outbound.label();
            let decoded = version.decode(cmd_id, body);
            let (cmd_id, len, head_seq) = (cmd_id.0, body.len(), head_seq.0);

            match decoded {
                Ok(packet) => {
                    let kind = packet.kind();
                    debug!(dir, kind = ?kind, cmd_id, len, head_seq, body = packet.to_json(), "server packet");
                }
                Err(error) => debug!(
                    dir,
                    cmd_id, len, head_seq, "server packet, encoded elsewhere, undecodable: {error}"
                ),
            }
        }
        Ok(())
    }

    /// Frames queued after this go out under the session pad, those before under the region pad.
    pub fn switch_to_session(&mut self, pad: XorPad) {
        self.session.cipher.switch_to_session(pad);
    }

    /// Closes once everything queued so far is acked, or at `deadline`; only the first call counts.
    pub fn close_after_flush(&mut self, reason: CloseReason, deadline: Instant) {
        if self.session.closing.is_some() {
            return;
        }
        self.session.closing = Some(reason);
        let conv = self.session.handle.conv;
        let command = DriverCmd::CloseAfterFlush {
            conv,
            reason,
            deadline,
        };
        self.session.queued.push(command);
    }

    /// `None` until detection; its `cmd_id` tells whether this client has a message.
    pub fn version(&self) -> Option<Version> {
        self.session.handle.version.get().copied()
    }

    pub fn handle(&self) -> &SessionHandle {
        &self.session.handle
    }

    fn require_version(&self) -> Result<Version, SessionError> {
        self.version().ok_or(SessionError::NoVersion)
    }

    /// Responses echo their request; the rest count up, as the 7.2 client drops moves at 0.
    fn head_seq(&mut self, client_seq: ClientSeq) -> ClientSeq {
        if client_seq != ClientSeq::NONE {
            return client_seq;
        }
        let pushed = &mut self.session.pushed_seq;
        *pushed = pushed.wrapping_add(1).max(1);
        ClientSeq(*pushed)
    }

    fn queue(
        &mut self,
        version: Version,
        cmd_id: CmdId,
        body: &[u8],
        client_seq: ClientSeq,
        flush: Flush,
        key: OutboundKey,
    ) -> ClientSeq {
        let pushed = client_seq == ClientSeq::NONE;
        let client_seq = self.head_seq(client_seq);
        let body = if pushed {
            stamp_combat_seq(version, cmd_id, client_seq, body)
        } else {
            Cow::Borrowed(body)
        };

        let max = self.session.shared.max_message_bytes;
        let messages = seal_frames(&self.session.cipher, cmd_id, &body, client_seq, key, max);
        if messages.len() > 1 {
            let (cmd_id, len, parts) = (cmd_id.0, body.len(), messages.len());
            debug!("cmd_id {cmd_id} body of {len} bytes sent in {parts} chunks");
        }

        let conv = self.session.handle.conv;
        for message in messages {
            gate_metrics::count_frame(Direction::Outbound, version.name());
            let command = DriverCmd::Send {
                conv,
                message,
                flush,
            };
            self.session.queued.push(command);
        }

        client_seq
    }
}

/// The 7.2 client orders a pushed `CombatInvocationsNotify` by its body seq, not the head's.
fn stamp_combat_seq(version: Version, cmd_id: CmdId, seq: ClientSeq, body: &[u8]) -> Cow<'_, [u8]> {
    if version.kind(cmd_id) != Some(MessageKind::CombatInvocationsNotify) {
        return Cow::Borrowed(body);
    }
    let stamp = Packet::CombatInvocationsNotify(Box::new(CombatInvocationsNotify {
        client_sequence_id: seq.0,
        ..CombatInvocationsNotify::default()
    }));

    // Appended, not re-encoded: the last value wins, and fan-out keeps its one shared encode.
    let mut stamped = body.to_vec();
    if version.encode(&stamp, &mut stamped).is_err() {
        return Cow::Borrowed(body);
    }

    Cow::Owned(stamped)
}

/// Counts and logs the invoke entries `version`'s encoder will leave out of `packet`.
pub(crate) fn count_left_out(packet: &Packet, version: Version) {
    static LOGGED: Mutex<BTreeMap<&'static str, u32>> = Mutex::new(BTreeMap::new());
    for argument in left_out_arguments(packet, version) {
        counter!(RAW_INVOKE_DROPPED, "version" => version.name(), "argument" => argument)
            .increment(1);
        let mut logged = LOGGED.lock().expect("throttle lock is never poisoned");
        let count = logged.entry(argument).or_default();
        *count = count.wrapping_add(1);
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
pub(crate) const UNKNOWN: &str = "unknown";

/// One sealed frame, or its sealed chunk frames when it would pass `max_message_bytes`.
fn seal_frames(
    cipher: &Cipher,
    cmd_id: CmdId,
    body: &[u8],
    client_seq: ClientSeq,
    key: OutboundKey,
    max_message_bytes: usize,
) -> Vec<Vec<u8>> {
    let head = PacketHead {
        client_sequence_id: client_seq.0,
        sent_ms: UnixMillis::now().0,
        ..Default::default()
    };
    let mut frames = plain_frames(cmd_id, &head, body, max_message_bytes);
    for frame in &mut frames {
        cipher.seal(frame, key);
    }

    frames
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::combat_invoke_entry::CombatData;
    use open_shen_proto::game::{
        CombatInvocationsNotify, CombatInvokeEntry, CombatTypeArgument, PacketHead, PingRsp,
    };
    use open_shen_proto::{Message, MessageKind};
    use open_shen_protobuf::Reader;
    use open_shen_transport::tunnel::FrameFlags;
    use open_shen_types::UnixMillis;
    use tokio::sync::mpsc;

    use super::*;
    use crate::config::LimitsConfig;
    use crate::metrics::testing::Counters;
    use crate::session::DriverCmd;
    use crate::session::cipher::InboundKey;
    use crate::session::frame::Frame;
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
        let (mut core, mut commands) = detected();
        let missing = MessageKind::ALL
            .iter()
            .copied()
            .find(|kind| Version::V72.cmd_id(*kind).is_none())
            .unwrap();
        let packet = Packet::decode_base(missing, &[]).unwrap();
        Outbound::new(&mut core)
            .send(&packet, ClientSeq(1), Flush::Now, OutboundKey::Current)
            .unwrap();
        core.flush_queued().await.unwrap();
        assert!(commands.try_recv().is_err());
    }

    #[tokio::test]
    async fn head_carries_the_client_seq_and_sent_ms() {
        let (mut core, mut commands) = detected();
        let before = UnixMillis::now();
        let rsp = Packet::PingRsp(Box::new(PingRsp {
            seq: 4,
            ..Default::default()
        }));
        Outbound::new(&mut core)
            .send(&rsp, ClientSeq(12), Flush::Now, OutboundKey::Region)
            .unwrap();
        core.flush_queued().await.unwrap();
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

    /// Head seq, cmd id and body of each queued frame.
    async fn sent_frames(
        core: &mut SessionCore,
        commands: &mut mpsc::Receiver<DriverCmd>,
    ) -> Vec<(u32, CmdId, Vec<u8>)> {
        core.flush_queued().await.unwrap();

        let mut frames = Vec::new();
        while let Ok(DriverCmd::Send { mut message, .. }) = commands.try_recv() {
            let mut cipher = Cipher::new(region_pad());
            let frame = cipher.open(&mut message, &LimitsConfig::default()).unwrap();
            let head = PacketHead::decode(frame.head).unwrap();
            frames.push((head.client_sequence_id, frame.cmd_id, frame.body.to_vec()));
        }

        frames
    }

    async fn head_seqs(
        core: &mut SessionCore,
        commands: &mut mpsc::Receiver<DriverCmd>,
    ) -> Vec<u32> {
        let frames = sent_frames(core, commands).await;
        frames.into_iter().map(|(seq, ..)| seq).collect()
    }

    #[tokio::test]
    async fn pushed_frames_take_increasing_head_seqs_and_responses_echo_theirs() {
        let (mut core, mut commands) = detected();
        let mut outbound = Outbound::new(&mut core);
        let pushed = combat(vec![CombatInvokeEntry::default()]);

        outbound
            .send(&pushed, ClientSeq::NONE, Flush::Now, OutboundKey::Current)
            .unwrap();
        outbound
            .send_encoded(CmdId(9), &[1], ClientSeq(40), Flush::Now)
            .unwrap();
        outbound
            .send(&pushed, ClientSeq::NONE, Flush::Now, OutboundKey::Current)
            .unwrap();
        outbound
            .send_encoded(CmdId(9), &[1], ClientSeq::NONE, Flush::Now)
            .unwrap();

        assert_eq!(head_seqs(&mut core, &mut commands).await, [1, 40, 2, 3]);
    }

    #[tokio::test]
    async fn a_pushed_combat_notify_carries_its_head_seq_in_the_body_too() {
        let (mut core, mut commands) = detected();
        let mut outbound = Outbound::new(&mut core);
        let pushed = combat(vec![CombatInvokeEntry::default()]);
        let mut shared = Vec::new();
        let cmd_id = Version::V72.encode(&pushed, &mut shared).unwrap();

        outbound
            .send(&pushed, ClientSeq::NONE, Flush::Now, OutboundKey::Current)
            .unwrap();
        outbound
            .send_encoded(cmd_id, &shared, ClientSeq::NONE, Flush::Now)
            .unwrap();

        let frames = sent_frames(&mut core, &mut commands).await;
        let mut seqs = Vec::new();
        for (head_seq, cmd_id, body) in frames {
            let Packet::CombatInvocationsNotify(notify) =
                Version::V72.decode(cmd_id, &body).unwrap()
            else {
                panic!("not a CombatInvocationsNotify");
            };
            // 7.2 numbers `client_sequence_id` 4: tag 0x20, then the varint.
            assert_eq!(body[shared.len()..], [0x20, head_seq as u8]);
            assert_eq!(notify.client_sequence_id, head_seq);
            seqs.push(head_seq);
        }

        assert_eq!(seqs, [1, 2]);
    }

    #[tokio::test]
    async fn a_response_or_another_kind_keeps_its_body() {
        let (mut core, mut commands) = detected();
        let mut outbound = Outbound::new(&mut core);
        let echoed = combat(vec![CombatInvokeEntry::default()]);
        let mut combat_body = Vec::new();
        let combat_cmd = Version::V72.encode(&echoed, &mut combat_body).unwrap();

        outbound
            .send(&echoed, ClientSeq(40), Flush::Now, OutboundKey::Current)
            .unwrap();
        outbound
            .send_encoded(CmdId(9), &[0x08, 0x01], ClientSeq::NONE, Flush::Now)
            .unwrap();

        let frames = sent_frames(&mut core, &mut commands).await;
        let expected = [
            (40, combat_cmd, combat_body),
            (1, CmdId(9), vec![0x08, 0x01]),
        ];
        assert_eq!(frames, expected);
    }

    #[tokio::test]
    async fn an_encoded_body_is_framed_under_the_current_key() {
        let (mut core, mut commands) = detected();
        Outbound::new(&mut core)
            .send_encoded(CmdId(9), &[0x08, 0x01], ClientSeq(3), Flush::NextTick)
            .unwrap();
        core.flush_queued().await.unwrap();
        let Ok(DriverCmd::Send { mut message, .. }) = commands.try_recv() else {
            panic!("nothing queued");
        };
        let mut cipher = Cipher::new(region_pad());
        let frame = cipher.open(&mut message, &LimitsConfig::default()).unwrap();
        assert_eq!((frame.cmd_id, frame.body), (CmdId(9), &[0x08, 0x01][..]));
    }

    #[tokio::test]
    async fn a_message_past_the_kcp_limit_is_queued_as_sealed_chunk_frames() {
        let (mut core, mut commands) = detected();
        let max = core.shared.max_message_bytes;
        let body: Vec<u8> = (0..=255).cycle().take(max).collect();
        Outbound::new(&mut core)
            .send_encoded(CmdId(9), &body, ClientSeq(3), Flush::Now)
            .unwrap();
        core.flush_queued().await.unwrap();

        let mut joined = Vec::new();
        let mut count = 0;
        while let Ok(DriverCmd::Send { mut message, .. }) = commands.try_recv() {
            assert!(message.len() <= max);
            let mut cipher = Cipher::new(region_pad());
            let frame = cipher.open(&mut message, &LimitsConfig::default()).unwrap();
            let head = PacketHead::decode(frame.head).unwrap();
            assert_eq!((frame.cmd_id, head.chunk_id), (CmdId(9), count));
            let mut chunk = Reader::new(frame.body);
            chunk.read_tag().unwrap();
            joined.extend_from_slice(chunk.read_bytes().unwrap());
            count += 1;
        }

        assert_eq!(count, 2);
        let inner = Frame::parse(&joined, &LimitsConfig::default()).unwrap();
        assert_eq!((inner.cmd_id, inner.body), (CmdId(9), &body[..]));
    }

    #[tokio::test]
    async fn a_session_without_a_version_cannot_send() {
        let (shared, _commands) = shared(LimitsConfig::default());
        let mut core = core(&shared);
        let result = Outbound::new(&mut core).send_encoded(CmdId(9), &[], ClientSeq(3), Flush::Now);
        assert!(matches!(result, Err(SessionError::NoVersion)));
    }

    #[tokio::test]
    async fn queued_commands_reach_the_driver_in_order_only_on_flush() {
        let (mut core, mut commands) = detected();
        let deadline = Instant::now();
        let mut outbound = Outbound::new(&mut core);
        let conv = outbound.handle().conv;
        outbound
            .send_encoded(CmdId(9), &[1], ClientSeq(1), Flush::Now)
            .unwrap();
        outbound.close_after_flush(CloseReason::ServerKick, deadline);
        assert!(commands.try_recv().is_err());
        core.flush_queued().await.unwrap();
        assert!(matches!(commands.try_recv(), Ok(DriverCmd::Send { .. })));
        let Ok(DriverCmd::CloseAfterFlush {
            conv: closed,
            reason,
            deadline: at,
        }) = commands.try_recv()
        else {
            panic!("no close after the frame");
        };
        assert_eq!(
            (closed, reason, at),
            (conv, CloseReason::ServerKick, deadline)
        );
        core.flush_queued().await.unwrap();
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn a_frame_queued_before_the_switch_stays_on_the_region_pad() {
        let (mut core, _commands) = detected();
        let mut outbound = Outbound::new(&mut core);
        outbound
            .send_encoded(CmdId(9), &[1], ClientSeq(1), Flush::Now)
            .unwrap();
        outbound.switch_to_session(XorPad::from_bytes([7; 4096]));
        assert_eq!(core.cipher.inbound(), InboundKey::Staged);
        let Some(DriverCmd::Send { message, .. }) = core.queued.first() else {
            panic!("nothing queued");
        };
        let mut message = message.clone();
        let opened = Cipher::new(region_pad()).open(&mut message, &LimitsConfig::default());
        assert!(opened.is_ok());
    }

    #[test]
    fn a_frame_queued_after_the_switch_goes_out_under_the_session_pad() {
        let (mut core, _commands) = detected();
        let session = XorPad::from_bytes([7; 4096]);
        let mut outbound = Outbound::new(&mut core);
        outbound.switch_to_session(session.clone());
        outbound
            .send_encoded(CmdId(9), &[1], ClientSeq(1), Flush::Now)
            .unwrap();
        let Some(DriverCmd::Send { message, .. }) = core.queued.first() else {
            panic!("nothing queued");
        };
        let mut message = message.clone();
        let opened = Cipher::new(session).open(&mut message, &LimitsConfig::default());
        assert!(opened.is_ok());
    }

    #[tokio::test]
    async fn a_flush_after_the_udp_task_is_gone_reports_it() {
        let (mut core, commands) = detected();
        drop(commands);
        Outbound::new(&mut core)
            .send_encoded(CmdId(9), &[1], ClientSeq(1), Flush::Now)
            .unwrap();
        assert!(matches!(
            core.flush_queued().await,
            Err(SessionError::DriverGone)
        ));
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
        let counters = Counters::default();
        metrics::with_local_recorder(&counters, || count_left_out(&packet, Version::V72));
        let count = |argument| {
            let labels = [("version", Version::V72.name()), ("argument", argument)];
            counters.get(RAW_INVOKE_DROPPED, &labels)
        };
        assert_eq!((count("EVT_BEING_HIT"), count("unknown")), (1, 1));
    }

    #[test]
    fn raw_entry_from_the_same_version_is_not_counted() {
        let packet = combat(vec![raw_combat(1, 72), CombatInvokeEntry::default()]);
        assert!(left_out_arguments(&packet, Version::V72).is_empty());
    }
}
