use std::collections::HashSet;
use std::sync::Arc;

use open_shen_i18n::Locale;
use open_shen_transport::{OperatorKey, OperatorTokenKind};
use open_shen_types::{AccountId, PermissionSet};
use tonic::{Request, Status};

use crate::AdminServerError;
use crate::config::TokenConfig;

/// Shorter tokens are guessable. 32 bytes is what `openssl rand -base64 24` prints.
const MIN_TOKEN_BYTES: usize = 32;
/// `<account id>:<operator token>`, from `open-shen-cli login`.
pub const OPERATOR_HEADER: &str = "x-operator-token";
/// The same text for a missing header and a wrong token.
pub(crate) fn bad_token(locale: Locale) -> Status {
    Status::unauthenticated(locale.text("admin-server-bad-token"))
}

/// Checks the bearer token of every call against the configured tokens.
#[derive(Clone)]
pub struct TokenAuth {
    tokens: Arc<[TokenEntry]>,
    locale: Locale,
}

struct TokenEntry {
    name: String,
    secret: Box<[u8]>,
    permissions: PermissionSet,
}

/// Put in the request extensions by the interceptor.
#[derive(Clone, Debug)]
pub struct TokenCaller {
    pub name: String,
    pub permissions: PermissionSet,
}

/// The operator key the CLI's login token makes, which signs this call's account calls.
#[derive(Clone, Debug)]
pub struct OperatorCaller(pub Arc<OperatorKey>);

impl TokenAuth {
    /// Checks every token before any is accepted.
    ///
    /// `env` reads a `token_env` variable.
    pub fn from_config(
        tokens: &[TokenConfig],
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, AdminServerError> {
        if tokens.is_empty() {
            return Err(config(
                "[[admin.tokens]] is empty, so nobody could call".to_owned(),
            ));
        }

        let mut names = HashSet::new();
        let mut secrets = HashSet::new();
        let mut entries = Vec::with_capacity(tokens.len());
        for token in tokens {
            let name = &token.name;
            let secret = token_secret(token, &env)?;

            if secret.len() < MIN_TOKEN_BYTES {
                let detail = format!("token {name}: shorter than {MIN_TOKEN_BYTES} bytes");
                return Err(config(detail));
            }

            if !names.insert(name.clone()) {
                return Err(config(format!("token {name}: the name is used twice")));
            }

            if !secrets.insert(secret.clone()) {
                return Err(config(format!(
                    "token {name}: another token has the same value"
                )));
            }

            entries.push(TokenEntry {
                name: name.clone(),
                secret: secret.into_bytes().into_boxed_slice(),
                permissions: token.permissions.clone(),
            });
        }

        Ok(Self { tokens: entries.into(), locale: Locale::default() })
    }

    /// Refuses a token in `locale`, en-US until set.
    pub(crate) fn in_locale(self, locale: Locale) -> Self {
        Self { locale, ..self }
    }
}

/// The token's secret, written inline or read from its `token_env` variable.
fn token_secret(
    token: &TokenConfig,
    env: &impl Fn(&str) -> Option<String>,
) -> Result<String, AdminServerError> {
    let name = &token.name;
    match (&token.token, &token.token_env) {
        (Some(secret), None) => Ok(secret.clone()),
        (None, Some(variable)) => env(variable)
            .ok_or_else(|| config(format!("token {name}: variable {variable} is not set"))),
        _ => {
            let detail = format!("token {name}: set exactly one of token and token_env");
            Err(config(detail))
        }
    }
}

impl tonic::service::Interceptor for TokenAuth {
    fn call(&mut self, mut request: Request<()>) -> Result<Request<()>, Status> {
        let header = request.metadata().get("authorization");
        let presented = header
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .unwrap_or_default();

        // Every entry is compared, so the time taken never says which one matched.
        let mut matched = None;
        for entry in self.tokens.iter() {
            if constant_time_eq(&entry.secret, presented.as_bytes()) {
                matched = Some(entry);
            }
        }

        let Some(entry) = matched else {
            return Err(bad_token(self.locale));
        };

        request.extensions_mut().insert(TokenCaller {
            name: entry.name.clone(),
            permissions: entry.permissions.clone(),
        });

        if let Some(value) = request.metadata().get(OPERATOR_HEADER) {
            let key = value.to_str().ok().and_then(operator_key);
            let Some(key) = key else {
                let refused = self.locale.text("admin-server-bad-operator-token");
                return Err(Status::unauthenticated(refused));
            };
            request
                .extensions_mut()
                .insert(OperatorCaller(Arc::new(key)));
        }

        Ok(request)
    }
}

/// The key of `<account id>:<32 alphanumerics>`.
///
/// The token itself is dropped here.
fn operator_key(value: &str) -> Option<OperatorKey> {
    let (account, token) = value.split_once(':')?;
    let account = AccountId(account.parse().ok()?);
    let shaped = token.len() == 32 && token.bytes().all(|byte| byte.is_ascii_alphanumeric());

    shaped.then(|| OperatorKey::from_token(account, OperatorTokenKind::Operator, token))
}

/// Length check, then a xor fold over every byte. No early exit.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let difference = a.iter().zip(b).fold(0, |folded, (x, y)| folded | (x ^ y));

