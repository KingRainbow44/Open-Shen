use std::net::{IpAddr, Ipv4Addr, SocketAddr};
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
use crate::seal::seal_response;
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
    let ask = Ask {
        region: &region,
        query: &query,
        client_ip: client_ip(peer, &headers, shared.state.config.trust_forwarded),
    };
    let now = shared.now();
    let decision = {
        let maintenance = shared.maintenance();
        let mut gates = shared.gates();
        let pick = |count| rand::random_range(0..count);
        decide(&shared.state, &mut gates, &maintenance, &ask, now, pick)
    };
    let key_id = query.key_id.as_deref();
    let sealed = build_cur_region(decision, &shared.state).and_then(|plain| {
        seal_response(&plain, key_id, &shared.state.keys).map_err(DispatchError::from)
    });
    match sealed {
        Ok(sealed) => Json(sealed).into_response(),
        Err(failure) => {
            error!("query_cur_region/{region}: {failure}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

async fn security_file() -> Response {
    ([(header::CONTENT_TYPE, "text/plain")], "").into_response()
}

/// Unspecified when the listener gives no peer: it never matches an allow list by accident.
fn client_ip(peer: Option<IpAddr>, headers: &HeaderMap, trust_forwarded: bool) -> IpAddr {
    let forwarded = trust_forwarded
        .then(|| headers.get("x-forwarded-for")?.to_str().ok())
        .flatten()
        .and_then(|hops| hops.split(',').next()?.trim().parse().ok());
    forwarded
        .or(peer)
        .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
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
        assert_eq!(client_ip(peer, &headers, true), ip("203.0.113.9"));
        assert_eq!(client_ip(peer, &headers, false), ip("10.0.0.2"));
        headers.insert("x-forwarded-for", "junk".parse().unwrap());
        assert_eq!(client_ip(peer, &headers, true), ip("10.0.0.2"));
        assert_eq!(client_ip(None, &HeaderMap::new(), true), ip("0.0.0.0"));
    }
}
