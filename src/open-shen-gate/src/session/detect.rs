use open_shen_proto::{CmdId, DetectError, Packet, TicketReading, Version, detect};
use open_shen_transport::{GateTicket, Region};
use tracing::{debug, warn};

use crate::throttle::Throttle;

/// How the session's version was chosen.
///
/// The in-game checks read it off the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DetectedBy {
    Ticket,
    CmdId,
}

#[derive(Debug)]
pub(crate) struct Detected {
    pub version: Version,
    pub by: DetectedBy,
    /// The verified ticket's text, `OSRELWin7.2.0`. The game picks its hotfix entry by it.
    pub client_version: Option<String>,
    /// The `GetPlayerTokenReq`, decoded under `version`.
    pub packet: Packet,
}

/// Reads the first frame under every version it could be.
///
/// A bad ticket only falls back.
pub(crate) fn detect_version(
    cmd_id: CmdId,
    body: &[u8],
    server_public: &rsa::PublicKey,
    region: &Region,
) -> Result<Detected, DetectError> {
    let candidates = Version::first_packet_candidates(cmd_id);
    detect_among(&candidates, cmd_id, body, server_public, region)
}

fn detect_among(
    candidates: &[Version],
    cmd_id: CmdId,
    body: &[u8],
    server_public: &rsa::PublicKey,
    region: &Region,
) -> Result<Detected, DetectError> {
    let mut decoded = Vec::new();
    for &candidate in candidates {
        match candidate.decode(cmd_id, body) {
            Ok(Packet::GetPlayerTokenReq(request)) => {
                let ticket = ticket_version(&request.ticket, server_public, region);
                decoded.push((candidate, ticket, Packet::GetPlayerTokenReq(request)));
            }
            Ok(other) => debug!(
                "first frame decodes as {:?} under {candidate:?}",
                other.kind()
            ),
            Err(error) => debug!("first frame does not decode under {candidate:?}: {error}"),
        }
    }

    let readings: Vec<TicketReading> = decoded
        .iter()
        .map(|(decoded_as, ticket, _)| TicketReading {
            decoded_as: *decoded_as,
            ticket: ticket.as_ref().map(|(version, _)| *version),
        })
        .collect();

    let version = detect(cmd_id, &readings)?;
    let (_, ticket, packet) = decoded
        .into_iter()
        .find(|(decoded_as, ..)| *decoded_as == version)
        .expect("detect picks one of the readings");
    let (by, client_version) = match ticket {
        Some((_, text)) => (DetectedBy::Ticket, Some(text)),
        None => (DetectedBy::CmdId, None),
    };

    Ok(Detected { version, by, client_version, packet })
}

