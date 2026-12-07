use std::time::Instant;

use open_shen_proto::game::{PacketHead, ServerLogLevel, ServerLogNotify, UnionCmdNotify};
use open_shen_proto::{CmdId, Message, MessageKind, Packet, ProtoError, Version};
use open_shen_types::{ClientSeq, CloseReason, UnixMillis};
use tracing::{debug, info, trace, warn};

use crate::metrics::{self, Direction, DropReason, UNDETECTED};
use crate::session::SessionCore;
use crate::session::cipher::InboundKey;
use crate::session::cmd_frequency::Verdict;
use crate::session::detect::detect_version;
use crate::session::limits::Judged;
use crate::throttle::Throttle;

/// What the gate keeps of a client packet head.
///
/// Union entries share their outer head's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClientHead {
    pub seq: ClientSeq,
    /// `None` for a head whose `sent_ms` is 0.
    pub sent_ms: Option<UnixMillis>,
    /// KCP's round trip, on the packets `rtt_stamp` names. `None` on the rest.
    pub rtt_ms: Option<u32>,
}

/// What the session task does with one client frame or union entry.
#[derive(Debug)]
pub(crate) enum InboundAction {
    /// The session task hands it to routing.
    Forward(Packet, ClientHead),
    /// The gate's own packet to the client, sent before the next action.
    Reply(Packet),
    Close(CloseReason),
    Drop(DropReason),
}

/// Runs one KCP message through limits, keys, detection and decode.
///
/// A union yields one per entry.
pub(crate) fn process_inbound(
    core: &mut SessionCore,
    message: Vec<u8>,
    now: Instant,
) -> Vec<InboundAction> {
    let mut actions = Vec::new();
    if let Err(reason) = process(core, message, now, &mut actions) {
        actions.push(InboundAction::Close(reason));
    }

    actions
}

/// `Err` closes the session after whatever `actions` already holds.
fn process(
    core: &mut SessionCore,
    mut message: Vec<u8>,
    now: Instant,
    actions: &mut Vec<InboundAction>,
) -> Result<(), CloseReason> {
    if drop_oversized(core, &message, actions) {
        return Ok(());
    }

    let shared = core.shared.clone();
    let staged = core.cipher.inbound() == InboundKey::Staged;
    let frame = match core.cipher.open(&mut message, &shared.limits) {
        Ok(frame) => frame,
        Err(error) => return bad_frame(core, DropReason::Frame, &error, actions),
    };
    if staged && core.cipher.inbound() == InboundKey::Session {
        debug!("first frame under the session pad, inbound moved to it");
    }

    let head = match PacketHead::decode(frame.head) {
        Ok(head) => head,
        Err(error) => return bad_frame(core, DropReason::Head, &error, actions),
    };
    core.bad_frames = 0;
    count_hit(core, now, actions)?;

    if drop_packed(&head, frame.cmd_id, actions) {
        return Ok(());
    }

    if head.flags != 0 {
        trace!("packet head flags {:#x}", head.flags);
    }

    let head = ClientHead {
        seq: ClientSeq(head.client_sequence_id),
        sent_ms: (head.sent_ms != 0).then_some(UnixMillis(head.sent_ms)),
        rtt_ms: None,
    };
    let Some(&version) = core.handle.version.get() else {
        return detect_first(core, frame.cmd_id, frame.body, head, now, actions);
    };

    let wire = Wire::of(frame.cmd_id, frame.body);
    match version.decode(frame.cmd_id, frame.body) {
        Ok(packet) => deliver(core, version, packet, wire, head, now, actions),
        Err(error) => {
            log_undecodable(core, wire, frame.body, false);
            actions.push(undecodable(version, &error));
            Ok(())
        }
    }
}

/// Drops a message over the size cap, `true` when it did.
fn drop_oversized(core: &SessionCore, message: &[u8], actions: &mut Vec<InboundAction>) -> bool {
    static TOO_LARGE: Throttle = Throttle::new();

    if message.len() <= core.shared.max_inbound_bytes {
        return false;
    }

    if let Some(count) = TOO_LARGE.hit() {
        let len = message.len();
        warn!("packet is too large: {len} bytes, dropped ({count} so far)");
    }
    actions.push(dropped(DropReason::TooLarge));

    true
}

