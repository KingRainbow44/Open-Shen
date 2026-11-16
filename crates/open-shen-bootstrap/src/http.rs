use std::io;
use std::net::SocketAddr;

use tokio::net::TcpListener;
use tokio::task::JoinSet;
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

/// Binds, serves with graceful shutdown, then joins `background`; first error wins.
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
    let served = axum::serve(listener, router)
        .with_graceful_shutdown(shutdown.cancelled_owned())
        .await;
    let mut first_error = served.err().map(HttpServeError::Serve);
    while let Some(joined) = background.join_next().await {
        let error = match joined {
            Ok(Ok(())) => continue,
            Ok(Err(error)) => HttpServeError::Background(error),
            Err(_) => HttpServeError::Panicked,
        };
        first_error.get_or_insert(error);
    }
    first_error.map_or(Ok(()), Err)
}
