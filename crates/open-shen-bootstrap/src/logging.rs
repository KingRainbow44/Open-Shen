use std::env::VarError;
use std::io::{self, Write};
use std::sync::{Mutex, PoisonError};

use tracing_appender::non_blocking::{ErrorCounter, NonBlocking, NonBlockingBuilder, WorkerGuard};
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt};

use crate::{LogFormat, LoggingConfig};

#[derive(Debug, thiserror::Error)]
pub enum LoggingError {
    #[error("filter `{0}`: {1}")]
    Filter(String, String),
    #[error("a global subscriber is already set")]
    AlreadySet,
}

/// Hold for the whole process: dropping it flushes the queued lines and reports any dropped.
#[must_use = "dropping the guard stops the log writer"]
pub struct LogGuard {
    _worker: WorkerGuard,
    dropped: ErrorCounter,
}

impl Drop for LogGuard {
    fn drop(&mut self) {
        let dropped = self.dropped.dropped_lines();
        if dropped > 0 {
            eprintln!("logging: {dropped} lines dropped while the output fell behind");
        }
    }
}

/// Logs to stdout, or to the printer `print_logs_with` installs.
///
/// A non-empty `RUST_LOG` replaces `level` entirely.
pub fn init_logging(config: &LoggingConfig) -> Result<LogGuard, LoggingError> {
    let chosen = directives(std::env::var(EnvFilter::DEFAULT_ENV), &config.level)?;
    let directives = cap_async_nats(chosen);
    let filter = EnvFilter::try_new(&directives)
        .map_err(|error| LoggingError::Filter(directives, error.to_string()))?;

    let ansi = ansi_output();
    let (writer, worker) = non_blocking(Output(io::stdout()));
    let dropped = writer.error_counter();
    let registry = tracing_subscriber::registry().with(filter);
    let installed = match config.format {
        LogFormat::Text => registry
            .with(fmt::layer().with_ansi(ansi).with_writer(writer))
            .try_init(),
        LogFormat::Pretty => registry
            .with(fmt::layer().pretty().with_ansi(ansi).with_writer(writer))
            .try_init(),
        LogFormat::Json => registry
            .with(fmt::layer().json().with_span_list(true).with_writer(writer))
            .try_init(),
    };

    installed.map_err(|_| LoggingError::AlreadySet)?;

    Ok(LogGuard { _worker: worker, dropped })
}

/// Whether stdout takes ANSI escapes; on Windows this first turns VT processing on.
#[cfg(not(windows))]
pub fn ansi_output() -> bool {
    use std::io::IsTerminal;

    io::stdout().is_terminal()
}