/// Drops a compressed or chunked frame, `true` when it did.
fn drop_packed(head: &PacketHead, cmd_id: CmdId, actions: &mut Vec<InboundAction>) -> bool {
    static COMPRESSED: Throttle = Throttle::new();

    let reason = if head.decompressed_len > 0 {
        DropReason::Compressed
    } else if head.total_chunks_count > 1 {
        DropReason::Chunked
    } else {
        return false;
    };

    if let Some(count) = COMPRESSED.hit() {
        let cmd_id = cmd_id.0;
        warn!(
            "{} frame for cmd id {cmd_id} dropped ({count} so far)",
            reason.label()
        );
    }
    actions.push(dropped(reason));

    true
}

fn detect_first(
    core: &mut SessionCore,
    cmd_id: CmdId,
    body: &[u8],
    head: ClientHead,
    now: Instant,
    actions: &mut Vec<InboundAction>,
) -> Result<(), CloseReason> {
    let shared = &core.shared;
    match detect_version(cmd_id, body, &shared.server_public, &shared.region) {
        Ok(detected) => {
            let version = detected.version;
            core.handle
                .version
                .set(version)
                .expect("detection runs only while the version is unset");
            if let Some(text) = detected.client_version {
                core.handle
                    .client_version
                    .set(text)
                    .expect("detection runs only once per session");
            }

            metrics::move_session(UNDETECTED, version.name());
            info!("version {version:?} detected by {:?}", detected.by);

            let wire = Wire::of(cmd_id, body);
            deliver(core, version, detected.packet, wire, head, now, actions)
        }
        Err(error) => {
            static REFUSED: Throttle = Throttle::new();
            if let Some(count) = REFUSED.hit() {
                let peer = core.handle.peer();
                warn!("first packet from {peer} refused ({count} so far): {error}");
            }
            Err(CloseReason::LoginUnfinished)
        }
    }
}

fn deliver(
    core: &mut SessionCore,
    version: Version,
    packet: Packet,
    wire: Wire,
    head: ClientHead,
    now: Instant,
    actions: &mut Vec<InboundAction>,
) -> Result<(), CloseReason> {
    log_inbound(core, version, &packet, wire, false);
    if !judge_cmd(core, packet.kind(), now)? {
        actions.push(dropped(DropReason::CmdFrequency));
        return Ok(());
    }

    match packet {
        Packet::UnionCmdNotify(union) => split(core, version, *union, head, actions),
        packet => {
            let head = ClientHead {
                rtt_ms: rtt_stamp(&packet, core.handle.rtt_ms()),
                ..head
            };
            actions.push(InboundAction::Forward(packet, head));
            Ok(())
        }
    }
}

/// The KCP rtt is stamped on these two only, and the game skips a 0.
fn rtt_stamp(packet: &Packet, rtt_ms: u32) -> Option<u32> {
    let stamped = matches!(packet, Packet::PingReq(_) | Packet::SceneInitFinishReq(_));
    (stamped && rtt_ms != 0).then_some(rtt_ms)
}

