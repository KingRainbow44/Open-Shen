//! One recorded check: the client's packets, the server's golden replies and the check file.

pub(crate) mod log;

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;

use open_shen_proto::Version;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use time::OffsetDateTime;

use crate::recording::log::{Direction, LoggedBody, LoggedPacket};

pub(crate) const CHECK_FILE: &str = "check.toml";
pub(crate) const CLIENT_FILE: &str = "client.ndjson";
pub(crate) const GOLDEN_FILE: &str = "golden.ndjson";
pub(crate) const REPLIES_FILE: &str = "replies.ndjson";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Body {
    Json(Json),
    /// A body the gate could not decode, sent again byte for byte.
    Hex(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Sent {
    pub at_ms: u64,
    pub cmd_id: u16,
    pub kind: Option<String>,
    #[serde(flatten)]
    pub body: Body,
    /// The entries of a `UnionCmdNotify`, rebuilt around them on replay.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub union: Vec<Sent>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Received {
    pub at_ms: u64,
    pub kind: String,
    pub body: Json,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct CheckFile {
    pub check: String,
    /// The codec name of the recorded client.
    #[serde(default = "unnamed_version")]
    pub version: String,
    /// The `**In-game:**` line the recording stands for.
    pub test: String,
    pub account_id: u32,
    pub uid: u32,
    pub source: String,
    pub session: u32,
    pub from: String,
    pub until: String,
    /// Reply kinds the check asserts on. Empty compares every reply.
    #[serde(default)]
    pub watch: Vec<String>,
    /// `Kind.path.to.field`, `*` for any kind, key or list element.
    #[serde(default)]
    pub ignore: Vec<String>,
}

/// Recordings older than the `version` key are all of the 7.2 client.
fn unnamed_version() -> String {
    Version::V72.name().to_owned()
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Recorded {
    pub version: Option<Version>,
    pub sent: Vec<Sent>,
    pub golden: Vec<Received>,
}

/// One session's packets between `from` and `until`, times counted from its first packet.
pub(crate) fn extract(
    packets: impl IntoIterator<Item = LoggedPacket>,
    session: u32,
    from: OffsetDateTime,
    until: OffsetDateTime,
) -> Recorded {
    let mut recorded = Recorded::default();
    let mut start = None;

    for packet in packets {
        if packet.session != session || packet.at < from || packet.at > until {
            continue;
        }

        recorded.version = recorded.version.or(packet.version);
        let start = *start.get_or_insert(packet.at);
        let at_ms = u64::try_from((packet.at - start).whole_milliseconds()).unwrap_or(0);

        match packet.direction {
            Direction::ClientToServer => add_sent(&mut recorded.sent, packet, at_ms),
            Direction::ServerToClient => {
                let (Some(kind), LoggedBody::Json(text)) = (packet.kind, packet.body) else {
                    continue;
                };
                let Ok(body) = serde_json::from_str(&text) else {
                    continue;
                };
                recorded.golden.push(Received { at_ms, kind, body });
            }
        }
    }

    recorded
}

fn add_sent(sent: &mut Vec<Sent>, packet: LoggedPacket, at_ms: u64) {
    let body = match packet.body {
        LoggedBody::Json(text) => match serde_json::from_str(&text) {
            Ok(json) => Body::Json(json),
            Err(_) => return,
        },
        LoggedBody::Hex(hex) => Body::Hex(hex),
    };

    let entry = Sent {
        at_ms,
        cmd_id: packet.cmd_id,
        kind: packet.kind,
        body,
        union: Vec::new(),
    };

    if !packet.union {
        sent.push(entry);
        return;
    }

    // The gate logs a `UnionCmdNotify` line first, then one line per entry.
    if let Some(parent) = sent.last_mut() {
        parent.union.push(entry);
    }
}

pub(crate) fn write_ndjson<T: Serialize>(path: &Path, items: &[T]) -> io::Result<()> {
    let mut out = io::BufWriter::new(fs::File::create(path)?);

    for item in items {
        serde_json::to_writer(&mut out, item)?;
        out.write_all(b"\n")?;
    }

    out.flush()
}

pub(crate) fn read_ndjson<T: DeserializeOwned>(path: &Path) -> io::Result<Vec<T>> {
    let reader = io::BufReader::new(fs::File::open(path)?);
    let mut items = Vec::new();

    for line in reader.lines() {
        let line = line?;
        if !line.trim().is_empty() {
            items.push(serde_json::from_str(&line)?);
        }
    }

    Ok(items)
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::*;

    fn packet(
        seconds: i64,
        session: u32,
        direction: Direction,
        kind: &str,
        union: bool,
    ) -> LoggedPacket {
        LoggedPacket {
            at: OffsetDateTime::UNIX_EPOCH + Duration::seconds(seconds),
            session,
            version: (seconds > 10).then_some(Version::V73),
            direction,
            kind: Some(kind.into()),
            cmd_id: 1,
            union,
            body: LoggedBody::Json("{}".into()),
        }
    }

    #[test]
    fn extract_keeps_one_session_in_the_window_with_union_entries_nested() {
        let lines = [
            packet(9, 1, Direction::ClientToServer, "PingReq", false),
            packet(10, 1, Direction::ClientToServer, "UnionCmdNotify", false),
            packet(
                10,
                1,
                Direction::ClientToServer,
                "CombatInvocationsNotify",
                true,
            ),
            packet(11, 2, Direction::ClientToServer, "PingReq", false),
            packet(12, 1, Direction::ServerToClient, "PingRsp", false),
            packet(30, 1, Direction::ClientToServer, "PingReq", false),
        ];
        let from = OffsetDateTime::UNIX_EPOCH + Duration::seconds(10);
        let until = OffsetDateTime::UNIX_EPOCH + Duration::seconds(20);
        let recorded = extract(lines, 1, from, until);

        assert_eq!(recorded.version, Some(Version::V73));
        assert_eq!(recorded.sent.len(), 1);
        assert_eq!(recorded.sent[0].kind.as_deref(), Some("UnionCmdNotify"));
        assert_eq!(recorded.sent[0].union.len(), 1);
        assert_eq!(recorded.golden.len(), 1);
        assert_eq!(recorded.golden[0].at_ms, 2000);
    }

    #[test]
    fn a_sent_packet_round_trips_through_its_ndjson_line() {
        let sent = Sent {
            at_ms: 5,
            cmd_id: 9,
            kind: None,
            body: Body::Hex("0801".into()),
            union: Vec::new(),
        };
        let line = serde_json::to_string(&sent).unwrap();
        assert_eq!(line, r#"{"at_ms":5,"cmd_id":9,"kind":null,"hex":"0801"}"#);
        assert_eq!(serde_json::from_str::<Sent>(&line).unwrap(), sent);
    }
}
