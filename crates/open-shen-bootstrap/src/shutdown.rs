use std::io;

use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{error, info};

use crate::Exit;

/// The process's only signal handler.
///
/// Servers watch its token and never install their own.
pub struct ShutdownSignal {
    token: CancellationToken,
    listener: JoinHandle<()>,
}

impl ShutdownSignal {
    /// Listens for the shutdown signal. Must run inside a tokio runtime.
    ///
    /// A second signal exits at once with `Exit::Forced`.
    pub fn install() -> io::Result<Self> {
        let mut signals = Signals::new()?;
        let token = CancellationToken::new();
        let cancel = token.clone();
        let listener = tokio::spawn(async move {
            signals.next().await;
            info!("shutdown requested");
            cancel.cancel();

            signals.next().await;
            error!("second shutdown signal, exiting without waiting for servers");
            std::process::exit(Exit::Forced as i32);
        });

        Ok(Self { token, listener })
    }

    pub fn token(&self) -> CancellationToken {
        self.token.clone()
    }
}

impl Drop for ShutdownSignal {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

#[cfg(unix)]
struct Signals {
    interrupt: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Signals {
    fn new() -> io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    async fn next(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }
    }
}

#[cfg(windows)]
struct Signals(tokio::signal::windows::CtrlC);

#[cfg(windows)]
impl Signals {
    fn new() -> io::Result<Self> {
        tokio::signal::windows::ctrl_c().map(Self)
    }

    async fn next(&mut self) {
        self.0.recv().await;
    }
}