/// Entries share the outer head.
///
/// The union counts as one hit on the rate limit.
fn split(
    core: &mut SessionCore,
    version: Version,
    union: UnionCmdNotify,
    head: ClientHead,
    actions: &mut Vec<InboundAction>,
) -> Result<(), CloseReason> {
    static ENTRY: Throttle = Throttle::new();
    static OVERSIZED: Throttle = Throttle::new();
    let entries = union.cmd_list.len();
    if entries > core.shared.limits.max_union_entries {
        if let Some(count) = OVERSIZED.hit() {
            warn!("union of {entries} entries dropped ({count} so far)");
        }
        actions.push(dropped(DropReason::Union));
        return Ok(());
    }

    for entry in union.cmd_list {
        let Ok(cmd_id) = u16::try_from(entry.message_id).map(CmdId) else {
            actions.push(dropped(DropReason::UnknownCmd));
            continue;
        };

        let packet = match version.decode(cmd_id, &entry.body) {
            Ok(packet) => packet,
            Err(error) => {
                log_undecodable(core, Wire::of(cmd_id, &entry.body), &entry.body, true);
                if let Some(count) = ENTRY.hit() {
                    debug!("union entry dropped ({count} so far): {error}");
                }
                actions.push(dropped(decode_drop_reason(&error)));
                continue;
            }
        };

        log_inbound(core, version, &packet, Wire::of(cmd_id, &entry.body), true);
        // No nesting, and login and ping never ride a union.
        if matches!(
            packet,
            Packet::UnionCmdNotify(_) | Packet::GetPlayerTokenReq(_) | Packet::PingReq(_)
        ) {
            actions.push(dropped(DropReason::Union));
            continue;
        }

        actions.push(InboundAction::Forward(packet, head));
    }

    Ok(())
}

fn count_hit(
    core: &mut SessionCore,
    now: Instant,
    actions: &mut Vec<InboundAction>,
) -> Result<(), CloseReason> {
    static TOO_FAST: Throttle = Throttle::new();
    let Some(judged) = core.rate.hit(now) else {
        return Ok(());
    };

    core.shared.peaks.record_frames(judged.frames as usize);
    if !judged.flood {
        return Ok(());
    }

    let (frames, elapsed) = (judged.frames, judged.elapsed);
    let close = core.shared.limits.close_on_packet_flood;
    if let Some(count) = TOO_FAST.hit() {
        let action = if close { "closing" } else { "kept" };
        warn!("{frames} frames inside {elapsed:?}, over the rate limit, {action} ({count} so far)");
    }
    actions.push(InboundAction::Reply(flood_log(core, judged)));
    if close {
        return Err(CloseReason::PacketFreqTooHigh);
    }

    Ok(())
}

/// The flood line sent back to the client, without a time stamp or per-command counts.
fn flood_log(core: &SessionCore, judged: Judged) -> Packet {
    let uid = core.handle.uid.get().map_or(0, |uid| uid.0);
    let (frames, ms) = (judged.frames, judged.elapsed.as_millis());
    let notify = ServerLogNotify {
        server_log: format!(
            "Packet recv frequency exceeds max! uid:{uid}, Packet Count:{frames} in {ms}ms"
        ),
        log_level: ServerLogLevel::ERROR,
        ..ServerLogNotify::default()
    };

    notify.into()
}

/// Judges the frame's own command against its limit, `false` drops it.
fn judge_cmd(core: &mut SessionCore, kind: MessageKind, now: Instant) -> Result<bool, CloseReason> {
    static OVER: Throttle = Throttle::new();
    let verdict = core.cmd_rate.hit(kind, now);
    if verdict != Verdict::Pass
        && let Some(count) = OVER.hit()
    {
        warn!("{kind:?} over its frequency limit, {verdict:?} ({count} so far)");
    }

    match verdict {
        Verdict::Pass | Verdict::Logged => Ok(true),
        Verdict::Discard => Ok(false),
        Verdict::Disconnect => Err(CloseReason::PacketFreqTooHigh),
    }
}

fn bad_frame(
    core: &mut SessionCore,
    reason: DropReason,
    error: &dyn std::error::Error,
    actions: &mut Vec<InboundAction>,
) -> Result<(), CloseReason> {
    static BAD: Throttle = Throttle::new();
    static CLOSED: Throttle = Throttle::new();
    core.bad_frames += 1;
    if core.bad_frames >= core.shared.limits.bad_frames_before_close {
        if let Some(count) = CLOSED.hit() {
            let bad = core.bad_frames;
            warn!("{bad} bad frames in a row, closing ({count} so far): {error}");
        }
        return Err(CloseReason::ServerKick);
    }

    if let Some(count) = BAD.hit() {
        debug!("{} dropped ({count} so far): {error}", reason.label());
    }
    actions.push(dropped(reason));

    Ok(())
}

