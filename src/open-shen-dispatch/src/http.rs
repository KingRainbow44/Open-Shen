use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;

use axum::extract::rejection::QueryRejection;
use axum::extract::{ConnectInfo, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use open_shen_proto::Message;
use serde::Deserialize;
use tokio::sync::Semaphore;
use tracing::{debug, error};

use crate::region::cur::{Ask, CurRegionQuery, build_cur_region, decide};
use crate::region::list::{base_url, build_region_list};
use crate::region::seal::{Sealed, seal_response};
use crate::{DispatchError, Shared};

#[derive(Debug, Default, Deserialize)]
struct RegionListQuery {
    version: Option<String>,
}

/// Needs `serve_http`'s connect info: both routes read the peer address.
pub(crate) fn router(shared: Arc<Shared>) -> Router {
    Router::new()
        .route("/query_region_list", get(region_list))
        .route("/query_cur_region/{region}", get(cur_region))
        .route("/query_security_file", get(security_file))
        .route("/healthz", get(StatusCode::OK))
        .layer(middleware::from_fn(log_request))
        .with_state(shared)
}

/// Query strings are never logged: they carry tokens.
async fn log_request(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let started = Instant::now();
    let response = next.run(request).await;
    let status = response.status();
    debug!("{method} {path} -> {status} in {:?}", started.elapsed());

    response
}

async fn region_list(
    State(shared): State<Arc<Shared>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    query: Result<Query<RegionListQuery>, QueryRejection>,
) -> Response {
    let query = query.map(|Query(query)| query).unwrap_or_default();
    let base = base_url(&shared.state.config, peer.ip(), &headers);
    let rsp = build_region_list(&shared.state, query.version.as_deref(), &base);
    #[cfg(feature = "plugins")]
    let rsp = {
        let client = shared.state.config.http.client_ip(peer.ip(), &headers);
        let version = query.version.as_deref().unwrap_or_default();
        crate::plugin::region_list(&shared.plugins, rsp, client, version).await
    };
    let body = STANDARD.encode(rsp.encode_to_vec());

    ([(header::CONTENT_TYPE, "text/plain")], body).into_response()
}

async fn cur_region(
    State(shared): State<Arc<Shared>>,
    Path(region): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    query: Result<Query<CurRegionQuery>, QueryRejection>,
) -> Response {
    let query = query.map(|Query(query)| query).unwrap_or_default();
    let client_ip = shared.state.config.http.client_ip(peer.ip(), &headers);

    if let Some(limiter) = &shared.cur_region_limiter
        && !limiter.admit(client_ip, shared.uptime_ms())
    {
        debug!("query_cur_region from {client_ip} over the limit");
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }

    let permit = match shared.sealing.clone().map(Semaphore::try_acquire_owned) {
        Some(Err(_)) => {
            debug!("query_cur_region from {client_ip} refused, sealing is at its cap");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        Some(Ok(permit)) => Some(permit),
        None => None,
    };

    // Two RSA private key operations per answer, too slow for an async worker.
    let answer = tokio::task::spawn_blocking(move || {
        let _permit = permit;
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
    client_ip: IpAddr,
) -> Result<Sealed, DispatchError> {
    let ask = Ask { region, query, client_ip };
    let now = shared.now();

    let decision = {
        let maintenance = shared.maintenance();
        let mut gates = shared.gates();
        let pick = |count| rand::random_range(0..count);
        decide(&shared.state, &mut gates, &maintenance, &ask, now, pick)
    };
    #[cfg(feature = "plugins")]
    let decision = crate::plugin::cur_region(&shared.plugins, decision, &ask);

    let plain = build_cur_region(decision, &shared.state)?;
    let key_id = query.key_id.as_deref();

    Ok(seal_response(&plain, key_id, &shared.state.keys)?)
}

async fn security_file() -> Response {
    ([(header::CONTENT_TYPE, "text/plain")], "").into_response()
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::extract::connect_info::MockConnectInfo;
    use axum::http::Request;
    use tower::ServiceExt;

    use super::*;
    use crate::testing::{DEV, state};

    async fn status(router: &Router) -> StatusCode {
        let request = Request::get("/query_cur_region/dev?version=OSRELWin7.2.0")
            .body(Body::empty())
            .unwrap();
        router.clone().oneshot(request).await.unwrap().status()
    }

    #[tokio::test]
    async fn query_cur_region_answers_503_while_sealing_is_at_its_cap() {
        let shared = Arc::new(Shared::new(state("cur_region_max_in_flight = 1", DEV)));
        let peer: SocketAddr = "203.0.113.9:40000".parse().unwrap();
        let router = router(shared.clone()).layer(MockConnectInfo(peer));
        let sealing = shared.sealing.clone().unwrap();
        let held = sealing.try_acquire_owned().unwrap();
        assert_eq!(status(&router).await, StatusCode::SERVICE_UNAVAILABLE);
        drop(held);
        assert_eq!(status(&router).await, StatusCode::OK);
        assert_eq!(shared.sealing.as_ref().unwrap().available_permits(), 1);
    }

    #[test]
    fn a_zero_cap_leaves_sealing_unbounded() {
        let shared = Shared::new(state("cur_region_max_in_flight = 0", DEV));
        assert!(shared.sealing.is_none());
    }
}
