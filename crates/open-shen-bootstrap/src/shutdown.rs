use std::io;

use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{error, info};

use crate::Exit;

static REQUESTED: Notify = Notify::const_new();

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
            next_signal(&mut signals).await;
            info!("shutdown requested");
            cancel.cancel();

            next_signal(&mut signals).await;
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

/// Counts as a shutdown signal, for a console that reads Ctrl-C as a key.
pub fn request_shutdown() {
    REQUESTED.notify_one();
}

async fn next_signal(signals: &mut Signals) {
    tokio::select! {
        () = signals.next() => {}
        () = REQUESTED.notified() => {}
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
struct Signals {
    ctrl_c: tokio::signal::windows::CtrlC,
    ctrl_break: tokio::signal::windows::CtrlBreak,
    /// Windows kills the process a few seconds after a closed console's event, shut down or not.
    ctrl_close: tokio::signal::windows::CtrlClose,
}

#[cfg(windows)]
impl Signals {
    fn new() -> io::Result<Self> {
        use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close};
        Ok(Self {
            ctrl_c: ctrl_c()?,
            ctrl_break: ctrl_break()?,
            ctrl_close: ctrl_close()?,
        })
    }

    async fn next(&mut self) {
        tokio::select! {
            _ = self.ctrl_c.recv() => {}
            _ = self.ctrl_break.recv() => {}
            _ = self.ctrl_close.recv() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_shutdown_request_cancels_the_token_as_a_signal_does() {
        let signal = ShutdownSignal::install().unwrap();
        let token = signal.token();

        request_shutdown();

        let cancelled = tokio::time::timeout(Duration::from_secs(5), token.cancelled());
        assert!(cancelled.await.is_ok());
    }
}
