use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::num::NonZeroU32;
use std::time::Duration;

use axum::extract::{ConnectInfo, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use open_shen_bootstrap::AddressLimiter;
use open_shen_types::{AccountId, UnixMillis};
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
    Rename,
    General,
}

impl Limit {
    const ALL: [Self; 5] = [
        Self::Register,
        Self::SignIn,
        Self::Redeem,
        Self::Rename,
        Self::General,
    ];

    pub const fn attempts(self) -> NonZeroU32 {
        let attempts = match self {
            Self::Register => 5,
            Self::SignIn => 20,
            Self::Redeem => 10,
            Self::Rename => 10,
            Self::General => 120,
        };
        NonZeroU32::new(attempts).expect("every limit is above 0")
    }

    pub const fn window(self) -> Duration {
        match self {
            Self::Register | Self::Rename => Duration::from_secs(60 * 60),
            Self::SignIn | Self::Redeem => Duration::from_secs(15 * 60),
            Self::General => Duration::from_secs(60),
        }
    }
}

const RENAMES_PER_ACCOUNT: NonZeroU32 = NonZeroU32::new(5).expect("above 0");
pub(crate) const RENAME_ACCOUNT_WINDOW: Duration = Duration::from_secs(24 * 60 * 60);

/// One limiter per `Limit`, shared by every route that names it, plus renames per account.
pub(crate) struct Limits {
    addresses: [AddressLimiter; 5],
    renames: AddressLimiter,
}

impl Limits {
    pub(crate) fn new() -> Self {
        Self {
            addresses: Limit::ALL
                .map(|limit| AddressLimiter::new(limit.attempts(), limit.window())),
            renames: AddressLimiter::new(RENAMES_PER_ACCOUNT, RENAME_ACCOUNT_WINDOW),
        }
    }

    fn admit(&self, limit: Limit, client: IpAddr) -> bool {
        self.addresses[limit as usize].admit(client, UnixMillis::now().0)
    }

    /// The limiter only counts keys, so the account id stands in as an IPv4 address.
    pub(crate) fn admit_rename(&self, account: AccountId) -> bool {
        let key = IpAddr::V4(Ipv4Addr::from(account.0));
        self.renames.admit(key, UnixMillis::now().0)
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
