use open_shen_transport::Region;
use open_shen_types::{AccountId, Uid};

use crate::accounts::token::{TokenSecret, sha256_hex};

/// `<region>.<uid>.<32 alphanumerics>`; only the SHA-256 of the whole string is stored.
#[derive(Clone, PartialEq, Eq)]
pub struct Authkey {
    text: String,
    region: Region,
    uid: Uid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthkeyOwner {
    pub account: AccountId,
    pub uid: Uid,
    pub region: Region,
}

impl Authkey {
    pub fn generate(region: &Region, uid: Uid) -> Self {
        let secret = TokenSecret::generate();
        Self {
            text: format!("{}.{uid}.{}", region.as_str(), secret.expose()),
            region: region.clone(),
            uid,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let mut parts = raw.split('.');
        let (Some(region), Some(uid), Some(secret), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return None;
        };
        let region = Region::new(region).ok()?;
        if uid.is_empty() || !uid.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let uid = Uid(uid.parse().ok()?);
        TokenSecret::parse(secret)?;
        Some(Self {
            text: raw.to_owned(),
            region,
            uid,
        })
    }

    pub fn region(&self) -> &Region {
        &self.region
    }

    pub fn uid(&self) -> Uid {
        self.uid
    }

    pub fn expose(&self) -> &str {
        &self.text
    }

    /// The `account_token.token_key` of this authkey.
    pub fn hash(&self) -> String {
        sha256_hex(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "Abc123Abc123Abc123Abc123Abc123Ab";

    #[test]
    fn an_authkey_carries_its_region_and_uid() {
        let region = Region::new("dev").unwrap();
        let issued = Authkey::generate(&region, Uid(100000001));
        let parsed = Authkey::parse(issued.expose()).unwrap();
        assert_eq!(parsed.region(), &region);
        assert_eq!(parsed.uid(), Uid(100000001));
        assert!(parsed.expose().starts_with("dev.100000001."));
        let fixed = Authkey::parse(&format!("dev.100000001.{SECRET}")).unwrap();
        assert_eq!(
            fixed.hash(),
            "85bdbdfd067dd9bf1b14d01cadb0dbc00e5897c13e10c0f992ed6ccfe36724c9"
        );
    }

    #[test]
    fn an_authkey_with_a_malformed_prefix_is_rejected() {
        for bad in [
            format!("global.1.{SECRET}"),
            format!("Dev.1.{SECRET}"),
            format!("dev.+1.{SECRET}"),
            format!("dev.x.{SECRET}"),
            format!("dev.4294967296.{SECRET}"),
            format!("dev..{SECRET}"),
            format!("dev.1.2.{SECRET}"),
            format!("dev.1.{}", &SECRET[1..]),
            SECRET.to_owned(),
        ] {
            assert!(Authkey::parse(&bad).is_none(), "{bad}");
        }
    }
}