    difference == 0
}

fn config(detail: String) -> AdminServerError {
    AdminServerError::Config(detail)
}

#[cfg(test)]
mod tests {
    use tonic::metadata::MetadataValue;
    use tonic::service::Interceptor;

    use super::*;

    const OPS: &str = "ops-token-0123456789abcdef0123456789";
    const AUDIT: &str = "audit-token-0123456789abcdef01234567";

    fn token(name: &str, secret: &str, permissions: &str) -> TokenConfig {
        TokenConfig {
            name: name.to_owned(),
            token: Some(secret.to_owned()),
            token_env: None,
            permissions: PermissionSet::parse(permissions).unwrap(),
        }
    }

    fn auth() -> TokenAuth {
        let tokens = [
            token("ops", OPS, "*"),
            token("audit", AUDIT, "admin.audit.read"),
        ];
        TokenAuth::from_config(&tokens, |_| None).unwrap()
    }

    fn request(authorization: Option<&str>) -> Request<()> {
        let mut request = Request::new(());
        if let Some(value) = authorization {
            let value = MetadataValue::try_from(value).unwrap();
            request.metadata_mut().insert("authorization", value);
        }
        request
    }

    fn config_error(result: Result<TokenAuth, AdminServerError>) -> String {
        match result {
            Err(AdminServerError::Config(text)) => text,
            Err(other) => panic!("not a config error: {other}"),
            Ok(_) => panic!("the tokens were accepted"),
        }
    }

    #[test]
    fn a_valid_bearer_token_is_accepted() {
        let passed = auth()
            .call(request(Some(&format!("Bearer {AUDIT}"))))
            .unwrap();

        let caller = passed.extensions().get::<TokenCaller>().unwrap();
        assert_eq!(caller.name, "audit");
        assert_eq!(caller.permissions.to_db_string(), "admin.audit.read");
    }

    #[test]
    fn a_wrong_token_and_a_missing_header_get_the_same_error() {
        let wrong = format!("Bearer {OPS}x");
        let refusals = [
            None,
            Some(wrong.as_str()),
            Some(OPS),
            Some("Basic b3BzOm9wcw=="),
        ];
        for header in refusals {
            let status = auth().call(request(header)).unwrap_err();
            assert_eq!(status.code(), tonic::Code::Unauthenticated, "{header:?}");
            assert_eq!(
                status.message(),
                "The token is missing or not valid. Send one of the tokens in [[admin.tokens]] \
                 as the bearer token.",
                "{header:?}"
            );
        }
    }

