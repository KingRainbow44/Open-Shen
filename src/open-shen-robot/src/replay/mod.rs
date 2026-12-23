//! Sends a recording's client packets on their recorded schedule and keeps every reply.

pub(crate) mod client;
mod rewrite;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use open_shen_crypto::{ServerSeed, SessionSeed, session_pad};
use open_shen_proto::{CmdId, Version};
use serde_json::{Value as Json, json};
use time::OffsetDateTime;
use tokio::time::{Duration, Instant};

use crate::codec::{CodecError, decode_server, encode_client};
use crate::recording::{Body, Received, Sent};
use crate::replay::client::{ClientError, GateSession, Login, Region};
use crate::replay::rewrite::Rewriter;

/// Replies a later packet may need a value from. The client never sends past them unanswered.
const ANCHOR_KINDS: [&str; 6] = [
    "GetPlayerTokenRsp",
    "PlayerLoginRsp",
    "PlayerEnterSceneNotify",
    "EnterSceneReadyRsp",
    "SceneInitFinishRsp",
    "EnterSceneDoneRsp",
];
const ANCHOR_WAIT: Duration = Duration::from_secs(10);
const ANCHOR_POLL: Duration = Duration::from_millis(20);

#[derive(Debug, thiserror::Error)]
pub(crate) enum ReplayError {
    #[error("{0}")]
    Client(#[from] ClientError),
    #[error("{0}")]
    Codec(#[from] CodecError),
    #[error("hex body of cmd {0}")]
    Hex(u16),
    #[error("no {0} within {ANCHOR_WAIT:?}")]
    AnchorMissing(String),
    #[error("GetPlayerTokenRsp without a seed")]
    NoSeed,
}

pub(crate) struct Replay<'a> {
    pub version: Version,
    pub sent: &'a [Sent],
    pub golden: &'a [Received],
    pub recorded_at: OffsetDateTime,
    pub settle: Duration,
}

/// What came back, timed from the first packet sent, kept even when the replay stopped early.
pub(crate) async fn run(
    replay: Replay<'_>,
    login: &Login,
    region: Region,
) -> (Vec<Received>, Result<(), ReplayError>) {
    let clock_shift = (OffsetDateTime::now_utc() - replay.recorded_at).whole_seconds();

    let gate = match GateSession::connect(region.gate, region.pad).await {
        Ok(gate) => gate,
        Err(error) => return (Vec::new(), Err(error.into())),
    };

    let mut state = State {
        version: replay.version,
        gate,
        rewriter: Rewriter::new(replay.golden, clock_shift),
        replies: Vec::new(),
        started: Instant::now(),
        lag: Duration::ZERO,
    };
    let outcome = state.play(&replay, login, &region.ticket).await;

    (state.replies, outcome)
}

struct State {
    version: Version,
    gate: GateSession,
    rewriter: Rewriter,
    replies: Vec<Received>,
    started: Instant,
    /// How far the replay runs behind the recording, from the anchors it waited on.
    lag: Duration,
}

impl State {
    async fn play(
        &mut self,
        replay: &Replay<'_>,
        login: &Login,
        ticket: &str,
    ) -> Result<(), ReplayError> {
        for packet in replay.sent {
            for anchor in anchors_before(replay.golden, packet.at_ms) {
                self.wait_for(&anchor).await?;
            }
            self.collect(self.due(packet.at_ms)).await?;

            let (cmd_id, body) = encode(self.version, packet, &self.rewriter, login, ticket)?;
            self.gate.send(cmd_id, &body).await?;
        }

        let last = replay.golden.iter().map(|reply| reply.at_ms);
        let end = last
            .chain(replay.sent.last().map(|packet| packet.at_ms))
            .max();

        self.collect(self.due(end.unwrap_or(0)) + replay.settle)
            .await?;

        Ok(self.gate.disconnect().await?)
    }

    fn due(&self, at_ms: u64) -> Instant {
        self.started + self.lag + Duration::from_millis(at_ms)
    }

    async fn collect(&mut self, until: Instant) -> Result<(), ReplayError> {
        for frame in self.gate.poll(until).await? {
            let (kind, body) = decode_server(self.version, frame.cmd_id, &frame.body)?;
            if kind == "GetPlayerTokenRsp" {
                let seed = integer(&body["secret_key_seed"]).ok_or(ReplayError::NoSeed)?;
                self.gate
                    .switch_to_session(session_pad(SessionSeed::plain(ServerSeed(seed))));
            }

            self.rewriter.learn(&kind, &body);
            let at_ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
            self.replies.push(Received { at_ms, kind, body });
        }

        Ok(())
    }

