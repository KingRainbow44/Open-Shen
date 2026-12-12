use std::net::SocketAddr;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, Uri};
use axum::response::{IntoResponse, Response};
use open_shen_data::AccountRow;
use open_shen_types::{AccountId, UnixMillis};
use serde::{Deserialize, Serialize};

use crate::accounts::ClientPassword;
#[cfg(feature = "plugins")]
use crate::accounts::{AccountError, Created};
#[cfg(feature = "plugins")]
use crate::http::envelope::Refused;
use crate::http::envelope::{Api, ApiRetcode, api_refusal};
use crate::http::headers::DeviceId;
use crate::http::{SdkState, bounded, mask};

#[derive(Deserialize)]
struct LoginReq {
    #[serde(default)]
    account: String,
    #[serde(default)]
    password: String,
    /// `true` is base64 RSA under the password key.
    #[serde(default)]
    is_crypto: bool,
}

#[derive(Deserialize)]
struct VerifyReq {
    #[serde(default)]
    uid: String,
    #[serde(default)]
    token: String,
}

#[derive(Serialize)]
struct LoginData {
    account: ShieldAccount,
    device_grant_required: bool,
    /// The key's misspelt wire name. `safe_mobile_required` carries the same value, so both go out.
    safe_moblie_required: bool,
    safe_mobile_required: bool,
    realperson_required: bool,
    reactivate_required: bool,
    realname_operation: &'static str,
}

#[derive(Serialize)]
struct ShieldAccount {
    /// Both `uid` and `id` carry the account id, since readers differ on the key.
    uid: String,
    id: String,
    name: String,
    email: String,
    token: String,
    country: String,
    is_email_verify: &'static str,
    mobile: &'static str,
    realname: &'static str,
    identity_card: &'static str,
    safe_mobile: &'static str,
    facebook_name: &'static str,
    google_name: &'static str,
    twitter_name: &'static str,
    game_center_name: &'static str,
    apple_name: &'static str,
    sony_name: &'static str,
    tap_name: &'static str,
    steam_name: &'static str,
    cx_name: &'static str,
    reactivate_ticket: &'static str,
    device_grant_ticket: &'static str,
    area_code: &'static str,
    unmasked_email: &'static str,
    unmasked_email_type: &'static str,
}

/// `POST {P}/mdk/shield/api/login`, the older password login.
pub(crate) async fn login(
    State(state): State<SdkState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Ok(sent) = serde_json::from_slice::<LoginReq>(&body) else {
        return ApiRetcode::ParameterError.fail().into_response();
    };
    if DeviceId::for_login(&headers, uri.path()).is_none() || sent.account.is_empty() {
        return ApiRetcode::NetworkAtRisk.fail().into_response();
    }

    let client = state.client_ip(peer, &headers);
    let password = if sent.is_crypto {
        ClientPassword::Encrypted(&sent.password)
    } else {
        ClientPassword::Plain(&sent.password)
    };

    let now = UnixMillis::now();
    let admit = |name| super::admit(&state, name, client);
    let logged_in =
        state
            .accounts
            .login_password_admitted(&sent.account, password, client, now, admit);
    let login = match bounded(logged_in).await {
        Ok(login) => login,
        #[cfg(feature = "plugins")]
        Err(Refused::Account(AccountError::PluginRefused(reason))) => {
            let refusal = crate::plugin::client_refusal(&reason, &headers);
            return Api::fail(ApiRetcode::LoginFailed as i32, refusal).into_response();
        }
        Err(refused) => return api_refusal(&refused, uri.path()).into_response(),
    };
    #[cfg(feature = "plugins")]
    if login.created == Created::AutoCreated {
        crate::plugin::registered(&state.plugins, &login.account, client);
    }
    #[cfg(feature = "plugins")]
    if let Some(refusal) =
        crate::plugin::login_refused(&state.plugins, &login.account, client, &headers).await
    {
        return Api::fail(ApiRetcode::LoginFailed as i32, refusal).into_response();
    }

    let country = state.login_country(&login.account, client).await;
    let token = login.session.secret.expose().to_owned();

    Api::ok(login_data(&login.account, token, country)).into_response()
}

/// `POST {P}/mdk/shield/api/verify`, the older cached login.
pub(crate) async fn verify(
    State(state): State<SdkState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Ok(sent) = serde_json::from_slice::<VerifyReq>(&body) else {
        return ApiRetcode::ParameterError.fail().into_response();
    };
    if DeviceId::for_login(&headers, uri.path()).is_none() {
        return ApiRetcode::NetworkAtRisk.fail().into_response();
    }

    let Ok(account) = sent.uid.parse().map(AccountId) else {
        return ApiRetcode::ParameterError.fail().into_response();
    };

    let verified = state
        .accounts
        .login_session(account, &sent.token, UnixMillis::now());
    let account = match bounded(verified).await {
        Ok(account) => account,
        Err(refused) => return api_refusal(&refused, uri.path()).into_response(),
    };

    let client = state.client_ip(peer, &headers);
    #[cfg(feature = "plugins")]
    if let Some(refusal) =
        crate::plugin::login_refused(&state.plugins, &account, client, &headers).await
    {
        return Api::fail(ApiRetcode::LoginFailed as i32, refusal).into_response();
    }
    let country = state.login_country(&account, client).await;

    Api::ok(login_data(&account, sent.token, country)).into_response()
}

fn login_data(account: &AccountRow, token: String, country: String) -> LoginData {
    let id = account.id.to_string();
    LoginData {
        account: ShieldAccount {
            uid: id.clone(),
            id,
            name: account.username.clone(),
            email: mask(account.email.as_deref()),
            token,
            country,
            is_email_verify: "0",
            mobile: "",
            realname: "",
            identity_card: "",
            safe_mobile: "",
            facebook_name: "",
            google_name: "",
            twitter_name: "",
            game_center_name: "",
            apple_name: "",
            sony_name: "",
            tap_name: "",
            steam_name: "",
            cx_name: "",
            reactivate_ticket: "",
            device_grant_ticket: "",
            area_code: "**",
            unmasked_email: "",
            unmasked_email_type: "0",
        },
        device_grant_required: false,
        safe_moblie_required: false,
        safe_mobile_required: false,
        realperson_required: false,
        reactivate_required: false,
        realname_operation: "None",
    }
}
