use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use open_shen_crypto::{RsaKeys, verify_server};

use crate::address::identity::Region;
use crate::address::subject::SubjectError;

const MAX_VERSION_LEN: usize = 32;

/// Dispatch's word to the gate on the client's version and region, signed with the server key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateTicket {
    pub client_version: String,
    pub region: Region,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TicketError {
    #[error("ticket is empty")]
    Empty,
    #[error("ticket does not start with os1:")]
    UnknownFormat,
    /// Any count but 3 or 4.
    ///
    /// Three fields is an unsigned ticket, `Signature`.
    #[error("ticket has {0} fields, expected 4")]
    Shape(usize),
    #[error("ticket signature is missing or does not verify")]
    Signature,
    #[error("client version {0:?} is not [A-Za-z0-9.]{{1,32}}")]
    BadVersion(String),
    #[error("region: {0}")]
    Region(#[from] SubjectError),
}

impl GateTicket {
    pub const PREFIX: &'static str = "os1";

    /// `os1:<client_version>:<region>`, at most 80 bytes: the signed part.
    pub fn body(&self) -> String {
        format!(
            "{}:{}:{}",
            Self::PREFIX,
            self.client_version,
            self.region.as_str()
        )
    }

    /// `<body>:<sig>`, `sig` the unpadded base64url SHA256withRSA of `body` by the server key.
    pub fn encode_signed(&self, keys: &RsaKeys) -> String {
        let body = self.body();
        let sig = URL_SAFE_NO_PAD.encode(keys.sign_server(body.as_bytes()));

        format!("{body}:{sig}")
    }

    /// Version and region are checked only after the signature verifies.
    pub fn parse(text: &str, server: &rsa::PublicKey) -> Result<Self, TicketError> {
        if text.is_empty() {
            return Err(TicketError::Empty);
        }

        let fields: Vec<&str> = text.split(':').collect();
        if fields[0] != Self::PREFIX {
            return Err(TicketError::UnknownFormat);
        }

        let [_, version, region, sig] = fields[..] else {
            return Err(match fields.len() {
                3 => TicketError::Signature,
                count => TicketError::Shape(count),
            });
        };

        let body = &text[..text.len() - sig.len() - 1];
        let sig = URL_SAFE_NO_PAD
            .decode(sig)
            .map_err(|_| TicketError::Signature)?;
        if sig.is_empty() || !verify_server(server, body.as_bytes(), &sig) {
            return Err(TicketError::Signature);
        }

        if !is_client_version(version) {
            return Err(TicketError::BadVersion(version.to_owned()));
        }

        Ok(Self {
            client_version: version.to_owned(),
            region: Region::new(region)?,
        })
    }
}

fn is_client_version(text: &str) -> bool {
    (1..=MAX_VERSION_LEN).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.')
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn keys(dir: &str) -> RsaKeys {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(dir);
        RsaKeys::load(&path).expect("test keys load")
    }

    fn ticket(version: &str, region: &str) -> GateTicket {
        GateTicket {
            client_version: version.to_owned(),
            region: Region::new(region).unwrap(),
        }
    }

    fn signed(body: &str, keys: &RsaKeys) -> String {
        format!(
            "{body}:{}",
            URL_SAFE_NO_PAD.encode(keys.sign_server(body.as_bytes()))
        )
    }

    #[test]
    fn ticket_round_trips_through_encode_and_parse() {
        let keys = keys("keys");
        let ticket = ticket("OSRELWin7.2.0", "dev");
        let text = ticket.encode_signed(&keys);
        assert!(text.starts_with("os1:OSRELWin7.2.0:dev:"));
        assert_eq!(GateTicket::parse(&text, &keys.server_public()), Ok(ticket));
    }

    #[test]
    fn ticket_parse_rejects_unknown_prefix_wrong_shape_and_bad_version() {
        let keys = keys("keys");
        let public = keys.server_public();
        assert_eq!(GateTicket::parse("", &public), Err(TicketError::Empty));
        let os2 = signed("os2:OSRELWin7.2.0:dev", &keys);
        assert_eq!(
            GateTicket::parse(&os2, &public),
            Err(TicketError::UnknownFormat)
        );
        let five = format!("{}:extra", signed("os1:OSRELWin7.2.0:dev", &keys));
        assert_eq!(
            GateTicket::parse(&five, &public),
            Err(TicketError::Shape(5))
        );
        assert_eq!(
            GateTicket::parse("os1:x", &public),
            Err(TicketError::Shape(2))
        );
        let spaced = signed("os1:OSREL Win7.2.0:dev", &keys);
        let error = TicketError::BadVersion("OSREL Win7.2.0".into());
        assert_eq!(GateTicket::parse(&spaced, &public), Err(error));
        let long = signed(&format!("os1:{}:dev", "7".repeat(33)), &keys);
        assert!(matches!(
            GateTicket::parse(&long, &public),
            Err(TicketError::BadVersion(_))
        ));
        let empty = signed("os1::dev", &keys);
        assert_eq!(
            GateTicket::parse(&empty, &public),
            Err(TicketError::BadVersion(String::new()))
        );
    }

    #[test]
    fn ticket_parse_rejects_the_reserved_region_name() {
        let keys = keys("keys");
        let global = signed("os1:OSRELWin7.2.0:global", &keys);
        assert_eq!(
            GateTicket::parse(&global, &keys.server_public()),
            Err(TicketError::Region(SubjectError::ReservedRegion))
        );
    }

    #[test]
    fn the_signed_part_fits_in_80_bytes() {
        let longest = ticket(&"7".repeat(MAX_VERSION_LEN), &"r".repeat(32));
        assert!(longest.body().len() <= 80, "{}", longest.body().len());
        assert_eq!(
            ticket("OSRELWin7.2.0", "dev").body(),
            "os1:OSRELWin7.2.0:dev"
        );
    }

    #[test]
    fn a_ticket_with_an_altered_field_fails_the_signature() {
        let keys = keys("keys");
        let text = ticket("OSRELWin7.2.0", "dev").encode_signed(&keys);
        let altered = text.replacen("OSRELWin7.2.0", "OSRELWin7.1.0", 1);
        assert_eq!(
            GateTicket::parse(&altered, &keys.server_public()),
            Err(TicketError::Signature)
        );
    }

    #[test]
    fn an_unsigned_or_empty_signature_ticket_is_a_signature_error() {
        let public = keys("keys").server_public();
        for text in [
            "os1:OSRELWin7.2.0:dev",
            "os1:OSRELWin7.2.0:dev:",
            "os1:OSRELWin7.2.0:dev:!!",
        ] {
            assert_eq!(
                GateTicket::parse(text, &public),
                Err(TicketError::Signature),
                "{text}"
            );
        }
    }

    #[test]
    fn a_ticket_signed_by_another_key_fails_the_signature() {
        let text = ticket("OSRELWin7.2.0", "dev").encode_signed(&keys("other-keys"));
        assert_eq!(
            GateTicket::parse(&text, &keys("keys").server_public()),
            Err(TicketError::Signature)
        );
    }
}