    /// Waits for the anchor and moves the schedule back by however late it came.
    async fn wait_for(&mut self, anchor: &Anchor) -> Result<(), ReplayError> {
        let deadline = Instant::now() + ANCHOR_WAIT;

        loop {
            let mut arrivals = self
                .replies
                .iter()
                .filter(|reply| reply.kind == anchor.kind);
            if let Some(arrived) = arrivals.nth(anchor.count - 1) {
                let late = arrived.at_ms.saturating_sub(anchor.at_ms);
                self.lag = self.lag.max(Duration::from_millis(late));
                return Ok(());
            }

            if Instant::now() >= deadline {
                return Err(ReplayError::AnchorMissing(anchor.kind.to_owned()));
            }

            self.collect(Instant::now() + ANCHOR_POLL).await?;
        }
    }
}

#[derive(Debug, PartialEq)]
struct Anchor {
    kind: &'static str,
    /// The n-th reply of `kind`, from 1.
    count: usize,
    /// When the recording got it.
    at_ms: u64,
}

/// The last reply of each anchor kind the recording had by `at_ms`.
fn anchors_before(golden: &[Received], at_ms: u64) -> Vec<Anchor> {
    let mut anchors: Vec<Anchor> = Vec::new();

    for reply in golden.iter().filter(|reply| reply.at_ms <= at_ms) {
        let Some(&kind) = ANCHOR_KINDS.iter().find(|kind| **kind == reply.kind) else {
            continue;
        };
        match anchors.iter_mut().find(|anchor| anchor.kind == kind) {
            Some(anchor) => {
                anchor.count += 1;
                anchor.at_ms = reply.at_ms;
            }
            None => anchors.push(Anchor { kind, count: 1, at_ms: reply.at_ms }),
        }
    }

    anchors
}

fn encode(
    version: Version,
    packet: &Sent,
    rewriter: &Rewriter,
    login: &Login,
    ticket: &str,
) -> Result<(CmdId, Vec<u8>), ReplayError> {
    let body = match &packet.body {
        Body::Hex(hex) => return Ok((CmdId(packet.cmd_id), from_hex(hex, packet.cmd_id)?)),
        Body::Json(json) => json,
    };
    let kind = packet.kind.as_deref().unwrap_or_default();

    if !packet.union.is_empty() {
        return encode_union(version, packet, rewriter, login, ticket);
    }

    let mut body = body.clone();
    rewriter.rewrite(&mut body);
    with_login(kind, &mut body, login, ticket);

    Ok(encode_client(version, kind, &body)?)
}

fn encode_union(
    version: Version,
    packet: &Sent,
    rewriter: &Rewriter,
    login: &Login,
    ticket: &str,
) -> Result<(CmdId, Vec<u8>), ReplayError> {
    let mut cmd_list = Vec::with_capacity(packet.union.len());

    for entry in &packet.union {
        let (cmd_id, body) = encode(version, entry, rewriter, login, ticket)?;
        cmd_list.push(json!({ "message_id": cmd_id.0, "body": STANDARD.encode(body) }));
    }

    Ok(encode_client(
        version,
        "UnionCmdNotify",
        &json!({ "cmd_list": cmd_list }),
    )?)
}

/// The recording's account, token and seed exchange swapped for this replay's.
fn with_login(kind: &str, body: &mut Json, login: &Login, ticket: &str) {
    let Some(object) = body.as_object_mut() else {
        return;
    };
    match kind {
        "GetPlayerTokenReq" => {
            object.insert("account_uid".into(), json!(login.account_id));
            object.insert("account_token".into(), json!(login.combo_token));
            object.insert("ticket".into(), json!(ticket));
            object.remove("key_id");
            object.remove("client_rand_key");
        }
        "PlayerLoginReq" => {
            object.insert("token".into(), json!(login.combo_token));
        }
        _ => {}
    }
}

fn integer(json: &Json) -> Option<u64> {
    json.as_u64().or_else(|| json.as_str()?.parse().ok())
}

fn from_hex(hex: &str, cmd_id: u16) -> Result<Vec<u8>, ReplayError> {
    if !hex.len().is_multiple_of(2) {
        return Err(ReplayError::Hex(cmd_id));
    }

    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).map_err(|_| ReplayError::Hex(cmd_id)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(at_ms: u64, kind: &str) -> Received {
        Received { at_ms, kind: kind.into(), body: json!({}) }
    }

    #[test]
    fn a_packet_waits_for_the_last_anchor_of_each_kind_the_recording_had_by_its_time() {
        let golden = [
            reply(10, "GetPlayerTokenRsp"),
            reply(20, "PlayerDataNotify"),
            reply(30, "PlayerEnterSceneNotify"),
            reply(40, "PlayerLoginRsp"),
            reply(50, "PlayerEnterSceneNotify"),
        ];
        let anchor = |kind, count, at_ms| Anchor { kind, count, at_ms };
        assert_eq!(anchors_before(&golden, 5), vec![]);
        assert_eq!(
            anchors_before(&golden, 45),
            vec![
                anchor("GetPlayerTokenRsp", 1, 10),
                anchor("PlayerEnterSceneNotify", 1, 30),
                anchor("PlayerLoginRsp", 1, 40),
            ]
        );
        assert_eq!(
            anchors_before(&golden, 50)[1],
            anchor("PlayerEnterSceneNotify", 2, 50)
        );
    }

    #[test]
    fn the_token_request_carries_this_replays_login_and_ticket_and_no_key() {
        let login = Login {
            account_id: "3".into(),
            combo_token: "combo".into(),
        };
        let mut body = json!({"account_uid": "10", "account_token": "old", "key_id": 5, "client_rand_key": "x", "ticket": "t", "lang": 1});
        with_login("GetPlayerTokenReq", &mut body, &login, "fresh");
        assert_eq!(
            body,
            json!({"account_uid": "3", "account_token": "combo", "ticket": "fresh", "lang": 1})
        );
    }
}
