use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU32;
use std::time::Duration;

use axum::extract::{ConnectInfo, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use open_shen_bootstrap::AddressLimiter;
use open_shen_types::UnixMillis;
use tracing::debug;

use crate::api::FrontendState;
use crate::api::error::ApiError;

/// Each public route's per-address budget; IPv6 counts per /64.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    /// The built-in page's budget, counted apart from it.
    Register,
    SignIn,
    Redeem,
    General,
}

impl Limit {
    const ALL: [Self; 4] = [Self::Register, Self::SignIn, Self::Redeem, Self::General];

    pub const fn attempts(self) -> NonZeroU32 {
        let attempts = match self {
            Self::Register => 5,
            Self::SignIn => 20,
            Self::Redeem => 10,
            Self::General => 120,
        };
        NonZeroU32::new(attempts).expect("every limit is above 0")
    }

    pub const fn window(self) -> Duration {
        match self {
            Self::Register => Duration::from_secs(60 * 60),
            Self::SignIn | Self::Redeem => Duration::from_secs(15 * 60),
            Self::General => Duration::from_secs(60),
        }
    }
}

/// One limiter per `Limit`, shared by every route that names it.
pub(crate) struct Limits([AddressLimiter; 4]);

impl Limits {
    pub(crate) fn new() -> Self {
        Self(Limit::ALL.map(|limit| AddressLimiter::new(limit.attempts(), limit.window())))
    }

    fn admit(&self, limit: Limit, client: IpAddr) -> bool {
        self.0[limit as usize].admit(client, UnixMillis::now().0)
    }
}

/// The route's limit layer, run before its auth layer.
///
/// `Retry-After` is the whole window: the limiter keeps no per-address oldest attempt.
pub(crate) async fn limit(
    State((state, limit)): State<(FrontendState, Limit)>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    let client = state.client_ip(peer, request.headers());
    if !state.limits.admit(limit, client) {
        debug!(
            "{} from {client} over its {limit:?} limit",
            request.uri().path()
        );
        return ApiError::rate_limited(limit.window().as_secs()).into_response();
    }

    next.run(request).await
}