/// The version a verified ticket for this region names, with its text, else `None`.
fn ticket_version(
    text: &str,
    server_public: &rsa::PublicKey,
    region: &Region,
) -> Option<(Version, String)> {
    static REFUSED: Throttle = Throttle::new();
    if text.is_empty() {
        return None;
    }

    let ticket = match GateTicket::parse(text, server_public) {
        Ok(ticket) => ticket,
        Err(error) => {
            if let Some(count) = REFUSED.hit() {
                warn!("gate ticket refused, falling back to the cmd id ({count} so far): {error}");
            }
            return None;
        }
    };

    if ticket.region != *region {
        if let Some(count) = REFUSED.hit() {
            let other = ticket.region.as_str();
            warn!("gate ticket for region {other}, falling back to the cmd id ({count} so far)");
        }
        return None;
    }

    let Some(version) = Version::from_client_version(&ticket.client_version) else {
        debug!(
            "gate ticket names {}, which this gate lacks",
            ticket.client_version
        );
        return None;
    };

    Some((version, ticket.client_version))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::GetPlayerTokenReq;
    use open_shen_proto::{MessageKind, Version};

    use super::*;
    use crate::session::testing::{REGION, keys};

    fn token_request(ticket: &str) -> (CmdId, Vec<u8>) {
        token_request_in(Version::V72, ticket)
    }

    fn token_request_in(version: Version, ticket: &str) -> (CmdId, Vec<u8>) {
        let packet = Packet::GetPlayerTokenReq(Box::new(GetPlayerTokenReq {
            ticket: ticket.into(),
            account_uid: "1".into(),
            ..Default::default()
        }));
        let mut body = Vec::new();
        let cmd_id = version.encode(&packet, &mut body).unwrap();
        (cmd_id, body)
    }

    fn signed(client_version: &str, region: &str) -> String {
        let ticket = GateTicket {
            client_version: client_version.into(),
            region: Region::new(region).unwrap(),
        };
        ticket.encode_signed(&keys())
    }

    fn run(ticket: &str) -> Result<Detected, DetectError> {
        run_in(Version::V72, ticket)
    }

    fn run_in(version: Version, ticket: &str) -> Result<Detected, DetectError> {
        let (cmd_id, body) = token_request_in(version, ticket);
        let region = Region::new(REGION).unwrap();
        detect_version(cmd_id, &body, &keys().server_public(), &region)
    }

    fn assert_detected(result: Result<Detected, DetectError>, by: DetectedBy) {
        let detected = result.unwrap();
        assert_eq!(detected.version, Version::V72);
        assert_eq!(detected.by, by);
        assert_eq!(detected.client_version.is_some(), by == DetectedBy::Ticket);
        assert_eq!(detected.packet.kind(), MessageKind::GetPlayerTokenReq);
    }

    #[test]
    fn first_frame_that_is_not_a_token_request_is_unknown() {
        let mut body = Vec::new();
        let ping = Packet::PingReq(Box::default());
        let cmd_id = Version::V72.encode(&ping, &mut body).unwrap();
        let region = Region::new(REGION).unwrap();
        let result = detect_version(cmd_id, &body, &keys().server_public(), &region);
        assert_eq!(result.unwrap_err(), DetectError::Unknown(cmd_id));
    }

    #[test]
    fn ticket_naming_the_decoded_version_selects_it() {
        assert_detected(run(&signed("OSRELWin7.2.0", REGION)), DetectedBy::Ticket);
    }

    #[test]
    fn a_verified_ticket_hands_over_its_client_version_text() {
        let detected = run(&signed("OSRELWin7.2.0", REGION)).unwrap();
        assert_eq!(detected.client_version.as_deref(), Some("OSRELWin7.2.0"));
    }

    #[test]
    fn missing_ticket_falls_back_to_the_cmd_id() {
        assert_detected(run(""), DetectedBy::CmdId);
    }

    #[test]
    fn undecodable_ticket_falls_back_to_the_cmd_id() {
        assert_detected(run("not a ticket"), DetectedBy::CmdId);
    }

    #[test]
    fn ticket_with_a_bad_signature_falls_back_to_the_cmd_id() {
        let altered = signed("OSRELWin7.2.0", REGION).replacen("7.2.0", "7.2.1", 1);
        assert_detected(run(&altered), DetectedBy::CmdId);
    }

    #[test]
    fn ticket_for_another_region_falls_back_to_the_cmd_id() {
        assert_detected(run(&signed("OSRELWin7.2.0", "other")), DetectedBy::CmdId);
    }

    #[test]
    fn ticket_naming_a_version_this_gate_lacks_falls_back_to_the_cmd_id() {
        assert_detected(run(&signed("OSRELWin1.0.0", REGION)), DetectedBy::CmdId);
    }

    #[test]
    fn a_7_3_ticket_selects_v73() {
        let detected = run_in(Version::V73, &signed("OSRELWin7.3.0", REGION)).unwrap();
        assert_eq!(detected.version, Version::V73);
        assert_eq!(detected.by, DetectedBy::Ticket);
        assert_eq!(detected.client_version.as_deref(), Some("OSRELWin7.3.0"));
    }

    #[test]
    fn a_7_2_ticket_on_a_7_3_token_request_is_a_mismatch() {
        let result = run_in(Version::V73, &signed("OSRELWin7.2.0", REGION));
        let mismatch = DetectError::TicketMismatch { ticket: Version::V72, packet: Version::V73 };
        assert_eq!(result.unwrap_err(), mismatch);
    }

    #[test]
    fn a_7_3_token_request_without_a_ticket_is_read_by_its_cmd_id() {
        let detected = run_in(Version::V73, "").unwrap();
        assert_eq!(detected.version, Version::V73);
        assert_eq!(detected.by, DetectedBy::CmdId);
    }

    #[test]
    fn ambiguous_candidates_without_a_ticket_close() {
        let (cmd_id, body) = token_request("");
        let region = Region::new(REGION).unwrap();
        let both = [Version::V72, Version::V72];
        let result = detect_among(&both, cmd_id, &body, &keys().server_public(), &region);
        assert!(matches!(result, Err(DetectError::Ambiguous { .. })));
    }
}
