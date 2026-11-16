use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::rejection::QueryRejection;
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use open_shen_proto::Message;
use serde::Deserialize;
use tracing::error;

use crate::cur_region::{Ask, CurRegionQuery, build_cur_region, decide};
use crate::region_list::{base_url, build_region_list};
use crate::seal::{Sealed, seal_response};
use crate::{DispatchError, Shared};

#[derive(Debug, Default, Deserialize)]
struct RegionListQuery {
    version: Option<String>,
}

pub(crate) fn router(shared: Arc<Shared>) -> Router {
    Router::new()
        .route("/query_region_list", get(region_list))
        .route("/query_cur_region/{region}", get(cur_region))
        .route("/query_security_file", get(security_file))
        .route("/healthz", get(StatusCode::OK))
        .with_state(shared)
}

async fn region_list(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    query: Result<Query<RegionListQuery>, QueryRejection>,
) -> Response {
    let query = query.map(|Query(query)| query).unwrap_or_default();
    let base = base_url(&shared.state.config, &headers);
    let rsp = build_region_list(&shared.state, query.version.as_deref(), &base);
    let body = STANDARD.encode(rsp.encode_to_vec());
    ([(header::CONTENT_TYPE, "text/plain")], body).into_response()
}

async fn cur_region(
    State(shared): State<Arc<Shared>>,
    Path(region): Path<String>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    query: Result<Query<CurRegionQuery>, QueryRejection>,
) -> Response {
    let query = query.map(|Query(query)| query).unwrap_or_default();
    let peer = peer.map(|Extension(ConnectInfo(peer))| peer.ip());
    let client_ip = client_ip(peer, &headers, shared.state.config.trust_forwarded);
    // Two RSA private key operations per answer, too slow for an async worker.
    let answer = tokio::task::spawn_blocking(move || {
        answer_cur_region(&shared, &region, &query, client_ip)
            .inspect_err(|failure| error!("query_cur_region/{region}: {failure}"))
    })
    .await;
    match answer {
        Ok(Ok(sealed)) => Json(sealed).into_response(),
        Ok(Err(_)) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        Err(failure) => {
            error!("query_cur_region task: {failure}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

fn answer_cur_region(
    shared: &Shared,
    region: &str,
    query: &CurRegionQuery,
    client_ip: Option<IpAddr>,
) -> Result<Sealed, DispatchError> {
    let ask = Ask {
        region,
        query,
        client_ip,
    };
    let now = shared.now();
    let decision = {
        let maintenance = shared.maintenance();
        let mut gates = shared.gates();
        let pick = |count| rand::random_range(0..count);
        decide(&shared.state, &mut gates, &maintenance, &ask, now, pick)
    };
    let plain = build_cur_region(decision, &shared.state)?;
    let key_id = query.key_id.as_deref();
    Ok(seal_response(&plain, key_id, &shared.state.keys)?)
}

async fn security_file() -> Response {
    ([(header::CONTENT_TYPE, "text/plain")], "").into_response()
}

/// `None` when `serve_http` gives no peer and nothing trusted was forwarded.
fn client_ip(peer: Option<IpAddr>, headers: &HeaderMap, trust_forwarded: bool) -> Option<IpAddr> {
    let forwarded = trust_forwarded
        .then(|| headers.get("x-forwarded-for")?.to_str().ok())
        .flatten()
        .and_then(|hops| hops.split(',').next()?.trim().parse().ok());
    forwarded.or(peer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn the_client_ip_is_the_first_forwarded_hop_only_when_trusted() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "203.0.113.9, 10.0.0.1".parse().unwrap());
        let peer = Some(ip("10.0.0.2"));
        assert_eq!(client_ip(peer, &headers, true), Some(ip("203.0.113.9")));
        assert_eq!(client_ip(peer, &headers, false), peer);
        headers.insert("x-forwarded-for", "junk".parse().unwrap());
        assert_eq!(client_ip(peer, &headers, true), peer);
        assert_eq!(client_ip(None, &headers, true), None);
    }
}