    const OPERATOR_TOKEN: &str = "Abc123Abc123Abc123Abc123Abc123Ab";

    fn with_operator(value: &str) -> Request<()> {
        let mut request = request(Some(&format!("Bearer {OPS}")));
        let value = MetadataValue::try_from(value).unwrap();
        request.metadata_mut().insert(OPERATOR_HEADER, value);
        request
    }

    #[test]
    fn the_operator_header_becomes_a_signing_key_and_the_token_is_dropped() {
        let passed = auth()
            .call(with_operator(&format!("7:{OPERATOR_TOKEN}")))
            .unwrap();
        let OperatorCaller(key) = passed.extensions().get::<OperatorCaller>().unwrap();
        let expected =
            OperatorKey::from_token(AccountId(7), OperatorTokenKind::Operator, OPERATOR_TOKEN);

        assert_eq!(
            (key.account(), key.kind()),
            (AccountId(7), OperatorTokenKind::Operator)
        );
        assert_eq!(key.key(), expected.key());
        assert!(!format!("{key:?}").contains(OPERATOR_TOKEN));

        let plain = auth()
            .call(request(Some(&format!("Bearer {OPS}"))))
            .unwrap();
        assert!(plain.extensions().get::<OperatorCaller>().is_none());
    }

    #[test]
    fn a_malformed_operator_header_is_refused() {
        let malformed = [
            OPERATOR_TOKEN.to_owned(),
            format!("x:{OPERATOR_TOKEN}"),
            format!("7:{}", &OPERATOR_TOKEN[1..]),
            format!("7:{}-", &OPERATOR_TOKEN[1..]),
        ];

        for value in malformed {
            let status = auth().call(with_operator(&value)).unwrap_err();
            assert_eq!(status.code(), tonic::Code::Unauthenticated, "{value}");
            assert!(status.message().contains("open-shen-cli login"), "{value}");
        }
    }

    #[test]
    fn tokens_of_different_lengths_never_compare_equal() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(!constant_time_eq(b"", b"a"));
    }

    #[test]
    fn a_token_shorter_than_32_bytes_fails_startup() {
        let short = token("ops", "too-short", "*");
        let error = config_error(TokenAuth::from_config(&[short], |_| None));
        assert!(error.contains("ops"), "{error}");
    }

    #[test]
    fn no_tokens_fails_startup() {
        config_error(TokenAuth::from_config(&[], |_| None));
    }

    #[test]
    fn a_token_needs_exactly_one_source_and_unique_names_and_secrets() {
        let neither = TokenConfig { token: None, ..token("ops", OPS, "*") };
        let both = TokenConfig {
            token_env: Some("ADMIN_TOKEN".to_owned()),
            ..token("ops", OPS, "*")
        };
        let missing_env = TokenConfig {
            token: None,
            token_env: Some("ADMIN_TOKEN".to_owned()),
            ..token("ops", OPS, "*")
        };
        let rejected = [
            vec![neither],
            vec![both],
            vec![missing_env],
            vec![token("ops", OPS, "*"), token("ops", AUDIT, "*")],
            vec![token("ops", OPS, "*"), token("audit", OPS, "*")],
        ];
        for tokens in rejected {
            config_error(TokenAuth::from_config(&tokens, |_| None));
        }
    }

    #[test]
    fn token_env_reads_the_named_variable() {
        let from_env = TokenConfig {
            token: None,
            token_env: Some("ADMIN_TOKEN".to_owned()),
            ..token("ops", "", "*")
        };
        let env = |name: &str| (name == "ADMIN_TOKEN").then(|| OPS.to_owned());
        let mut auth = TokenAuth::from_config(&[from_env], env).unwrap();

        let passed = auth.call(request(Some(&format!("Bearer {OPS}")))).unwrap();

        assert_eq!(
            passed.extensions().get::<TokenCaller>().unwrap().name,
            "ops"
        );
    }
}