fn undecodable(version: Version, error: &ProtoError) -> InboundAction {
    static UNKNOWN: Throttle = Throttle::new();
    static DECODE: Throttle = Throttle::new();
    let reason = decode_drop_reason(error);
    match reason {
        DropReason::UnknownCmd => {
            if let Some(count) = UNKNOWN.hit() {
                debug!("dropped ({count} so far): {error}");
            }
        }
        _ => {
            if let Some(count) = DECODE.hit() {
                warn!("{version:?} frame dropped ({count} so far): {error}");
            }
        }
    }

    dropped(reason)
}

fn decode_drop_reason(error: &ProtoError) -> DropReason {
    match error {
        ProtoError::UnknownCmdId { .. } => DropReason::UnknownCmd,
        ProtoError::Decode { .. } | ProtoError::NotInVersion { .. } => DropReason::Decode,
    }
}

fn dropped(reason: DropReason) -> InboundAction {
    metrics::count_drop(reason);
    InboundAction::Drop(reason)
}

/// The cmd id and body length a packet arrived with, for the `log_packets` line.
#[derive(Clone, Copy)]
struct Wire {
    cmd_id: CmdId,
    len: usize,
}

impl Wire {
    fn of(cmd_id: CmdId, body: &[u8]) -> Self {
        Self { cmd_id, len: body.len() }
    }
}

/// Unthrottled, so an unmapped command can be found by sending it in-game.
fn log_undecodable(core: &SessionCore, wire: Wire, body: &[u8], union: bool) {
    if core.shared.log_packets {
        let dir = Direction::Inbound.label();
        let (cmd_id, len) = (wire.cmd_id.0, wire.len);
        let hex = body.iter().map(|byte| format!("{byte:02x}"));
        debug!(
            dir,
            cmd_id,
            len,
            union,
            hex = hex.collect::<String>(),
            "undecodable client packet"
        );
    }
}

