use std::net::SocketAddr;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, Uri};
use axum::response::{IntoResponse, Response};
use open_shen_types::{AccountId, UnixMillis};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::accounts::AccountKey;
use crate::http::envelope::{Api, ApiRetcode, api_refusal};
use crate::http::{SdkState, bounded};

/// The `sign` HMAC is not checked: its key ships in every client, so it proves nothing.
#[derive(Deserialize)]
struct LoginReq {
    /// JSON text, parsed into `LoginData`.
    #[serde(default)]
    data: String,
}

#[derive(Deserialize)]
struct LoginData {
    #[serde(default)]
    uid: String,
    #[serde(default)]
    token: String,
    #[serde(default)]
    guest: bool,
}

#[derive(Serialize)]
struct LoginRsp {
    combo_id: &'static str,
    open_id: String,
    combo_token: String,
    /// `{"guest":false,"country_code":"<cc>","is_new_register":false}` as text.
    data: String,
    heartbeat: bool,
    /// 1 is a normal account as the client numbers them.
    account_type: u8,
    fatigue_remind: Option<()>,
}

/// `POST {P}/combo/granter/login/v2/login` and `/login`: the session token for a combo token.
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
    let Ok(data) = serde_json::from_str::<LoginData>(&sent.data) else {
        return ApiRetcode::ParameterError.fail().into_response();
    };
    if data.guest {
        return ApiRetcode::Fail.fail().into_response();
    }
    let Ok(account) = data.uid.parse().map(AccountId) else {
        return ApiRetcode::ParameterError.fail().into_response();
    };

    let issued = async {
        let combo = state
            .accounts
            .issue_combo(account, &data.token, UnixMillis::now())
            .await?;
        let row = state.accounts.get(AccountKey::Id(account)).await?;

        Ok((combo, row))
    };
    let (combo, row) = match bounded(issued).await {
        Ok(issued) => issued,
        Err(refused) => return api_refusal(&refused, uri.path()).into_response(),
    };

    let client = state.client_ip(peer, &headers);
    #[cfg(feature = "plugins")]
    if let Some(refusal) =
        crate::plugin::login_refused(&state.plugins, &row, client, &headers).await
    {
        return Api::fail(ApiRetcode::LoginFailed as i32, refusal).into_response();
    }
    let country = state.login_country(&row, client).await;
    let inner = json!({ "guest": false, "country_code": country, "is_new_register": false });

    Api::ok(LoginRsp {
        combo_id: "0",
        open_id: account.to_string(),
        combo_token: combo.secret.expose().to_owned(),
        data: inner.to_string(),
        heartbeat: false,
        account_type: 1,
        fatigue_remind: None,
    })
    .into_response()
}