/// Whether stdout takes ANSI escapes; on Windows this first turns VT processing on.
#[cfg(windows)]
pub fn ansi_output() -> bool {
    use windows_sys::Win32::System::Console::{
        ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle, STD_OUTPUT_HANDLE,
        SetConsoleMode,
    };

    let mut mode = 0;
    // SAFETY: `GetStdHandle` takes a constant and touches no memory of ours.
    let stdout = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    // SAFETY: `mode` is a live `u32` the call writes.
    if unsafe { GetConsoleMode(stdout, &mut mode) } == 0 {
        return false;
    }

    // SAFETY: `stdout` is the handle the mode was just read from.
    unsafe { SetConsoleMode(stdout, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0 }
}

/// Takes one formatted log line, for a line editor that keeps its prompt below the log.
///
/// Runs under the log writer's lock, so it must never block.
pub type LinePrinter = Box<dyn FnMut(String) -> io::Result<()> + Send>;

static PRINTER: Mutex<Option<LinePrinter>> = Mutex::new(None);

/// Sends log lines to `printer` until the guard drops, then to stdout again.
pub fn print_logs_with(printer: LinePrinter) -> PrinterGuard {
    *PRINTER.lock().unwrap_or_else(PoisonError::into_inner) = Some(printer);

    PrinterGuard(())
}

#[must_use = "dropping the guard sends log lines to stdout again"]
pub struct PrinterGuard(());

impl Drop for PrinterGuard {
    fn drop(&mut self) {
        *PRINTER.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Stdout, or the printer a line editor installed; a line it refuses goes to stdout.
struct Output<W>(W);

impl<W: Write> Write for Output<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut printer = PRINTER.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(print) = printer.as_mut()
            && print(String::from_utf8_lossy(buf).into_owned()).is_ok()
        {
            return Ok(buf.len());
        }

        self.0.write_all(buf)?;

        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// Lossy, so a full queue drops lines rather than stall the thread that logs.
fn non_blocking(output: impl Write + Send + 'static) -> (NonBlocking, WorkerGuard) {
    NonBlockingBuilder::default().lossy(true).finish(output)
}

/// Empty counts as unset, or Compose's `${RUST_LOG:-}` would switch every line off.
fn directives(rust_log: Result<String, VarError>, level: &str) -> Result<String, LoggingError> {
    match rust_log {
        Ok(directives) if !directives.is_empty() => Ok(directives),
        Ok(_) | Err(VarError::NotPresent) => Ok(level.to_owned()),
        Err(VarError::NotUnicode(raw)) => Err(LoggingError::Filter(
            raw.to_string_lossy().into_owned(),
            "not valid Unicode".into(),
        )),
    }
}

/// Cap async-nats (info per dropped message) at warn but never louder. Later directives win.
fn cap_async_nats(chosen: String) -> String {
    let hint = EnvFilter::try_new(&chosen)
        .ok()
        .and_then(|filter| filter.max_level_hint());
    if hint.is_some_and(|hint| hint <= LevelFilter::WARN) {
        return chosen;
    }

    format!("async_nats=warn,{chosen}")
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use tracing_appender::non_blocking::DEFAULT_BUFFERED_LINES_LIMIT;

    use super::*;

    /// Blocks every write until the sender is dropped, like stdout on a disk that stalls.
    struct Stuck(mpsc::Receiver<()>);

    impl Write for Stuck {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let _ = self.0.recv();
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_stuck_output_drops_lines_instead_of_blocking_the_caller() {
        let (release, gate) = mpsc::channel();
        let (writer, worker) = non_blocking(Stuck(gate));

        let (done, finished) = mpsc::channel();
        let mut caller = writer.clone();
        thread::spawn(move || {
            for _ in 0..2 * DEFAULT_BUFFERED_LINES_LIMIT {
                caller.write_all(b"line\n").unwrap();
            }
            done.send(()).unwrap();
        });

        let finished = finished.recv_timeout(Duration::from_secs(10));

        drop(release);

        assert!(finished.is_ok(), "the caller blocked on the stuck output");
        assert!(writer.error_counter().dropped_lines() > 0);

        drop(worker);
    }

    #[test]
    fn log_lines_reach_the_printer_until_its_guard_drops_and_refused_ones_reach_stdout() {
        let (lines, printed) = mpsc::channel();
        let guard = print_logs_with(Box::new(move |line| match line.as_str() {
            "refused\n" => Err(io::Error::other("the editor's queue is full")),
            _ => lines.send(line).map_err(io::Error::other),
        }));
        let mut output = Output(Vec::new());

        output.write_all(b"first\n").unwrap();
        output.write_all(b"refused\n").unwrap();
        drop(guard);
        output.write_all(b"after\n").unwrap();

        assert_eq!(printed.try_iter().collect::<Vec<_>>(), ["first\n"]);
        assert_eq!(output.0, b"refused\nafter\n");
        assert!(PRINTER.lock().unwrap().is_none());
    }

    #[test]
    fn an_empty_rust_log_falls_back_to_the_configured_level() {
        assert_eq!(directives(Ok(String::new()), "info").unwrap(), "info");
        assert_eq!(
            directives(Err(VarError::NotPresent), "info").unwrap(),
            "info"
        );
        assert_eq!(directives(Ok("debug".into()), "info").unwrap(), "debug");
    }

    #[cfg(unix)]
    #[test]
    fn a_rust_log_that_is_not_unicode_is_a_filter_error() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let raw = OsString::from_vec(vec![b'i', b'n', 0xff]);
        let error = directives(Err(VarError::NotUnicode(raw)), "info").unwrap_err();
        assert!(matches!(error, LoggingError::Filter(..)), "{error}");
    }

    #[test]
    fn async_nats_is_capped_at_warn_but_never_raised() {
        for chosen in ["info", "debug,foo=error", "warn,async_nats=debug"] {
            assert_eq!(
                cap_async_nats(chosen.into()),
                format!("async_nats=warn,{chosen}")
            );
        }
        for chosen in ["warn", "error", "off", "error,foo=warn"] {
            assert_eq!(cap_async_nats(chosen.into()), chosen);
        }
    }
}
