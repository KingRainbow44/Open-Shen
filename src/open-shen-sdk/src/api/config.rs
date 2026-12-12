use std::path::PathBuf;

use serde::Deserialize;

use crate::api::auth::read_key_file;
use crate::http::patch::http_origin;

/// `[sdk.frontend]`. Present, the sdk serves `/api/v1`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrontendConfig {
    /// Where the client's register link and the built-in register page send players.
    pub frontend_url: Option<String>,
    /// Bare origins a browser may call `/api/v1` from.
    #[serde(default)]
    pub cors_origins: Vec<String>,
    /// One `<name> <key>` per line, never inline.
    pub key_file: Option<PathBuf>,
    /// Should an account with an unverified email be refused at the game login?
    #[serde(default)]
    pub require_email_verification: bool,
    #[serde(default = "defaults::web_session_ttl")]
    pub web_session_ttl_secs: u64,
    #[serde(default = "defaults::password_reset_ttl")]
    pub password_reset_ttl_secs: u64,
    #[serde(default = "defaults::email_verification_ttl")]
    pub email_verification_ttl_secs: u64,
    #[serde(default = "defaults::email_change_ttl")]
    pub email_change_ttl_secs: u64,
}

impl Default for FrontendConfig {
    fn default() -> Self {
        Self {
            frontend_url: None,
            cors_origins: Vec::new(),
            key_file: None,
            require_email_verification: false,
            web_session_ttl_secs: defaults::web_session_ttl(),
            password_reset_ttl_secs: defaults::password_reset_ttl(),
            email_verification_ttl_secs: defaults::email_verification_ttl(),
            email_change_ttl_secs: defaults::email_change_ttl(),
        }
    }
}

/// Normalises `frontend_url` and the origins, checks the rest; an error names the key.
pub(crate) fn validate(config: &mut FrontendConfig) -> Result<(), (&'static str, String)> {
    if let Some(url) = config.frontend_url.take().filter(|url| !url.is_empty()) {
        let normal = frontend_url(&url).ok_or_else(|| {
            let detail = format!("`{url}` is not an http(s) URL without a query or fragment");
            ("frontend.frontend_url", detail)
        })?;
        config.frontend_url = Some(normal);
    }

    for origin in &mut config.cors_origins {
        if origin.ends_with('/') {
            origin.pop();
        }
        if http_origin(origin).as_deref() != Some(origin.as_str()) {
            let detail = format!("`{origin}` is not a bare origin like https://example.com");
            return Err(("frontend.cors_origins", detail));
        }
    }

    if let Some(path) = &config.key_file {
        read_key_file(path).map_err(|detail| ("frontend.key_file", detail))?;
    }

    if config.require_email_verification && config.frontend_url.is_none() {
        let detail = "needs frontend_url, since only a frontend can mail the tokens".into();
        return Err(("frontend.require_email_verification", detail));
    }

    let ttls = [
        ("frontend.web_session_ttl_secs", config.web_session_ttl_secs),
        (
            "frontend.password_reset_ttl_secs",
            config.password_reset_ttl_secs,
        ),
        (
            "frontend.email_verification_ttl_secs",
            config.email_verification_ttl_secs,
        ),
        (
            "frontend.email_change_ttl_secs",
            config.email_change_ttl_secs,
        ),
    ];
    match ttls.into_iter().find(|&(_, secs)| secs == 0) {
        Some((key, _)) => Err((key, "must be above 0".into())),
        None => Ok(()),
    }
}

/// `https://example.com/account/` -> `https://example.com/account`.
fn frontend_url(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let (authority, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
    let origin = http_origin(&format!("{scheme}://{authority}"))?;
    let plain = |c: char| !c.is_whitespace() && !c.is_control() && c != '?' && c != '#';
    if !path.chars().all(plain) {
        return None;
    }

    Some(format!("{origin}{}", path.trim_end_matches('/')))
}

mod defaults {
    pub(super) fn web_session_ttl() -> u64 {
        7 * 24 * 60 * 60
    }

    pub(super) fn password_reset_ttl() -> u64 {
        60 * 60
    }

    pub(super) fn email_verification_ttl() -> u64 {
        24 * 60 * 60
    }

    pub(super) fn email_change_ttl() -> u64 {
        60 * 60
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frontend_url_keeps_its_path_and_drops_the_trailing_slash() {
        let cases = [
            ("https://example.com/", Some("https://example.com")),
            (
                "https://example.com/account/",
                Some("https://example.com/account"),
            ),
            ("http://127.0.0.1:3000", Some("http://127.0.0.1:3000")),
            ("https://example.com/?next=1", None),
            ("https://example.com/#top", None),
            ("ftp://example.com", None),
            ("example.com", None),
        ];
        for (url, expected) in cases {
            assert_eq!(frontend_url(url).as_deref(), expected, "{url}");
        }
    }

    #[test]
    fn verification_without_a_frontend_url_is_refused() {
        let mut config = FrontendConfig {
            require_email_verification: true,
            ..FrontendConfig::default()
        };
        let refused = validate(&mut config).unwrap_err();
        assert_eq!(refused.0, "frontend.require_email_verification");

        config.frontend_url = Some("https://example.com/".into());
        validate(&mut config).unwrap();
        assert_eq!(config.frontend_url.as_deref(), Some("https://example.com"));
    }

    #[test]
    fn a_cors_origin_loses_its_trailing_slash() {
        let mut config = FrontendConfig {
            cors_origins: vec!["https://example.com/".into()],
            ..FrontendConfig::default()
        };
        validate(&mut config).unwrap();
        assert_eq!(config.cors_origins, ["https://example.com"]);
    }

    #[test]
    fn a_cors_origin_with_a_path_is_refused() {
        let mut config = FrontendConfig {
            cors_origins: vec!["https://example.com/app".into()],
            ..FrontendConfig::default()
        };
        assert_eq!(
            validate(&mut config).unwrap_err().0,
            "frontend.cors_origins"
        );
    }
}
