use std::io;
use std::net::SocketAddr;
use std::pin::pin;

use tokio::net::TcpListener;
use tokio::task::{JoinError, JoinSet};
use tokio_util::sync::CancellationToken;

/// An HTTP server's router plus the tasks it runs beside it, so the all-in-one can merge routers.
pub struct HttpService<E> {
    pub listen: SocketAddr,
    pub router: axum::Router,
    pub background: JoinSet<Result<(), E>>,
}

#[derive(Debug, thiserror::Error)]
pub enum HttpServeError<E: std::error::Error> {
    #[error("bind {addr}: {source}")]
    Bind {
        addr: SocketAddr,
        #[source]
        source: io::Error,
    },
    #[error("serve: {0}")]
    Serve(io::Error),
    #[error(transparent)]
    Background(E),
    #[error("background task panicked")]
    Panicked,
}

/// Serves until `shutdown` or a background task fails (which aborts the rest); first error wins.
pub async fn serve_http<E: std::error::Error + 'static>(
    service: HttpService<E>,
    shutdown: CancellationToken,
) -> Result<(), HttpServeError<E>> {
    let HttpService {
        listen,
        router,
        mut background,
    } = service;
    let listener = TcpListener::bind(listen)
        .await
        .map_err(|source| HttpServeError::Bind {
            addr: listen,
            source,
        })?;
    let serving = shutdown.child_token();
    let server = axum::serve(listener, router)
        .with_graceful_shutdown(serving.clone().cancelled_owned())
        .into_future();
    let mut server = pin!(server);
    let mut first_error = None;
    let served = loop {
        tokio::select! {
            served = &mut server => break served,
            Some(joined) = background.join_next(), if first_error.is_none() => {
                first_error = failure(joined);
                if first_error.is_some() {
                    serving.cancel();
                }
            }
        }
    };
    if let Err(error) = served {
        first_error.get_or_insert(HttpServeError::Serve(error));
    }
    if let Some(error) = first_error.take() {
        return Err(error);
    }
    while let Some(joined) = background.join_next().await {
        if let Some(error) = failure(joined) {
            first_error.get_or_insert(error);
        }
    }
    first_error.map_or(Ok(()), Err)
}

fn failure<E: std::error::Error>(
    joined: Result<Result<(), E>, JoinError>,
) -> Option<HttpServeError<E>> {
    match joined {
        Ok(Ok(())) => None,
        Ok(Err(error)) => Some(HttpServeError::Background(error)),
        Err(_) => Some(HttpServeError::Panicked),
    }
}

#[cfg(test)]
mod tests {
    use std::future::pending;
    use std::time::Duration;

    use tokio::time::timeout;

    use super::*;

    #[derive(Debug, thiserror::Error)]
    #[error("store lost")]
    struct StoreLost;

    fn service(background: JoinSet<Result<(), StoreLost>>) -> HttpService<StoreLost> {
        HttpService {
            listen: "127.0.0.1:0".parse().unwrap(),
            router: axum::Router::new(),
            background,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_background_failure_before_shutdown_stops_serving_with_its_error() {
        let mut background = JoinSet::new();
        background.spawn(async { Err(StoreLost) });
        background.spawn(pending());
        let shutdown = CancellationToken::new();

        let served = timeout(
            Duration::from_secs(60),
            serve_http(service(background), shutdown.clone()),
        )
        .await
        .expect("serve_http kept serving after a background task failed");

        assert!(matches!(served, Err(HttpServeError::Background(StoreLost))));
        assert!(!shutdown.is_cancelled());
    }

    #[tokio::test(start_paused = true)]
    async fn background_tasks_are_joined_after_shutdown() {
        let shutdown = CancellationToken::new();
        let stopping = shutdown.clone();
        let mut background = JoinSet::new();
        background.spawn(async move {
            stopping.cancelled().await;
            Err(StoreLost)
        });
        shutdown.cancel();

        let served = timeout(
            Duration::from_secs(60),
            serve_http(service(background), shutdown),
        )
        .await
        .expect("serve_http did not stop on shutdown");

        assert!(matches!(served, Err(HttpServeError::Background(StoreLost))));
    }
}
