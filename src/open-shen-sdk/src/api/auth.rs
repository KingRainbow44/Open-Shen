use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::Arc;

use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::HeaderMap;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use open_shen_data::{AccountRow, ApiKeyRow, DataError, Store};
use open_shen_types::UnixMillis;
use rand::RngExt;
use rand::distr::Alphanumeric;
use rand::rand_core::UnwrapErr;
use rand::rngs::SysRng;
use sha2::{Digest, Sha256};
use tracing::error;
use zeroize::Zeroizing;

use crate::accounts::{AccountError, TokenSecret, keep_address, sha256_hex};
use crate::api::error::{ApiError, ErrorCode};
use crate::api::{Caller, FrontendState};
use crate::http::bounded;
use crate::http::envelope::Refused;

pub const API_KEY_HEADER: &str = "x-api-key";
/// Shorter keys are guessable, the admin server's token floor.
const MIN_KEY_BYTES: usize = 32;
const MAX_KEY_BYTES: usize = 256;
const MAX_NAME_BYTES: usize = 64;
const ISSUED_PREFIX: &str = "osk_";
const ISSUED_SECRET_LEN: usize = 40;

/// The `[sdk.frontend] key_file` keys and the admin-issued keys in the `api_key` table.
#[derive(Clone)]
pub struct ApiKeys {
    file: Arc<[FileKey]>,
    store: Arc<Store>,
}

struct FileKey {
    name: String,
    hash: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource {
    File,
    Admin,
}

/// Who called an api-key route, put in the request by the route's auth layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiKeyCaller {
    pub name: String,
    pub source: KeySource,
}

/// The signed-in account of a session route, put in the request by the route's auth layer.
#[derive(Clone)]
pub struct WebSession {
    pub account: AccountRow,
    pub secret: TokenSecret,
}

#[derive(Debug, thiserror::Error)]
pub enum ApiKeyError {
    #[error("names are 1 to 64 characters of a-z, 0-9, _ and -")]
    InvalidName,
    #[error("a key named `{0}` already exists")]
    NameTaken(String),
    #[error("storage: {0}")]
    Store(#[from] DataError),
}

/// What the admin sees once: the key itself is never stored.
pub struct IssuedApiKey {
    pub row: ApiKeyRow,
    pub key: Zeroizing<String>,
}

impl ApiKeys {
    /// The error text names the file, never its contents.
    pub fn load(store: Arc<Store>, key_file: Option<&Path>) -> Result<Self, String> {
        let entries = match key_file {
            Some(path) => read_key_file(path)?,
            None => Vec::new(),
        };

        let file = entries
            .into_iter()
            .map(|(name, key)| FileKey { name, hash: Sha256::digest(key.as_bytes()).into() })
            .collect();

        Ok(Self { file, store })
    }

    /// Every file key is compared, so the time taken never says which one matched.
    pub async fn verify(&self, presented: &str) -> Result<ApiKeyCaller, ApiError> {
        let refused = || ApiError::new(ErrorCode::InvalidApiKey);
        if presented.is_empty() || presented.len() > MAX_KEY_BYTES {
            return Err(refused());
        }

        let hash: [u8; 32] = Sha256::digest(presented.as_bytes()).into();
        let mut matched = None;
        for key in self.file.iter() {
            if constant_time_eq(&key.hash, &hash) {
                matched = Some(key);
            }
        }

        if let Some(key) = matched {
            return Ok(ApiKeyCaller { name: key.name.clone(), source: KeySource::File });
        }

        let found = self.store.api_key_by_hash(&sha256_hex(presented)).await;
        match found {
            Ok(Some(row)) => Ok(ApiKeyCaller { name: row.name, source: KeySource::Admin }),
            Ok(None) => Err(refused()),
            Err(error) => {
                error!("api key lookup failed: {error}");
                Err(ApiError::new(ErrorCode::Internal))
            }
        }
    }

    /// A name a file key already uses is taken too.
    pub async fn create(
        &self,
        name: &str,
        created_by: &str,
        now: UnixMillis,
    ) -> Result<IssuedApiKey, ApiKeyError> {
        if !is_key_name(name) {
            return Err(ApiKeyError::InvalidName);
        }

        if self.file.iter().any(|key| key.name == name) {
            return Err(ApiKeyError::NameTaken(name.to_owned()));
        }

        let key = generate_key();
        let row = ApiKeyRow {
            name: name.to_owned(),
            key_hash: sha256_hex(&key),
            created_at: now,
            created_by: created_by.to_owned(),
        };
        match self.store.insert_api_key(&row).await {
            Ok(()) => Ok(IssuedApiKey { row, key }),
            Err(DataError::ApiKeyTaken(name)) => Err(ApiKeyError::NameTaken(name)),
            Err(error) => Err(error.into()),
        }
    }

    /// Only the admin-issued keys; file keys are the operator's file.
    pub async fn list(&self) -> Result<Vec<ApiKeyRow>, DataError> {
        self.store.list_api_keys().await
    }

