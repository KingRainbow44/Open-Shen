pub mod turnstile;

use std::borrow::Cow;
use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{ConnectInfo, Form, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, Redirect};
use axum::routing::get;
use open_shen_bootstrap::HttpConfig;
use open_shen_types::UnixMillis;
use serde::Deserialize;
use tracing::{debug, warn};

use crate::accounts::{
    AccountError, Accounts, CreateAccount, NameError, NewAccountSource, address_key,
};
use crate::http::register::turnstile::{Turnstile, TurnstileError};

const PAGE: &str = include_str!("../../../static/pages/register.html");
const LOGIN_PLATFORM: &str = include_str!("../../../static/pages/login_platform.html");
const ATTEMPTS_PER_WINDOW: NonZeroU32 = NonZeroU32::new(5).unwrap();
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

/// `GET` and `POST /account/register` and the client's register link.
///
/// All redirect to `<frontend_url>/register` when it is set.
/// Otherwise all 404 while registration is closed or has no Turnstile.
#[derive(Clone)]
pub struct Register {
    accounts: Accounts,
    turnstile: Option<Turnstile>,
    http: Arc<HttpConfig>,
    page: Arc<str>,
    frontend_url: Option<String>,
    #[cfg(feature = "plugins")]
    plugins: crate::plugin::Plugins,
}

impl Register {
    pub fn new(
        accounts: Accounts,
        turnstile: Option<Turnstile>,
        http: HttpConfig,
        frontend_url: Option<String>,
    ) -> Self {
        Self {
            accounts,
            turnstile,
            http: Arc::new(http),
            page: PAGE.into(),
            frontend_url,
            #[cfg(feature = "plugins")]
            plugins: None,
        }
    }

    #[cfg(feature = "plugins")]
    pub(crate) fn with_plugins(self, plugins: crate::plugin::Plugins) -> Self {
        Self { plugins, ..self }
    }

    /// Needs `into_make_service_with_connect_info::<SocketAddr>` for the peer address.
    pub fn router(self) -> Router {
        if let Some(frontend_url) = &self.frontend_url {
            return redirects(format!("{frontend_url}/register"));
        }

        if !self.accounts.registration_open() || self.turnstile.is_none() {
            return Router::new();
        }

        Router::new()
            .route("/account/register", get(show).post(submit))
            // The client's register link opens `#/email-register`, which never reaches the server.
            .route("/login-platform/index.html", get(login_platform))
            .with_state(self)
    }

    fn page(&self, status: StatusCode, message: &str) -> (StatusCode, Html<String>) {
        let site_key = self.turnstile.as_ref().map_or("", Turnstile::site_key);
        (status, Html(render(&self.page, message, site_key)))
    }
}

/// The browser keeps the client's `#/email-register` fragment across the redirect.
fn redirects(target: String) -> Router {
    let target: Arc<str> = target.into();

    Router::new()
        .route("/account/register", get(found).post(see_other))
        .route("/login-platform/index.html", get(found))
        .with_state(target)
}

async fn found(State(target): State<Arc<str>>) -> (StatusCode, [(header::HeaderName, String); 1]) {
    (StatusCode::FOUND, [(header::LOCATION, target.to_string())])
}

async fn see_other(State(target): State<Arc<str>>) -> Redirect {
    Redirect::to(&target)
}

async fn login_platform() -> Html<&'static str> {
    Html(LOGIN_PLATFORM)
}

/// Both values are HTML-escaped.
///
/// User input never reaches `message`.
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
    register.page(status, &message)
}

/// Cheapest check first: the address limit, then Turnstile, then the form and `create`.
async fn attempt(
    register: &Register,
    peer: SocketAddr,
    headers: &HeaderMap,
    form: RegisterForm,
) -> (StatusCode, Cow<'static, str>) {
    let ip = register.http.client_ip(peer.ip(), headers);
    let now = UnixMillis::now();

    let key = address_key("page.register", ip);
    let spent = register
        .accounts
        .spend_budget(key, ATTEMPTS_PER_WINDOW, REGISTER_WINDOW);
    if spent.await.is_err() {
        debug!("registration from {ip} over the hourly limit");
        let message = "Too many attempts. Please try again later.";
        return (StatusCode::TOO_MANY_REQUESTS, message.into());
    }

    if let Err((status, message)) = check_captcha(register, &form.turnstile, ip).await {
        return (status, message.into());
    }

    if form.password != form.password_again {
        return (
            StatusCode::BAD_REQUEST,
            "The passwords do not match.".into(),
        );
    }

    #[cfg(feature = "plugins")]
    if let Some(refusal) =
        crate::plugin::register_refused(&register.plugins, &form.username, ip, headers).await
    {
        return (StatusCode::FORBIDDEN, refusal.into());
    }

    let new = CreateAccount {
        username: &form.username,
        email: Some(form.email.as_str()).filter(|email| !email.is_empty()),
        password: &form.password,
        permissions: None,
    };

    let created = register
        .accounts
        .create(new, NewAccountSource::Registration, now)
        .await;
    #[cfg_attr(not(feature = "plugins"), expect(unused_variables))]
    let account = match created {
        Ok(account) => account,
        Err(error) => {
            let (status, message) = refusal(&error);
            return (status, message.into());
        }
    };
    #[cfg(feature = "plugins")]
    crate::plugin::registered(&register.plugins, &account, ip);

    let message = "Account created. You can log in from the game.";
    (StatusCode::CREATED, message.into())
}

async fn check_captcha(
    register: &Register,
    token: &str,
    ip: IpAddr,
) -> Result<(), (StatusCode, &'static str)> {
    let turnstile = register
        .turnstile
        .as_ref()
        .expect("the router is empty without Turnstile");
    if let Err(error) = turnstile.verify(token, ip).await {
        match error {
            TurnstileError::Unreachable(_) => warn!("registration refused, {error}"),
            _ => debug!("registration from {ip} failed the captcha: {error}"),
        }
        let message = "The captcha check failed. Please try again.";
        return Err((StatusCode::BAD_REQUEST, message));
    }

    Ok(())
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
}
