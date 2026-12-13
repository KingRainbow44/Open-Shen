use std::io;
use std::thread;

use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{error, info};

use crate::Exit;

static REQUESTED: Notify = Notify::const_new();

#[derive(Clone, Copy, PartialEq, Eq)]
enum Received {
    Stop,
    Hangup,
}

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
    /// A second signal other than SIGHUP exits at once with `Exit::Forced`.
    pub fn install() -> io::Result<Self> {
        let mut signals = Signals::new()?;
        let token = CancellationToken::new();
        let cancel = token.clone();
        let listener = tokio::spawn(async move {
            next_signal(&mut signals).await;
            info!("shutdown requested");
            cancel.cancel();

            // A closed terminal can hang us up twice, and that must not skip the save.
            while next_signal(&mut signals).await == Received::Hangup {}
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

/// Requests the shutdown once process `pid` exits, as a launcher that can't signal us asks.
///
/// Fails at once when the process can't be watched.
pub fn shutdown_when_exits(pid: u32) -> io::Result<()> {
    let exited = process_exit(pid)?;
    thread::Builder::new()
        .name("watch-pid".into())
        .spawn(move || {
            exited();
            info!("watched process {pid} exited");
            request_shutdown();
        })?;

    Ok(())
}

async fn next_signal(signals: &mut Signals) -> Received {
    tokio::select! {
        received = signals.next() => received,
        () = REQUESTED.notified() => Received::Stop,
    }
}

#[cfg(unix)]
struct Signals {
    interrupt: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
    hangup: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Signals {
    fn new() -> io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
            hangup: signal(SignalKind::hangup())?,
        })
    }

    async fn next(&mut self) -> Received {
        tokio::select! {
            _ = self.interrupt.recv() => Received::Stop,
            _ = self.terminate.recv() => Received::Stop,
            _ = self.hangup.recv() => Received::Hangup,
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

    async fn next(&mut self) -> Received {
        tokio::select! {
            _ = self.ctrl_c.recv() => {}
            _ = self.ctrl_break.recv() => {}
            _ = self.ctrl_close.recv() => {}
        }

        Received::Stop
    }
}

/// Blocks until `pid` exits; the open happens before it returns, so a bad pid fails here.
#[cfg(windows)]
fn process_exit(pid: u32) -> io::Result<impl FnOnce() + Send> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

    use windows_sys::Win32::System::Threading::{
        INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };

    // SAFETY: plain open by pid; null is checked.
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: a process handle just returned to us.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };

    Ok(move || {
        // SAFETY: `process` is live and opened with synchronize access.
        unsafe { WaitForSingleObject(process.as_raw_handle(), INFINITE) };
    })
}

#[cfg(unix)]
fn process_exit(pid: u32) -> io::Result<impl FnOnce() + Send> {
    const POLL: std::time::Duration = std::time::Duration::from_millis(500);

    let pid = libc::pid_t::try_from(pid).map_err(io::Error::other)?;
    // EPERM still means the process is there.
    let alive = move || {
        // SAFETY: signal 0 only checks that the process exists.
        let found = unsafe { libc::kill(pid, 0) } == 0;
        found || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    };
    if !alive() {
        return Err(io::Error::from_raw_os_error(libc::ESRCH));
    }

    Ok(move || {
        while alive() {
            thread::sleep(POLL);
        }
    })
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

    #[cfg(unix)]
    #[test]
    fn the_watch_returns_once_the_process_exits() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let exited = process_exit(child.id()).unwrap();
        let (done, waited) = std::sync::mpsc::channel();
        thread::spawn(move || {
            exited();
            done.send(()).unwrap();
        });

        assert!(waited.recv_timeout(Duration::from_millis(300)).is_err());
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(waited.recv_timeout(Duration::from_secs(5)).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_process_that_is_gone_cannot_be_watched() {
        let mut child = std::process::Command::new("true").spawn().unwrap();
        child.wait().unwrap();
        assert!(process_exit(child.id()).is_err());
    }
}
