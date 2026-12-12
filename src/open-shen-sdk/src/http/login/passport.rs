use std::net::SocketAddr;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, Uri};
use axum::response::{IntoResponse, Response};
use open_shen_data::AccountRow;
use open_shen_types::{AccountId, UnixMillis};
use serde::{Deserialize, Serialize};

#[cfg(feature = "plugins")]
use crate::accounts::Created;
use crate::accounts::{AccountError, ClientPassword};
use crate::http::envelope::{Api, PassportRetcode, Refused, passport_refusal};
use crate::http::headers::DeviceId;
use crate::http::{SdkState, bounded, mask};

const TICKET_REFUSED: &str = "This sign-in has expired or was already used. Please try again.";

/// Both fields are RSA-encrypted under the password key whenever sdk holds one.
#[derive(Deserialize)]
struct LoginReq {
    #[serde(default)]
    account: String,
    #[serde(default)]
    password: String,
}

/// `thirdparty_type` (`gl`, `fb`, `tw`, `dc`, `ap`) and `login_only` are left unread.
#[derive(Deserialize)]
struct ThirdPartyReq {
    #[serde(default)]
    token: String,
}

#[derive(Deserialize)]
struct VerifyReq {
    #[serde(default)]
    mid: String,
    #[serde(default)]
    stoken: String,
}

#[derive(Serialize)]
struct LoginData {
    token: Token,
    #[serde(skip_serializing_if = "Option::is_none")]
    tokens: Option<[Token; 1]>,
    user_info: UserInfo,
    ext_user_info: ExtUserInfo,
    reactivate_action_ticket: &'static str,
    bind_email_action_ticket: &'static str,
}

#[derive(Clone, Serialize)]
struct Token {
    token_type: u8,
    token: String,
}

#[derive(Serialize)]
struct ExtUserInfo {
    guardian_email: &'static str,
    birth: &'static str,
}

#[derive(Serialize)]
struct UserInfo {
    aid: String,
    mid: String,
    account_name: String,
    email: String,
    is_email_verify: u8,
    area_code: &'static str,
    mobile: &'static str,
    safe_area_code: &'static str,
    safe_mobile: &'static str,
    realname: &'static str,
    identity_code: &'static str,
    rebind_area_code: &'static str,
    rebind_mobile: &'static str,
    rebind_mobile_time: &'static str,
    links: [(); 0],
    country: String,
    password_time: String,
    is_adult: u8,
    unmasked_email: &'static str,
    unmasked_email_type: u8,
}

/// `POST {P}/account/ma-passport/api/appLoginByPassword`, the 7.2 password login.
pub(crate) async fn login(
    State(state): State<SdkState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Ok(sent) = serde_json::from_slice::<LoginReq>(&body) else {
        return PassportRetcode::ParameterError.fail().into_response();
    };
    if DeviceId::for_login(&headers, uri.path()).is_none() || sent.account.is_empty() {
        return PassportRetcode::ParameterError.fail().into_response();
    }

    let client = state.client_ip(peer, &headers);
    let encrypted = state.accounts.has_password_key();
    let field = |text| {
        if encrypted {
            ClientPassword::Encrypted(text)
        } else {
            ClientPassword::Plain(text)
        }
    };

    let logged_in = async {
        let account = state.accounts.reveal(field(&sent.account))?;
        let now = UnixMillis::now();

        let admit = |name| super::admit(&state, name, client);
        state
            .accounts
            .login_password_admitted(&account, field(&sent.password), client, now, admit)
            .await
    };
    let login = match bounded(logged_in).await {
        Ok(login) => login,
        #[cfg(feature = "plugins")]
        Err(Refused::Account(AccountError::PluginRefused(reason))) => {
            let refusal = crate::plugin::client_refusal(&reason, &headers);
            return Api::fail(PassportRetcode::InvalidRequest as i32, refusal).into_response();
        }
        Err(refused) => return passport_refusal(&refused, uri.path()).into_response(),
    };
    #[cfg(feature = "plugins")]
    if login.created == Created::AutoCreated {
        crate::plugin::registered(&state.plugins, &login.account, client);
    }
    #[cfg(feature = "plugins")]
    if let Some(refusal) =
        crate::plugin::login_refused(&state.plugins, &login.account, client, &headers).await
    {
        return Api::fail(PassportRetcode::InvalidRequest as i32, refusal).into_response();
    }

    let country = state.login_country(&login.account, client).await;
    let token = token(login.session.secret.expose());

    Api::ok(login_data(&login.account, token, None, country)).into_response()
}

