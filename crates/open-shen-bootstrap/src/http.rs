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

/// Serves until `shutdown` or a background failure before it (aborts the rest); first error wins.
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
    // Without it a `ConnectInfo<SocketAddr>` extractor answers 500, naming an internal type.
    let server = axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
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
    // Dropping `background` aborts its tasks, none of which was told to stop.
    if !shutdown.is_cancelled() {
        return first_error.map_or(Ok(()), Err);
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
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use axum::extract::ConnectInfo;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use tokio::sync::Notify;
    use tokio::time::{sleep, timeout};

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

    #[tokio::test(start_paused = true)]
    async fn handlers_see_the_peer_address() {
        let listen = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|probe| probe.local_addr())
            .unwrap();
        let router = axum::Router::new().route(
            "/",
            axum::routing::get(|ConnectInfo(peer): ConnectInfo<SocketAddr>| async move {
                peer.to_string()
            }),
        );
        let service = HttpService {
            listen,
            router,
            background: JoinSet::<Result<(), StoreLost>>::new(),
        };
        let shutdown = CancellationToken::new();
        let serving = tokio::spawn(serve_http(service, shutdown.clone()));
        let mut client = loop {
            match TcpStream::connect(listen).await {
                Ok(client) => break client,
                Err(_) => tokio::task::yield_now().await,
            }
        };
        let peer = client.local_addr().unwrap();
        client
            .write_all(b"GET / HTTP/1.1\r\nhost: test\r\nconnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut reply = String::new();
        client.read_to_string(&mut reply).await.unwrap();
        shutdown.cancel();
        serving.await.unwrap().unwrap();

        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        assert!(reply.ends_with(&peer.to_string()), "{reply}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_background_failure_after_shutdown_still_joins_the_other_tasks() {
        let listen = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|probe| probe.local_addr())
            .unwrap();
        let entered = Arc::new(Notify::new());
        let handler_entered = entered.clone();
        let router = axum::Router::new().route(
            "/",
            axum::routing::get(move || {
                let entered = handler_entered.clone();
                async move {
                    entered.notify_one();
                    sleep(Duration::from_millis(500)).await;
                }
            }),
        );
        let shutdown = CancellationToken::new();
        let finished = Arc::new(AtomicBool::new(false));
        let mut background = JoinSet::new();
        let failing = shutdown.clone();
        background.spawn(async move {
            failing.cancelled().await;
            Err(StoreLost)
        });
        let (stopping, cleaned_up) = (shutdown.clone(), finished.clone());
        background.spawn(async move {
            stopping.cancelled().await;
            sleep(Duration::from_millis(1500)).await;
            cleaned_up.store(true, Ordering::SeqCst);
            Ok(())
        });
        let service = HttpService {
            listen,
            router,
            background,
        };
        let serving = tokio::spawn(serve_http(service, shutdown.clone()));
        let mut client = loop {
            match TcpStream::connect(listen).await {
                Ok(client) => break client,
                Err(_) => tokio::task::yield_now().await,
            }
        };
        client
            .write_all(b"GET / HTTP/1.1\r\nhost: test\r\n\r\n")
            .await
            .unwrap();
        entered.notified().await;
        shutdown.cancel();

        let served = timeout(Duration::from_secs(60), serving)
            .await
            .expect("serve_http did not stop on shutdown")
            .unwrap();

        assert!(matches!(served, Err(HttpServeError::Background(StoreLost))));
        assert!(
            finished.load(Ordering::SeqCst),
            "a task was aborted after shutdown"
        );
    }
}
