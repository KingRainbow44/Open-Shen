use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU32;
use std::time::Duration;

use axum::extract::{ConnectInfo, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use open_shen_bootstrap::AddressLimiter;
use open_shen_types::{AccountId, UnixMillis};
use tracing::debug;

use crate::accounts::{Accounts, address_key};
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

    /// The budget's key prefix in `BUDGETS_BUCKET`.
    const fn label(self) -> &'static str {
        match self {
            Self::Register => "api.register",
            Self::SignIn => "api.sign_in",
            Self::Redeem => "api.redeem",
            Self::Rename => "api.rename",
            Self::General => "api.general",
        }
    }
}

const RENAMES_PER_ACCOUNT: NonZeroU32 = NonZeroU32::new(5).expect("above 0");
const RENAME_ACCOUNT_WINDOW: Duration = Duration::from_secs(24 * 60 * 60);

/// The bucket every sdk counts the web budgets in.
pub const BUDGETS_BUCKET: &str = "global_budgets";

/// The longest budget window, so no key expires while its window still counts it.
pub const BUDGETS_TTL: Duration = RENAME_ACCOUNT_WINDOW;

/// The flood guard, counted per copy so a flood never turns into KV writes.
pub(crate) struct Limits {
    general: AddressLimiter,
}

impl Limits {
    pub(crate) fn new() -> Self {
        let general = AddressLimiter::new(Limit::General.attempts(), Limit::General.window());

        Self { general }
    }

    /// `Err(retry_after_secs)` once the address spent the limit's budget.
    async fn admit(&self, accounts: &Accounts, limit: Limit, client: IpAddr) -> Result<(), u64> {
        if limit == Limit::General {
            let admitted = self.general.admit(client, UnixMillis::now().0);
            return admitted.then_some(()).ok_or(limit.window().as_secs());
        }

        let key = address_key(limit.label(), client);
        accounts
            .spend_budget(key, limit.attempts(), limit.window())
            .await
    }
}

pub(crate) async fn admit_rename(accounts: &Accounts, account: AccountId) -> Result<(), u64> {
    let key = format!("api.rename_account.{}", account.0);
    accounts
        .spend_budget(key, RENAMES_PER_ACCOUNT, RENAME_ACCOUNT_WINDOW)
        .await
}

/// The route's limit layer, run before its auth layer.
///
/// The flood guard's `Retry-After` is its whole window: it keeps no per-address oldest attempt.
pub(crate) async fn limit(
    State((state, limit)): State<(FrontendState, Limit)>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    let client = state.client_ip(peer, request.headers());
    let admitted = state.limits.admit(&state.accounts, limit, client).await;
    if let Err(retry_after_secs) = admitted {
        debug!(
            "{} from {client} over its {limit:?} limit",
            request.uri().path()
        );
        return ApiError::rate_limited(retry_after_secs).into_response();
    }

    next.run(request).await
}