/// `POST {P}/account/ma-passport/api/appLoginByThirdParty`, with a ticket from the website.
pub(crate) async fn login_third_party(
    State(state): State<SdkState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Ok(sent) = serde_json::from_slice::<ThirdPartyReq>(&body) else {
        return PassportRetcode::ParameterError.fail().into_response();
    };
    if DeviceId::for_login(&headers, uri.path()).is_none() || sent.token.is_empty() {
        return PassportRetcode::ParameterError.fail().into_response();
    }

    let client = state.client_ip(peer, &headers);
    let redeemed = state
        .accounts
        .login_ticket(&sent.token, client, UnixMillis::now());
    let login = match bounded(redeemed).await {
        Ok(login) => login,
        // The client shows -1's text as is; -101 is the stale cached login answer.
        Err(Refused::Account(AccountError::TokenRejected)) => {
            let code = PassportRetcode::InvalidRequest as i32;
            return Api::fail(code, TICKET_REFUSED).into_response();
        }
        Err(refused) => return passport_refusal(&refused, uri.path()).into_response(),
    };
    #[cfg(feature = "plugins")]
    if let Some(refusal) =
        crate::plugin::login_refused(&state.plugins, &login.account, client, &headers).await
    {
        return Api::fail(PassportRetcode::InvalidRequest as i32, refusal).into_response();
    }

    let country = state.login_country(&login.account, client).await;
    let token = token(login.session.secret.expose());

    Api::ok(login_data(&login.account, token, None, country)).into_response()
}

/// `POST {P}/account/ma-passport/token/verifySToken`, the cached login the client tries first.
pub(crate) async fn verify_stoken(
    State(state): State<SdkState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Ok(sent) = serde_json::from_slice::<VerifyReq>(&body) else {
        return PassportRetcode::ParameterError.fail().into_response();
    };
    if DeviceId::for_login(&headers, uri.path()).is_none() || sent.stoken.is_empty() {
        return PassportRetcode::ParameterError.fail().into_response();
    }

    let verified = async {
        let now = UnixMillis::now();
        // A `mid` cached from another server is fixed text, so the token alone decides.
        let account = match sent.mid.parse() {
            Ok(id) => AccountId(id),
            Err(_) => state.accounts.session_owner(&sent.stoken, now).await?,
        };

        state
            .accounts
            .login_session(account, &sent.stoken, now)
            .await
    };
    let account = match bounded(verified).await {
        Ok(account) => account,
        Err(refused) => return passport_refusal(&refused, uri.path()).into_response(),
    };

    let client = state.client_ip(peer, &headers);
    #[cfg(feature = "plugins")]
    if let Some(refusal) =
        crate::plugin::login_refused(&state.plugins, &account, client, &headers).await
    {
        return Api::fail(PassportRetcode::InvalidRequest as i32, refusal).into_response();
    }
    let country = state.login_country(&account, client).await;
    let token = token(&sent.stoken);
    let tokens = Some([token.clone()]);

    Api::ok(login_data(&account, token, tokens, country)).into_response()
}

fn token(session: &str) -> Token {
    Token { token_type: 1, token: session.to_owned() }
}

fn login_data(
    account: &AccountRow,
    token: Token,
    tokens: Option<[Token; 1]>,
    country: String,
) -> LoginData {
    let id = account.id.to_string();
    LoginData {
        token,
        tokens,
        user_info: UserInfo {
            aid: id.clone(),
            mid: id,
            account_name: account.username.clone(),
            email: mask(account.email.as_deref()),
            is_email_verify: 0,
            area_code: "**",
            mobile: "",
            safe_area_code: "",
            safe_mobile: "",
            realname: "",
            identity_code: "",
            rebind_area_code: "",
            rebind_mobile: "",
            rebind_mobile_time: "0",
            links: [],
            country,
            password_time: account.password_changed_at.as_secs().to_string(),
            is_adult: 1,
            unmasked_email: "",
            unmasked_email_type: 0,
        },
        ext_user_info: ExtUserInfo { guardian_email: "", birth: "0" },
        reactivate_action_ticket: "",
        bind_email_action_ticket: "",
    }
}
