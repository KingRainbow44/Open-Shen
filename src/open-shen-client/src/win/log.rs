//! Tracing to `open-shen-patch.log` beside the game, and to a console when one is asked for.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use windows_sys::Win32::System::Console::AllocConsole;

use crate::config::Console;

const LOG_FILE: &str = "open-shen-patch.log";

pub(super) fn path(game_dir: &Path) -> PathBuf {
    game_dir.join(LOG_FILE)
}

/// Truncates the log at each start.
///
/// Without a writable game folder only the console logs.
pub(super) fn init(game_dir: &Path, console: Console) -> PathBuf {
    let path = path(game_dir);
    let file = File::create(&path)
        .ok()
        .map(|file| fmt::layer().with_ansi(false).with_writer(Mutex::new(file)));

    let stdout = (console == Console::Shown).then(|| {
        // SAFETY: no preconditions; a process that already has a console just keeps it.
        unsafe { AllocConsole() };
        fmt::layer().with_writer(io::stdout)
    });

    // Ignored: a second `init` in one process keeps the first subscriber.
    let _ = tracing_subscriber::registry()
        .with(LevelFilter::DEBUG)
        .with(file)
        .with(stdout)
        .try_init();

    path
}
