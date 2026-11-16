use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::extract::{ConnectInfo, Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Html;
use axum::routing::get;
use open_shen_types::UnixMillis;
use serde::Deserialize;
use tracing::{debug, warn};

use crate::accounts::{
    AccountError, Accounts, CreateAccount, NameError, NewAccountSource, per_host,
};
use crate::http::turnstile::{Turnstile, TurnstileError};

const PAGE: &str = include_str!("../../static/register.html");
const ATTEMPTS_PER_WINDOW: usize = 5;
const REGISTER_WINDOW: Duration = Duration::from_secs(60 * 60);

#[derive(Deserialize)]
pub struct RegisterForm {
    pub username: String,
    #[serde(default)]
    pub email: String,
    pub password: String,
    pub password_again: String,
    #[serde(rename = "cf-turnstile-response", default)]
    pub turnstile: String,
}

#[derive(Default)]
pub struct RegisterLimiter {
    recent: Mutex<HashMap<IpAddr, VecDeque<UnixMillis>>>,
}

/// `GET` and `POST /account/register`; both 404 while registration is closed or has no Turnstile.
#[derive(Clone)]
pub struct Register {
    accounts: Accounts,
    turnstile: Option<Turnstile>,
    limiter: Arc<RegisterLimiter>,
    trust_forwarded_for: bool,
    page: Arc<str>,
}

impl RegisterLimiter {
    /// At most 5 attempts per address (IPv6 per /64) per hour; prunes entries older than an hour.
    pub fn admit(&self, ip: IpAddr, now: UnixMillis) -> bool {
        let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        recent.retain(|_, attempts| {
            while attempts
                .front()
                .is_some_and(|&at| at.saturating_add(REGISTER_WINDOW) <= now)
            {
                attempts.pop_front();
            }
            !attempts.is_empty()
        });
        let attempts = recent.entry(per_host(ip)).or_default();
        if attempts.len() >= ATTEMPTS_PER_WINDOW {
            return false;
        }
        attempts.push_back(now);
        true
    }
}

impl Register {
    pub fn new(
        accounts: Accounts,
        turnstile: Option<Turnstile>,
        trust_forwarded_for: bool,
    ) -> Self {
        Self {
            accounts,
            turnstile,
            limiter: Arc::default(),
            trust_forwarded_for,
            page: PAGE.into(),
        }
    }

    /// Needs `into_make_service_with_connect_info::<SocketAddr>` for the peer address.
    pub fn router(self) -> Router {
        if !self.accounts.registration_open() || self.turnstile.is_none() {
            return Router::new();
        }
        Router::new()
            .route("/account/register", get(show).post(submit))
            .with_state(self)
    }

    fn page(&self, status: StatusCode, message: &str) -> (StatusCode, Html<String>) {
        let site_key = self.turnstile.as_ref().map_or("", Turnstile::site_key);
        (status, Html(render(&self.page, message, site_key)))
    }
}

/// The peer, or the first `X-Forwarded-For` hop when sdk sits behind the Compose proxy.
pub fn client_ip(peer: SocketAddr, headers: &HeaderMap, trust_forwarded_for: bool) -> IpAddr {
    let forwarded = trust_forwarded_for
        .then(|| headers.get("x-forwarded-for")?.to_str().ok())
        .flatten()
        .and_then(|hops| hops.split(',').next()?.trim().parse().ok());
    forwarded.unwrap_or(peer.ip())
}

/// Both values are HTML-escaped; user input never reaches `message`.
fn render(page: &str, message: &str, site_key: &str) -> String {
    page.replace("{{message}}", &escape_html(message))
        .replace("{{turnstile_site_key}}", &escape_html(site_key))
}

fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            c => escaped.push(c),
        }
    }
    escaped
}

async fn show(State(register): State<Register>) -> (StatusCode, Html<String>) {
    register.page(StatusCode::OK, "")
}

async fn submit(
    State(register): State<Register>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<RegisterForm>,
) -> (StatusCode, Html<String>) {
    let (status, message) = attempt(&register, peer, &headers, form).await;
    register.page(status, message)
}

/// Cheapest check first: the address limit, then Turnstile, then the form and `create`.
async fn attempt(
    register: &Register,
    peer: SocketAddr,
    headers: &HeaderMap,
    form: RegisterForm,
) -> (StatusCode, &'static str) {
    let ip = client_ip(peer, headers, register.trust_forwarded_for);
    let now = UnixMillis::now();
    if !register.limiter.admit(ip, now) {
        debug!("registration from {ip} over the hourly limit");
        let message = "Too many attempts. Please try again later.";
        return (StatusCode::TOO_MANY_REQUESTS, message);
    }
    let turnstile = register
        .turnstile
        .as_ref()
        .expect("the router is empty without Turnstile");
    if let Err(error) = turnstile.verify(&form.turnstile, ip).await {
        match error {
            TurnstileError::Unreachable(_) => warn!("registration refused, {error}"),
            _ => debug!("registration from {ip} failed the captcha: {error}"),
        }
        let message = "The captcha check failed. Please try again.";
        return (StatusCode::BAD_REQUEST, message);
    }
    if form.password != form.password_again {
        return (StatusCode::BAD_REQUEST, "The passwords do not match.");
    }
    let new = CreateAccount {
        username: &form.username,
        email: Some(form.email.as_str()).filter(|email| !email.is_empty()),
        password: &form.password,
        permissions: None,
    };
    match register
        .accounts
        .create(new, NewAccountSource::Registration, now)
        .await
    {
        Ok(_) => (
            StatusCode::CREATED,
            "Account created. You can log in from the game.",
        ),
        Err(error) => refusal(&error),
    }
}

