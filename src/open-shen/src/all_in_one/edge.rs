use open_shen_bootstrap::{HttpServeError, HttpService, serve_http};
use open_shen_dispatch::{DispatchConfig, DispatchError};
use open_shen_sdk::{SdkConfig, SdkError};
use open_shen_transport::Broker;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::warn;

use super::BoxError;

#[derive(Debug, thiserror::Error)]
pub(super) enum EdgeError {
    #[error("sdk: {0}")]
    Sdk(#[from] SdkError),
    #[error("dispatch: {0}")]
    Dispatch(#[from] DispatchError),
}

/// Dispatch's routes on sdk's listener, its `/healthz` the one served; `dispatch` is closed after.
pub(super) async fn serve_sdk_with_dispatch(
    sdk: SdkConfig,
    sdk_broker: Broker,
    dispatch: DispatchConfig,
    dispatch_broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), BoxError> {
    let served = async {
        let sdk = open_shen_sdk::start(sdk, sdk_broker, shutdown.clone()).await;
        let sdk = sdk.map_err(EdgeError::from)?;
        let dispatch =
            open_shen_dispatch::start(dispatch, dispatch_broker.clone(), shutdown.clone());
        let dispatch = dispatch.await.map_err(EdgeError::from)?;
        let service = merge(sdk, dispatch, &shutdown);
        serve_http(service, shutdown.clone())
            .await
            .map_err(|error| -> BoxError {
                match error {
                    HttpServeError::Background(error) => error.into(),
                    other => other.into(),
                }
            })
    };
    let served = served.await;
    if let Err(error) = dispatch_broker.close().await {
        warn!("broker close: {error}");
    }
    served
}

fn merge(
    sdk: HttpService<SdkError>,
    dispatch: HttpService<DispatchError>,
    shutdown: &CancellationToken,
) -> HttpService<EdgeError> {
    let mut background = JoinSet::new();
    background.spawn(join_into(sdk.background, shutdown.clone()));
    background.spawn(join_into(dispatch.background, shutdown.clone()));
    HttpService {
        listen: sdk.listen,
        router: sdk.router.merge(dispatch.router),
        background,
    }
}

/// `serve_http`'s rule for one server's tasks: before `shutdown` the first error ends them all.
async fn join_into<E>(
    mut tasks: JoinSet<Result<(), E>>,
    shutdown: CancellationToken,
) -> Result<(), EdgeError>
where
    E: 'static,
    EdgeError: From<E>,
{
    let mut first = Ok(());
    while let Some(joined) = tasks.join_next().await {
        let ended = match joined {
            Ok(ended) => ended,
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            Err(_) => continue,
        };
        let Err(error) = ended else { continue };
        // Returning drops `tasks`, which aborts the rest, as `serve_http` does to its own.
        if !shutdown.is_cancelled() {
            return Err(error.into());
        }
        first = first.and(Err(error.into()));
    }
    first
}

#[cfg(test)]
mod tests {
    use std::future::pending;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use tokio::time::{sleep, timeout};

    use super::*;

    const WAIT: Duration = Duration::from_secs(30);

    fn lost(why: &str) -> SdkError {
        SdkError::Turnstile(why.to_owned())
    }

    #[tokio::test(start_paused = true)]
    async fn before_shutdown_the_first_failure_ends_the_rest_at_once() {
        let mut tasks = JoinSet::new();
        tasks.spawn(pending::<Result<(), SdkError>>());
        tasks.spawn(async { Err(lost("store")) });

        let joined = timeout(WAIT, join_into(tasks, CancellationToken::new())).await;

        let joined = joined.expect("the failure ends the join at once");
        assert!(matches!(joined, Err(EdgeError::Sdk(SdkError::Turnstile(why))) if why == "store"));
    }

    #[tokio::test(start_paused = true)]
    async fn after_shutdown_every_task_is_joined_and_the_first_failure_wins() {
        let finished = Arc::new(AtomicBool::new(false));
        let mut tasks = JoinSet::new();
        let late = finished.clone();
        tasks.spawn(async move {
            sleep(Duration::from_secs(1)).await;
            late.store(true, Ordering::Relaxed);
            Err(lost("second"))
        });
        tasks.spawn(async { Err(lost("first")) });
        let shutdown = CancellationToken::new();
        shutdown.cancel();

        let joined = timeout(WAIT, join_into(tasks, shutdown)).await;

        let joined = joined.expect("every task ends");
        assert!(finished.load(Ordering::Relaxed));
        assert!(matches!(joined, Err(EdgeError::Sdk(SdkError::Turnstile(why))) if why == "first"));
    }
}