fn log_inbound(core: &SessionCore, version: Version, packet: &Packet, wire: Wire, union: bool) {
    metrics::count_frame(Direction::Inbound, version.name());
    let kind = packet.kind();
    let unknown = packet.unknown_field_numbers();
    if !unknown.is_empty() {
        trace!("unknown fields in {kind:?}: {unknown:?}");
    }

    if core.shared.log_packets {
        let dir = Direction::Inbound.label();
        let (cmd_id, len) = (wire.cmd_id.0, wire.len);
        debug!(dir, kind = ?kind, cmd_id, len, union, body = packet.to_json(), "client packet");
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::game::{
        EnterSceneReadyReq, PacketHead, PingReq, UnionCmd, UnionCmdNotify,
    };
    use open_shen_proto::{DecodeError, MessageKind};
    use open_shen_types::Uid;

    use super::*;
    use crate::config::{CmdFrequency, LimitsConfig};
    use crate::session::frame::write_frame;
    use crate::session::testing::{core, region_pad, shared};

    fn encode(packet: &Packet) -> (CmdId, Vec<u8>) {
        let mut body = Vec::new();
        let cmd_id = Version::V72.encode(packet, &mut body).unwrap();
        (cmd_id, body)
    }

    fn sealed(cmd_id: CmdId, head: &PacketHead, body: &[u8]) -> Vec<u8> {
        let mut frame = Vec::new();
        write_frame(cmd_id, &head.encode_to_vec(), body, &mut frame);
        region_pad().apply(&mut frame);
        frame
    }

    fn client_frame(packet: &Packet, seq: u32) -> Vec<u8> {
        let (cmd_id, body) = encode(packet);
        let head = PacketHead { client_sequence_id: seq, ..Default::default() };
        sealed(cmd_id, &head, &body)
    }

    fn ping(seq: u32) -> Packet {
        Packet::PingReq(Box::new(PingReq { seq, ..Default::default() }))
    }

    fn ready(token: u32) -> Packet {
        Packet::EnterSceneReadyReq(Box::new(EnterSceneReadyReq {
            enter_scene_token: token,
            ..Default::default()
        }))
    }

    fn token_request() -> Packet {
        Packet::GetPlayerTokenReq(Box::default())
    }

    fn union_of(packets: &[Packet]) -> Packet {
        let cmd_list = packets
            .iter()
            .map(|packet| {
                let (cmd_id, body) = encode(packet);
                UnionCmd {
                    message_id: cmd_id.0.into(),
                    body,
                    ..Default::default()
                }
            })
            .collect();
        Packet::UnionCmdNotify(Box::new(UnionCmdNotify { cmd_list, ..Default::default() }))
    }

    fn detected(limits: LimitsConfig) -> SessionCore {
        detected_at(limits, Instant::now())
    }

    /// The token request opens the rate window, so `now` is that window's start.
    fn detected_at(limits: LimitsConfig, now: Instant) -> SessionCore {
        let (shared, _commands) = shared(limits);
        let mut core = core(&shared);
        let actions = process_inbound(&mut core, client_frame(&token_request(), 1), now);
        assert!(matches!(
            actions[..],
            [InboundAction::Forward(Packet::GetPlayerTokenReq(_), _)]
        ));
        core
    }

    fn run(core: &mut SessionCore, message: Vec<u8>) -> Vec<InboundAction> {
        process_inbound(core, message, Instant::now())
    }

    /// Ping `seq` or ready `enter_scene_token`, whichever was forwarded.
    fn forwarded_seqs(actions: &[InboundAction]) -> Vec<u32> {
        actions
            .iter()
            .filter_map(|action| match action {
                InboundAction::Forward(Packet::PingReq(ping), _) => Some(ping.seq),
                InboundAction::Forward(Packet::EnterSceneReadyReq(ready), _) => {
                    Some(ready.enter_scene_token)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn first_frame_that_is_not_a_token_request_closes_with_login_unfinished() {
        let (shared, _commands) = shared(LimitsConfig::default());
        let mut core = core(&shared);
        let actions = run(&mut core, client_frame(&ping(1), 1));
        assert!(matches!(
            actions[..],
            [InboundAction::Close(CloseReason::LoginUnfinished)]
        ));
        assert!(core.handle.version.get().is_none());
    }

    #[test]
    fn the_token_request_sets_the_version_and_is_forwarded_with_its_seq() {
        let (shared, _commands) = shared(LimitsConfig::default());
        let mut core = core(&shared);
        let actions = run(&mut core, client_frame(&token_request(), 9));
        let [InboundAction::Forward(Packet::GetPlayerTokenReq(_), head)] = actions[..] else {
            panic!("{actions:?}");
        };
        assert_eq!(head.seq, ClientSeq(9));
        assert_eq!(core.handle.version.get(), Some(&Version::V72));
    }

    #[test]
    fn oversized_message_is_dropped_and_the_session_stays() {
        let mut core = detected(LimitsConfig::default());
        let actions = run(&mut core, vec![0; 300_033]);
        assert!(matches!(
            actions[..],
            [InboundAction::Drop(DropReason::TooLarge)]
        ));
        assert_eq!(
            forwarded_seqs(&run(&mut core, client_frame(&ping(2), 2))),
            [2]
        );
    }

    fn one_second_of(packets_per_window: u32) -> LimitsConfig {
        LimitsConfig {
            packets_per_window,
            window_ms: 1000,
            ..LimitsConfig::default()
        }
    }

    fn closing(limits: LimitsConfig) -> LimitsConfig {
        LimitsConfig { close_on_packet_flood: true, ..limits }
    }

    #[test]
    fn a_flood_keeps_the_session_by_default() {
        let mut core = detected(one_second_of(2));
        let start = Instant::now();
        for seq in 1..=3 {
            let actions = process_inbound(&mut core, client_frame(&ping(seq), seq), start);
            assert_eq!(forwarded_seqs(&actions), [seq]);
        }

        let late = start + Duration::from_millis(1001);
        let actions = process_inbound(&mut core, client_frame(&ping(4), 4), late);
        assert_eq!(forwarded_seqs(&actions), [4]);
    }

    fn server_logs(actions: &[InboundAction]) -> Vec<(ServerLogLevel, String)> {
        actions
            .iter()
            .filter_map(|action| match action {
                InboundAction::Reply(Packet::ServerLogNotify(log)) => {
                    Some((log.log_level, log.server_log.clone()))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_flood_tells_the_client_in_a_server_log_before_the_judging_frame() {
        let start = Instant::now();
        let mut core = detected_at(one_second_of(2), start);
        core.handle.uid.set(Uid(7)).unwrap();
        for seq in 1..=3 {
            let actions = process_inbound(&mut core, client_frame(&ping(seq), seq), start);
            assert!(server_logs(&actions).is_empty());
        }

        let late = start + Duration::from_millis(1001);
        let actions = process_inbound(&mut core, client_frame(&ping(4), 4), late);
        let expected = "Packet recv frequency exceeds max! uid:7, Packet Count:5 in 1001ms";
        assert_eq!(
            server_logs(&actions),
            [(ServerLogLevel::ERROR, expected.to_owned())]
        );
        assert!(matches!(
            actions[..],
            [InboundAction::Reply(_), InboundAction::Forward(..)]
        ));
    }

    #[test]
    fn a_flood_closes_with_packet_freq_too_high_when_asked_to() {
        let mut core = detected(closing(one_second_of(2)));
        let start = Instant::now();
        for seq in 1..=3 {
            let actions = process_inbound(&mut core, client_frame(&ping(seq), seq), start);
            assert_eq!(forwarded_seqs(&actions), [seq]);
        }

        let late = start + Duration::from_millis(1001);
        let actions = process_inbound(&mut core, client_frame(&ping(4), 4), late);
        assert!(matches!(
            actions[..],
            [
                InboundAction::Reply(Packet::ServerLogNotify(_)),
                InboundAction::Close(CloseReason::PacketFreqTooHigh)
            ]
        ));
    }

    #[test]
    fn a_command_past_its_discard_rate_is_dropped_and_the_session_kept() {
        let limit = CmdFrequency {
            discard_packet_freq_limit: 2.0,
            ..CmdFrequency::default()
        };
        let limits = LimitsConfig {
            window_ms: 1000,
            cmd_frequency: [("PingReq".to_owned(), limit)].into(),
            ..LimitsConfig::default()
        };
        let mut core = detected(limits);
        let start = Instant::now();

        let mut actions = Vec::new();
        for seq in 1..=3 {
            actions.extend(process_inbound(
                &mut core,
                client_frame(&ping(seq), seq),
                start,
            ));
        }

        assert_eq!(forwarded_seqs(&actions), [1, 2]);
        assert!(matches!(
            actions[2],
            InboundAction::Drop(DropReason::CmdFrequency)
        ));
        let ready = process_inbound(&mut core, client_frame(&ready(4), 4), start);
        assert_eq!(forwarded_seqs(&ready), [4]);
    }

    #[test]
    fn a_union_counts_once_towards_the_rate() {
        let mut core = detected(closing(one_second_of(3)));
        let start = Instant::now();
        let union = union_of(&[ready(1), ready(2), ready(3), ready(4), ready(5)]);
        let actions = process_inbound(&mut core, client_frame(&union, 5), start);
        assert_eq!(forwarded_seqs(&actions), [1, 2, 3, 4, 5]);

        let late = start + Duration::from_millis(1001);
        let actions = process_inbound(&mut core, client_frame(&ping(6), 6), late);
        assert_eq!(forwarded_seqs(&actions), [6]);
    }

    #[test]
    fn a_frame_that_does_not_open_is_not_counted() {
        let mut core = detected(closing(one_second_of(3)));
        let start = Instant::now();
        for _ in 0..5 {
            let actions = process_inbound(&mut core, vec![0xff; 20], start);
            assert!(matches!(
                actions[..],
                [InboundAction::Drop(DropReason::Frame)]
            ));
        }

        let late = start + Duration::from_millis(1001);
        let actions = process_inbound(&mut core, client_frame(&ping(1), 1), late);
        assert_eq!(forwarded_seqs(&actions), [1]);
    }

    #[test]
    fn eight_bad_frames_in_a_row_close_the_session() {
        let mut core = detected(LimitsConfig::default());
        for _ in 0..7 {
            let actions = run(&mut core, vec![0xff; 20]);
            assert!(matches!(
                actions[..],
                [InboundAction::Drop(DropReason::Frame)]
            ));
        }
        assert_eq!(
            forwarded_seqs(&run(&mut core, client_frame(&ping(1), 1))),
            [1]
        );
        for _ in 0..7 {
            run(&mut core, vec![0xff; 20]);
        }
        let actions = run(&mut core, vec![0xff; 20]);
        assert!(matches!(
            actions[..],
            [InboundAction::Close(CloseReason::ServerKick)]
        ));
    }

    #[test]
    fn an_undecodable_head_is_a_bad_frame() {
        let mut core = detected(LimitsConfig::default());
        let (cmd_id, body) = encode(&ping(1));
        let mut frame = Vec::new();
        write_frame(cmd_id, &[0xff], &body, &mut frame);
        region_pad().apply(&mut frame);
        assert!(matches!(
            run(&mut core, frame)[..],
            [InboundAction::Drop(DropReason::Head)]
        ));
    }

    #[test]
    fn compressed_frame_is_dropped_and_counted() {
        let mut core = detected(LimitsConfig::default());
        let (cmd_id, body) = encode(&ping(1));
        let head = PacketHead { decompressed_len: 8, ..Default::default() };
        let actions = run(&mut core, sealed(cmd_id, &head, &body));
        assert!(matches!(
            actions[..],
            [InboundAction::Drop(DropReason::Compressed)]
        ));
    }

    #[test]
    fn chunked_frame_is_dropped_and_counted() {
        let mut core = detected(LimitsConfig::default());
        let (cmd_id, body) = encode(&ping(1));
        let head = PacketHead {
            chunk_id: 1,
            total_chunks_count: 2,
            ..Default::default()
        };
        let actions = run(&mut core, sealed(cmd_id, &head, &body));
        assert!(matches!(
            actions[..],
            [InboundAction::Drop(DropReason::Chunked)]
        ));
    }

    #[test]
    fn every_ping_is_forwarded() {
        let mut core = detected(LimitsConfig::default());
        for seq in 1..=5 {
            let actions = run(&mut core, client_frame(&ping(seq), seq));
            let [InboundAction::Forward(Packet::PingReq(_), head)] = actions[..] else {
                panic!("{actions:?}");
            };
            assert_eq!(head.seq, ClientSeq(seq));
        }
    }

    #[test]
    fn union_is_split_in_list_order() {
        let mut core = detected(LimitsConfig::default());
        let actions = run(
            &mut core,
            client_frame(&union_of(&[ready(3), ready(1), ready(2)]), 7),
        );
        assert_eq!(forwarded_seqs(&actions), [3, 1, 2]);
        assert!(actions.iter().all(
            |action| matches!(action, InboundAction::Forward(_, head) if head.seq == ClientSeq(7))
        ));
    }

    #[test]
    fn forwarded_packets_carry_the_head_sent_ms_and_union_entries_share_it() {
        let mut core = detected(LimitsConfig::default());
        let stamped = |packet: &Packet, sent_ms| {
            let (cmd_id, body) = encode(packet);
            let head = PacketHead {
                client_sequence_id: 4,
                sent_ms,
                ..Default::default()
            };
            sealed(cmd_id, &head, &body)
        };

        let union = union_of(&[ready(1), ready(2)]);
        let actions = run(&mut core, stamped(&union, 1_795_046_400_123));
        let sent: Vec<_> = actions
            .iter()
            .map(|action| match action {
                InboundAction::Forward(_, head) => head.sent_ms,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(sent, [Some(UnixMillis(1_795_046_400_123)); 2]);

        let unstamped = run(&mut core, stamped(&ping(5), 0));
        let [InboundAction::Forward(_, head)] = unstamped[..] else {
            panic!("{unstamped:?}");
        };
        assert_eq!(head.sent_ms, None);
    }

    #[test]
    fn only_a_ping_or_scene_init_finish_carries_a_nonzero_rtt() {
        let scene_init = Packet::SceneInitFinishReq(Box::default());

        assert_eq!(rtt_stamp(&ping(1), 87), Some(87));
        assert_eq!(rtt_stamp(&scene_init, 87), Some(87));
        assert_eq!(rtt_stamp(&ready(1), 87), None);
        assert_eq!(rtt_stamp(&ping(1), 0), None);
    }

    #[test]
    fn a_forwarded_ping_carries_the_sessions_kcp_rtt() {
        let mut core = detected(LimitsConfig::default());
        core.handle.set_rtt(Duration::from_millis(87));

        let actions = run(&mut core, client_frame(&ping(1), 1));

        let [InboundAction::Forward(_, head)] = actions[..] else {
            panic!("{actions:?}");
        };
        assert_eq!(head.rtt_ms, Some(87));
    }

    #[test]
    fn nested_union_entry_is_dropped() {
        let mut core = detected(LimitsConfig::default());
        let inner = union_of(&[ready(9)]);
        let union = union_of(&[ready(1), inner, token_request(), ready(2)]);
        let actions = run(&mut core, client_frame(&union, 3));
        assert_eq!(forwarded_seqs(&actions), [1, 2]);
        let drops = actions
            .iter()
            .filter(|action| matches!(action, InboundAction::Drop(DropReason::Union)))
            .count();
        assert_eq!(drops, 2);
    }

    #[test]
    fn a_ping_inside_a_union_is_dropped() {
        let mut core = detected(LimitsConfig::default());
        let actions = run(&mut core, client_frame(&union_of(&[ping(1)]), 3));
        assert!(matches!(
            actions[..],
            [InboundAction::Drop(DropReason::Union)]
        ));
    }

    #[test]
    fn union_over_the_entry_limit_is_dropped() {
        let mut core = detected(LimitsConfig { max_union_entries: 2, ..LimitsConfig::default() });
        let actions = run(
            &mut core,
            client_frame(&union_of(&[ready(1), ready(2), ready(3)]), 3),
        );
        assert!(matches!(
            actions[..],
            [InboundAction::Drop(DropReason::Union)]
        ));
    }

    #[test]
    fn unknown_cmd_id_is_dropped() {
        let mut core = detected(LimitsConfig::default());
        let unused = (1..=u16::MAX)
            .map(CmdId)
            .find(|cmd_id| Version::V72.kind(*cmd_id).is_none())
            .unwrap();
        let actions = run(&mut core, sealed(unused, &PacketHead::default(), &[]));
        assert!(matches!(
            actions[..],
            [InboundAction::Drop(DropReason::UnknownCmd)]
        ));
    }

    #[test]
    fn invalid_entity_id_is_dropped_as_decode() {
        let error = ProtoError::Decode {
            kind: MessageKind::PingReq,
            source: DecodeError::InvalidEntityId { field: 1 },
        };
        assert_eq!(decode_drop_reason(&error), DropReason::Decode);
        let unknown = ProtoError::UnknownCmdId { version: "v72", cmd_id: CmdId(1) };
        assert_eq!(decode_drop_reason(&unknown), DropReason::UnknownCmd);
    }

    #[test]
    fn a_body_that_does_not_decode_is_dropped_as_decode() {
        let mut core = detected(LimitsConfig::default());
        let (cmd_id, _) = encode(&ping(1));
        let actions = run(
            &mut core,
            sealed(cmd_id, &PacketHead::default(), &[0x0a, 0x05]),
        );
        assert!(matches!(
            actions[..],
            [InboundAction::Drop(DropReason::Decode)]
        ));
    }
}