    /// Takes effect on the next call: every call looks the key up.
    pub async fn revoke(&self, name: &str) -> Result<bool, DataError> {
        self.store.delete_api_key(name).await
    }
}

/// `<name> <key>` per line; blank lines and `#` comments are skipped.
pub(crate) fn read_key_file(path: &Path) -> Result<Vec<(String, Zeroizing<String>)>, String> {
    let shown = path.display();
    let text = std::fs::read_to_string(path)
        .map(Zeroizing::new)
        .map_err(|error| format!("cannot read {shown}: {error}"))?;

    let mut names = HashSet::new();
    let mut keys = HashSet::new();
    let mut entries = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let number = index + 1;
        let Some((name, key)) = line.split_once(char::is_whitespace) else {
            return Err(format!("{shown} line {number}: expected `<name> <key>`"));
        };

        let key = key.trim();
        if !is_key_name(name) {
            return Err(format!(
                "{shown} line {number}: {}",
                ApiKeyError::InvalidName
            ));
        }

        if key.len() < MIN_KEY_BYTES
            || key.len() > MAX_KEY_BYTES
            || key.contains(char::is_whitespace)
        {
            return Err(format!(
                "{shown} line {number}: keys are {MIN_KEY_BYTES} to {MAX_KEY_BYTES} bytes without spaces"
            ));
        }

        if !names.insert(name.to_owned()) || !keys.insert(key.to_owned()) {
            return Err(format!(
                "{shown} line {number}: the name or key is used twice"
            ));
        }

        entries.push((name.to_owned(), Zeroizing::new(key.to_owned())));
    }

    Ok(entries)
}

fn is_key_name(name: &str) -> bool {
    let allowed =
        |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-".contains(&byte);
    !name.is_empty() && name.len() <= MAX_NAME_BYTES && name.bytes().all(allowed)
}

/// `osk_` and 40 characters of `[A-Za-z0-9]` from the OS RNG.
fn generate_key() -> Zeroizing<String> {
    let secret: String = UnwrapErr(SysRng)
        .sample_iter(Alphanumeric)
        .take(ISSUED_SECRET_LEN)
        .map(char::from)
        .collect();
    Zeroizing::new(format!("{ISSUED_PREFIX}{secret}"))
}

/// Length check, then a xor fold over every byte. No early exit.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let difference = a.iter().zip(b).fold(0, |folded, (x, y)| folded | (x ^ y));

    difference == 0
}

/// The route's auth layer: checks what its `Caller` needs and stores who called.
///
/// The key goes first, so a caller without one learns nothing about a session.
pub(crate) async fn authenticate(
    State((state, caller)): State<(FrontendState, Caller)>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut request: Request,
    next: Next,
) -> Response {
    if caller.needs_api_key() {
        let client = state.client_ip(peer, request.headers());
        match api_key(&state, request.headers(), client).await {
            Ok(key) => request.extensions_mut().insert(key),
            Err(refused) => return refused.into_response(),
        };
    }

    if caller.needs_session() {
        match session(&state, request.headers()).await {
            Ok(session) => request.extensions_mut().insert(session),
            Err(refused) => return refused.into_response(),
        };
    }

    next.run(request).await
}

/// A wrong key counts as a failed login from the address, so guessing stops before the store.
async fn api_key(
    state: &FrontendState,
    headers: &HeaderMap,
    client: IpAddr,
) -> Result<ApiKeyCaller, ApiError> {
    let address = state
        .accounts
        .reserve_address_deferred(client, UnixMillis::now())?;
    let verified = state
        .keys
        .verify(header_text(headers, API_KEY_HEADER))
        .await;
    if verified
        .as_ref()
        .is_err_and(|refused| refused.code == ErrorCode::InvalidApiKey)
    {
        keep_address(address, client).await?;
    }

    verified
}

async fn session(state: &FrontendState, headers: &HeaderMap) -> Result<WebSession, ApiError> {
    let refused = || ApiError::new(ErrorCode::InvalidSession);
    let presented = bearer(header_text(headers, "authorization"));
    let secret = presented.and_then(TokenSecret::parse).ok_or_else(refused)?;

    let found = bounded(
        state
            .accounts
            .web_session(secret.expose(), UnixMillis::now()),
    )
    .await;
    match found {
        Ok(account) => Ok(WebSession { account, secret }),
        Err(Refused::Account(
            AccountError::TokenRejected | AccountError::Deleted | AccountError::UnknownAccount,
        )) => Err(refused()),
        Err(other) => Err(other.into()),
    }
}

/// The scheme is case-insensitive, as RFC 7235 has it.
fn bearer(authorization: &str) -> Option<&str> {
    let (scheme, token) = authorization.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then_some(token)
}

fn header_text<'h>(headers: &'h HeaderMap, name: &str) -> &'h str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

impl<S: Send + Sync> FromRequestParts<S> for ApiKeyCaller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| unauthenticated_route(parts))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for WebSession {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| unauthenticated_route(parts))
    }
}

/// A handler asked for a caller its route's `Caller` never checks.
fn unauthenticated_route(parts: &Parts) -> ApiError {
    error!(
        "{}: the handler wants a caller the route table never checks",
        parts.uri.path()
    );
    ApiError::new(ErrorCode::Internal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issued_keys_carry_the_prefix_and_are_long_enough_for_a_key_file() {
        let key = generate_key();
        assert!(key.starts_with(ISSUED_PREFIX));
        assert!(key.len() >= MIN_KEY_BYTES);
        assert_ne!(*generate_key(), *key);
    }

    #[test]
    fn key_names_are_lowercase_digits_underscores_and_dashes() {
        assert!(is_key_name("website-prod_2"));
        assert!(!is_key_name(""));
        assert!(!is_key_name("Website"));
        assert!(!is_key_name("web site"));
        assert!(!is_key_name(&"a".repeat(65)));
    }

    #[test]
    fn the_bearer_scheme_is_read_in_any_case() {
        let token = "0123456789abcdef0123456789abcdef";
        for scheme in ["Bearer", "bearer", "BEARER"] {
            assert_eq!(
                bearer(&format!("{scheme} {token}")),
                Some(token),
                "{scheme}"
            );
        }
        assert_eq!(bearer(token), None);
        assert_eq!(bearer(&format!("Basic {token}")), None);
    }

    #[test]
    fn keys_of_different_lengths_never_compare_equal() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }
}