fn refusal(error: &AccountError) -> (StatusCode, &'static str) {
    let message = match error {
        AccountError::UsernameTaken => "That username is taken.",
        AccountError::EmailTaken => "That email address is already registered.",
        AccountError::Name(NameError::NotEmail) => "That email address is not valid.",
        AccountError::Name(_) => "Usernames are 3 to 64 letters, digits or _.@+- characters.",
        AccountError::Password(_) => "Passwords are 8 to 128 characters long.",
        _ => {
            warn!("registration failed: {error}");
            let message = "Something went wrong. Please try again later.";
            return (StatusCode::INTERNAL_SERVER_ERROR, message);
        }
    };
    (StatusCode::BAD_REQUEST, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR_MS: u64 = 60 * 60 * 1000;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn the_limiter_admits_five_attempts_per_address_per_hour() {
        let limiter = RegisterLimiter::default();
        for minute in 0..5 {
            assert!(limiter.admit(ip("203.0.113.9"), UnixMillis(minute * 60_000)));
        }
        assert!(!limiter.admit(ip("203.0.113.9"), UnixMillis(10 * 60_000)));
        assert!(limiter.admit(ip("203.0.113.10"), UnixMillis(10 * 60_000)));
        assert!(limiter.admit(ip("203.0.113.9"), UnixMillis(HOUR_MS)));
        assert!(!limiter.admit(ip("203.0.113.9"), UnixMillis(HOUR_MS + 1)));
    }

    #[test]
    fn the_limiter_forgets_attempts_older_than_an_hour() {
        let limiter = RegisterLimiter::default();
        limiter.admit(ip("203.0.113.9"), UnixMillis(0));
        limiter.admit(ip("203.0.113.10"), UnixMillis(HOUR_MS / 2));
        limiter.admit(ip("203.0.113.11"), UnixMillis(HOUR_MS));
        let recent = limiter.recent.lock().unwrap();
        let mut kept: Vec<_> = recent.keys().copied().collect();
        kept.sort();
        assert_eq!(kept, [ip("203.0.113.10"), ip("203.0.113.11")]);
    }

    #[test]
    fn ipv6_addresses_in_one_slash_64_share_the_registration_limit() {
        let limiter = RegisterLimiter::default();
        for host in 1..=5 {
            assert!(limiter.admit(ip(&format!("2001:db8::{host}")), UnixMillis(0)));
        }
        assert!(!limiter.admit(ip("2001:db8::ffff:6"), UnixMillis(0)));
        assert!(limiter.admit(ip("2001:db8:0:1::1"), UnixMillis(0)));
    }

    #[test]
    fn the_message_placeholder_is_html_escaped() {
        let page = render("<p>{{message}}</p>", "<b>\"Tom\" & 'Jerry'</b>", "key");
        assert_eq!(
            page,
            "<p>&lt;b&gt;&quot;Tom&quot; &amp; &#39;Jerry&#39;&lt;/b&gt;</p>"
        );
    }

    #[test]
    fn the_site_key_placeholder_is_html_escaped() {
        let page = render(
            r#"<div data-sitekey="{{turnstile_site_key}}">"#,
            "",
            r#"0x4A"><script>"#,
        );
        assert_eq!(page, r#"<div data-sitekey="0x4A&quot;&gt;&lt;script&gt;">"#);
        assert!(PAGE.contains(r#"data-sitekey="{{turnstile_site_key}}""#));
        assert!(PAGE.contains("{{message}}"));
    }

    #[test]
    fn the_forwarded_for_header_is_read_only_when_trusted() {
        let peer: SocketAddr = "10.0.0.2:5000".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "203.0.113.9, 10.0.0.1".parse().unwrap());
        assert_eq!(client_ip(peer, &headers, true), ip("203.0.113.9"));
        assert_eq!(client_ip(peer, &headers, false), ip("10.0.0.2"));
        headers.insert("x-forwarded-for", "junk".parse().unwrap());
        assert_eq!(client_ip(peer, &headers, true), ip("10.0.0.2"));
        assert_eq!(client_ip(peer, &HeaderMap::new(), true), ip("10.0.0.2"));
    }
}
