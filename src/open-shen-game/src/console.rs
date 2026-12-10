//! The terminal frontend: one operator line at a time, replies printed to stdout.

use open_shen_commands::PlayerSpec;
use open_shen_commands::render::{ColorDepth, ansi};
use open_shen_transport::Broker;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::commands::{ConsoleHandle, TargetChange};
use crate::config::ConsoleColor;
use crate::{GameConfig, GameError, GameServer};

/// Reads lines until EOF or `shutdown`, through the line editor when the terminal can hold one.
pub async fn run_stdin(handle: ConsoleHandle, color: ConsoleColor, shutdown: CancellationToken) {
    ignore_sigttin();

    if let Some(editor) = editor::start(&handle, color, &shutdown) {
        return editor.serve(&handle, &shutdown).await;
    }

    serve_lines(&handle, read_lines(), None, &shutdown, |_| {}).await;
}

/// Runs each line, keeping the remembered target for the process; `answered` hears it after each.
async fn serve_lines(
    handle: &ConsoleHandle,
    mut lines: mpsc::Receiver<String>,
    color: Option<ColorDepth>,
    shutdown: &CancellationToken,
    mut answered: impl FnMut(Option<PlayerSpec>),
) {
    let mut target = None;
    loop {
        let line = tokio::select! {
            () = shutdown.cancelled() => break,
            line = lines.recv() => line,
        };

        let Some(line) = line else {
            debug!("stdin closed, the console stops reading");
            break;
        };

        if line.trim().is_empty() {
            continue;
        }

        let executed = tokio::select! {
            () = shutdown.cancelled() => break,
            executed = handle.run_operator_line(&line, target) => executed,
        };

        match executed.target {
            TargetChange::Keep => {}
            TargetChange::Set(spec) => target = Some(spec),
            TargetChange::Clear => target = None,
        }

        let printed = match color {
            Some(depth) => ansi(&executed.reply, depth),
            None => executed.lines(),
        };
        for reply in printed {
            println!("{reply}");
        }

        answered(target);
    }
}

/// A plain thread: tokio's stdin read can't be cancelled and would stall runtime shutdown.
fn read_lines() -> mpsc::Receiver<String> {
    let (lines, received) = mpsc::channel(1);
    let reader = std::thread::Builder::new()
        .name("console-stdin".to_owned())
        .spawn(move || {
            for line in std::io::stdin().lines() {
                let line = match line {
                    Ok(line) => line,
                    Err(error) => {
                        info!("stdin console off: {error}");
                        break;
                    }
                };
                if lines.blocking_send(line).is_err() {
                    break;
                }
            }
        });

    if let Err(error) = reader {
        warn!("no stdin console, its reader thread did not start: {error}");
    }

    received
}

/// What the stock binaries run: `game`, with the stdin console when `[game.console]` keeps it.
pub async fn serve_with_stdin(
    game: GameServer,
    config: GameConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), GameError> {
    let stop = shutdown.child_token();
    let console = &config.game.console;
    let reader = console
        .stdin
        .then(|| tokio::spawn(run_stdin(game.console(), console.color, stop.clone())));

    let served = game.run(config, broker, shutdown).await;
    stop.cancel();
    if let Some(reader) = reader
        && let Err(error) = reader.await
    {
        warn!("stdin console task failed: {error}");
    }

    served
}

/// A read from a shell's background job then fails with EIO instead of stopping the server.
#[cfg(unix)]
fn ignore_sigttin() {
    // SAFETY: `SIG_IGN` installs no handler, so nothing runs in signal context.
    unsafe { libc::signal(libc::SIGTTIN, libc::SIG_IGN) };
}

#[cfg(not(unix))]
fn ignore_sigttin() {}

/// The line editor: history, Tab completion, hints, and log lines printed above the prompt.
mod editor {
    use std::borrow::Cow;
    use std::ffi::OsStr;
    use std::io::{self, IsTerminal, Write};
    #[cfg(unix)]
    use std::mem::MaybeUninit;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, OnceLock, PoisonError, mpsc as std_mpsc};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use open_shen_bootstrap::{LinePrinter, PrinterGuard, print_logs_with};
    use open_shen_commands::render::{ColorDepth, ansi};
    use open_shen_commands::{PlayerSpec, Players, Reply, Suggestions, Text};
    use rustyline::completion::{Completer, Pair};
    use rustyline::error::ReadlineError;
    use rustyline::highlight::Highlighter;
    use rustyline::hint::{Hint, Hinter};
    use rustyline::history::MemHistory;
    use rustyline::validate::Validator;
    use rustyline::{
        Cmd, CompletionType, ConditionalEventHandler, Config, Event, EventContext, EventHandler,
        ExternalPrinter, Helper, KeyEvent, Movement, RepeatCount,
    };
    use tokio::sync::mpsc;
    use tokio_util::sync::CancellationToken;
    use tracing::{debug, info, warn};
    #[cfg(windows)]
    use windows_sys::Win32::System::Console::{
        CONSOLE_MODE, ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle,
        STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleMode,
    };

    use super::serve_lines;
    use crate::commands::ConsoleHandle;
    use crate::commands::handle::NoPlayers;
    use crate::config::ConsoleColor;

    type LineEditor = rustyline::Editor<Completion, MemHistory>;
    type SharedPlayers = Arc<Mutex<Box<dyn Players + Send + Sync>>>;
    type Queued = Arc<Mutex<std_mpsc::Receiver<String>>>;

    /// A fetch waits on node, so Tab and the hints read the last one instead.
    const PLAYERS_REFRESH: Duration = Duration::from_secs(2);
    /// Log lines waiting for the editor; past this, a line goes straight to stdout.
    const QUEUED_LOG_LINES: usize = 1024;

    static SAVED: OnceLock<SavedMode> = OnceLock::new();
    /// Set around `readline`, the only time the terminal is raw.
    static READING: AtomicBool = AtomicBool::new(false);

    /// The editor thread hands its lines over here and waits for the target each one leaves.
    pub(super) struct Editor {
        lines: mpsc::Receiver<String>,
        targets: std_mpsc::Sender<Option<PlayerSpec>>,
        players: SharedPlayers,
        color: Option<ColorDepth>,
        thread: JoinHandle<()>,
        logs: PrinterGuard,
        queued: Queued,
    }

    /// `None` leaves stdin to the plain reader: no terminal, a dumb one, or a background job.
    pub(super) fn start(
        handle: &ConsoleHandle,
        color: ConsoleColor,
        shutdown: &CancellationToken,
    ) -> Option<Editor> {
        if !Terminal::current().holds_editor() {
            return None;
        }

        let saved = SavedMode::read()?;
        let color = color_depth(
            color,
            std::env::var_os("NO_COLOR").as_deref(),
            std::env::var_os("COLORTERM").as_deref(),
        );
        #[cfg(windows)]
        let color = if ansi_output() { color } else { None };
        let players: SharedPlayers = Arc::new(Mutex::new(Box::new(NoPlayers)));
        let suspended = Arc::new(AtomicBool::new(false));
        let completion = Completion {
            console: handle.clone(),
            target: None,
            players: players.clone(),
            color,
        };
        let mut editor = match build(completion, suspended.clone()) {
            Ok(editor) => editor,
            Err(error) => {
                debug!("no console editor: {error}");
                return None;
            }
        };

        let printer = match editor.create_external_printer() {
            Ok(printer) => printer,
            Err(error) => {
                debug!("no console editor, the terminal takes no printer: {error}");
                return None;
            }
        };

        // Before the first prompt, so no log line lands on it unseen.
        let (logs, queued) = match queue_lines(printer) {
            Ok((printer, queued)) => (print_logs_with(printer), queued),
            Err(error) => {
                warn!("no console editor, its log thread did not start: {error}");
                return None;
            }
        };

        let (sender, lines) = mpsc::channel(1);
        let (targets, answers) = std_mpsc::channel();
        let closing = shutdown.clone();
        let spawned = thread::Builder::new()
            .name("console-editor".to_owned())
            .spawn(move || edit(editor, sender, answers, closing, suspended));
        let thread = match spawned {
            Ok(thread) => thread,
            Err(error) => {
                warn!("no console editor, its thread did not start: {error}");
                return None;
            }
        };

        #[cfg(unix)]
        {
            ignore_sigttou();
            hold_terminal(saved);
        }
        #[cfg(windows)]
        let _ = SAVED.set(saved);

        Some(Editor {
            lines,
            targets,
            players,
            color,
            thread,
            logs,
            queued,
        })
    }

    impl Editor {
        /// Runs the editor's lines, then hands the terminal back as it was.
        pub(super) async fn serve(self, handle: &ConsoleHandle, shutdown: &CancellationToken) {
            let Self {
                lines,
                targets,
                players,
                color,
                thread,
                logs,
                queued,
            } = self;
            let served = serve_lines(handle, lines, color, shutdown, move |target| {
                // Fails only once the editor thread has ended, and its lines close with it.
                let _ = targets.send(target);
            });

            tokio::select! {
                () = served => {}
                () = refresh_players(handle, &players) => {}
            }

            drop(logs);
            if thread.is_finished() {
                if thread.join().is_err() {
                    info!("console editor off: its thread panicked");
                }

                return;
            }

            // Nothing cancels a read, so a shutdown leaves the thread in it until exit.
            if READING.load(Ordering::SeqCst) {
                restore_terminal();
                println!();
                for line in unprinted(&queued) {
                    print!("{line}");
                }
            }
        }
    }

    async fn refresh_players(handle: &ConsoleHandle, players: &SharedPlayers) {
        loop {
            let gathered = handle.players().await;
            *players.lock().unwrap_or_else(PoisonError::into_inner) = gathered;

            tokio::time::sleep(PLAYERS_REFRESH).await;
        }
    }

    fn edit(
        mut editor: LineEditor,
        lines: mpsc::Sender<String>,
        answers: std_mpsc::Receiver<Option<PlayerSpec>>,
        closing: CancellationToken,
        #[cfg_attr(windows, expect(unused_variables))] suspended: Arc<AtomicBool>,
    ) {
        let mut target = None;
        // No prompt after shutdown; on Unix, one that races past this check is restored at exit.
        while !closing.is_cancelled() {
            // After a Ctrl-Z mid-line and `bg`, raw mode would take the terminal from the shell.
            if !foreground() {
                info!("console editor off: the server went to the background");
                return;
            }

            READING.store(true, Ordering::SeqCst);
            let read = editor.readline(&prompt(target));
            READING.store(false, Ordering::SeqCst);

            let line = match read {
                Ok(line) => line,
                #[cfg(unix)]
                Err(ReadlineError::Interrupted) if suspended.swap(false, Ordering::SeqCst) => {
                    stop_job();
                    continue;
                }
                Err(ReadlineError::Interrupted) => {
                    interrupt();
                    return;
                }
                Err(ReadlineError::Eof) => {
                    debug!("Ctrl-D closed the console");
                    return;
                }
                Err(error) => {
                    info!("console editor off: {error}");
                    return;
                }
            };

            if line.trim().is_empty() {
                continue;
            }

            if let Err(error) = editor.add_history_entry(line.as_str()) {
                debug!("console history skipped a line: {error}");
            }

            if lines.blocking_send(line).is_err() {
                return;
            }

            let Ok(left) = answers.recv() else {
                return;
            };

            target = left;
            if let Some(completion) = editor.helper_mut() {
                completion.target = target;
            }
        }
    }

    fn build(
        completion: Completion,
        #[cfg_attr(windows, expect(unused_variables))] suspended: Arc<AtomicBool>,
    ) -> rustyline::Result<LineEditor> {
        let config = Config::builder()
            .completion_type(CompletionType::List)
            .build();
        let mut editor = LineEditor::with_history(config, MemHistory::new())?;
        let ctrl_c = EventHandler::Conditional(Box::new(ClearTypedLine));

        editor.set_helper(Some(completion));
        editor.bind_sequence(KeyEvent::ctrl('C'), ctrl_c);
        // Windows has no job to stop, so its Ctrl-Z keeps rustyline's own meaning.
        #[cfg(unix)]
        editor.bind_sequence(
            KeyEvent::ctrl('Z'),
            EventHandler::Conditional(Box::new(Suspend(suspended))),
        );

        Ok(editor)
    }

    /// Hands log lines to a thread of their own: rustyline's printer blocks while a Tab waits.
    fn queue_lines(
        mut printer: impl ExternalPrinter + Send + 'static,
    ) -> io::Result<(LinePrinter, Queued)> {
        let (queue, queued) = std_mpsc::sync_channel::<String>(QUEUED_LOG_LINES);
        let queued = Arc::new(Mutex::new(queued));
        let taken = queued.clone();
        thread::Builder::new()
            .name("console-logs".to_owned())
            .spawn(move || {
                loop {
                    let Ok(line) = taken.lock().unwrap_or_else(PoisonError::into_inner).recv()
                    else {
                        return;
                    };

                    if let Err(error) = printer.print(line) {
                        eprintln!("a log line missed the console: {error}");
                    }
                }
            })?;

        let print: LinePrinter =
            Box::new(move |line| queue.try_send(line).map_err(io::Error::other));

        Ok((print, queued))
    }

    /// The lines the log thread never took; call after dropping the printer, or it waits.
    fn unprinted(queued: &Queued) -> Vec<String> {
        let queued = queued.lock().unwrap_or_else(PoisonError::into_inner);

        queued.try_iter().collect()
    }

    fn prompt(target: Option<PlayerSpec>) -> String {
        match target {
            Some(target) => format!("{target} > "),
            None => "> ".to_owned(),
        }
    }

    /// Ctrl-C on an empty line, or a SIGINT the editor caught: the shutdown handler takes it.
    #[cfg(unix)]
    fn interrupt() {
        // SAFETY: `getpid` only reads the process id.
        let pid = unsafe { libc::getpid() };
        // SAFETY: a signal to our own process, which tokio's handler receives.
        if unsafe { libc::kill(pid, libc::SIGINT) } != 0 {
            warn!(
                "Ctrl-C did not reach the shutdown handler: {}",
                io::Error::last_os_error()
            );
        }
    }

    /// Raw mode reads Ctrl-C as a key, so no console event reaches the shutdown handler.
    #[cfg(windows)]
    fn interrupt() {
        open_shen_bootstrap::request_shutdown();
    }

    /// Stops the job as Ctrl-Z does outside the editor.
    #[cfg(unix)]
    fn stop_job() {
        // SAFETY: SIGTSTP to our own process group, whose default action stops it.
        if unsafe { libc::kill(0, libc::SIGTSTP) } != 0 {
            warn!(
                "Ctrl-Z did not stop the server: {}",
                io::Error::last_os_error()
            );
        }
    }

    /// `NO_COLOR` counts only when set to something, as no-color.org asks.
    fn color_depth(
        color: ConsoleColor,
        no_color: Option<&OsStr>,
        colorterm: Option<&OsStr>,
    ) -> Option<ColorDepth> {
        let no_color = no_color.is_some_and(|value| !value.is_empty());
        if color == ConsoleColor::Never || no_color {
            return None;
        }

        let true_color = colorterm.is_some_and(|value| value == "truecolor" || value == "24bit");

        Some(if true_color {
            ColorDepth::TrueColor
        } else {
            ColorDepth::Indexed
        })
    }

    /// What the terminal offers the editor, read once at startup.
    #[derive(Clone, Copy, Debug)]
    struct Terminal {
        stdin: bool,
        stdout: bool,
        dumb: bool,
        foreground: bool,
    }

    impl Terminal {
        fn current() -> Self {
            Self {
                stdin: io::stdin().is_terminal(),
                stdout: io::stdout().is_terminal(),
                dumb: std::env::var("TERM").is_ok_and(|term| term == "dumb"),
                foreground: foreground(),
            }
        }

        fn holds_editor(self) -> bool {
            self.stdin && self.stdout && !self.dumb && self.foreground
        }
    }

    /// A `bg` mid-read then lets rustyline leave raw mode instead of stopping the server.
    #[cfg(unix)]
    fn ignore_sigttou() {
        // SAFETY: `SIG_IGN` installs no handler, so nothing runs in signal context.
        unsafe { libc::signal(libc::SIGTTOU, libc::SIG_IGN) };
    }

    /// A shell's background job would stop on its first read, or fail it with SIGTTIN ignored.
    #[cfg(unix)]
    fn foreground() -> bool {
        // SAFETY: `tcgetpgrp` only reads the terminal's foreground process group.
        let terminal = unsafe { libc::tcgetpgrp(libc::STDIN_FILENO) };
        // SAFETY: `getpgrp` only reads our own process group.
        let own = unsafe { libc::getpgrp() };

        terminal == own
    }

    /// A Windows console has no job control, so the server is always in its foreground.
    #[cfg(windows)]
    fn foreground() -> bool {
        true
    }

    /// Stdin's terminal mode before the editor, put back when the console stops.
    #[cfg(unix)]
    #[derive(Clone, Copy)]
    struct SavedMode(libc::termios);

    #[cfg(unix)]
    impl SavedMode {
        fn read() -> Option<Self> {
            let mut mode = MaybeUninit::uninit();
            // SAFETY: `tcgetattr` writes a whole `termios` to `mode` before it returns 0.
            let read = unsafe { libc::tcgetattr(libc::STDIN_FILENO, mode.as_mut_ptr()) };
            if read != 0 {
                return None;
            }

            // SAFETY: `tcgetattr` returned 0, so `mode` is filled.
            Some(Self(unsafe { mode.assume_init() }))
        }

        /// The editor restores it too, but only when its read returns, never on `process::exit`.
        fn restore(&self) -> io::Result<()> {
            // SAFETY: `self.0` is a mode `tcgetattr` read from this same descriptor.
            let restored = unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &self.0) };
            match restored {
                0 => Ok(()),
                _ => Err(io::Error::last_os_error()),
            }
        }
    }

    /// Stdin's console mode before the editor, put back when the console stops.
    #[cfg(windows)]
    #[derive(Clone, Copy)]
    struct SavedMode(CONSOLE_MODE);

    #[cfg(windows)]
    impl SavedMode {
        fn read() -> Option<Self> {
            let mut mode = 0;
            // SAFETY: `GetStdHandle` takes a constant and touches no memory of ours.
            let stdin = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
            // SAFETY: `mode` is a live `u32` the call writes.
            let read = unsafe { GetConsoleMode(stdin, &mut mode) };

            (read != 0).then_some(Self(mode))
        }

        fn restore(&self) -> io::Result<()> {
            // SAFETY: `GetStdHandle` takes a constant and touches no memory of ours.
            let stdin = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
            // SAFETY: `self.0` is a mode `GetConsoleMode` read from this same handle.
            let restored = unsafe { SetConsoleMode(stdin, self.0) };
            match restored {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            }
        }
    }

    /// Conhost prints ANSI escapes as text until stdout turns VT processing on.
    #[cfg(windows)]
    fn ansi_output() -> bool {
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

    /// Restores the saved mode at exit and on a panic on `main`, if the editor is still reading.
    #[cfg(unix)]
    fn hold_terminal(saved: SavedMode) {
        if SAVED.set(saved).is_err() {
            return;
        }

        // SAFETY: `restore_at_exit` only reads statics, calls `tcsetattr` and writes to stderr.
        if unsafe { libc::atexit(restore_at_exit) } != 0 {
            warn!("the terminal mode will not be restored at exit");
        }

        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // Only a panic on `main` ends the process; elsewhere the editor reads on or restores.
            if thread::current().name() == Some("main") {
                restore_terminal();
            }

            previous(info);
        }));
    }

    /// A read still pending at exit would leave the shell without echo.
    #[cfg(unix)]
    extern "C" fn restore_at_exit() {
        restore_terminal();
    }

    fn restore_terminal() {
        let Some(saved) = SAVED.get() else {
            return;
        };

        if !READING.load(Ordering::SeqCst) {
            return;
        }

        if let Err(error) = saved.restore() {
            // At exit the logger is gone, and a failed stderr leaves nobody to tell.
            let _ = writeln!(io::stderr(), "the terminal mode was not restored: {error}");
        }
    }

    /// Ctrl-C clears a typed line; on an empty one it interrupts the read.
    struct ClearTypedLine;

    impl ConditionalEventHandler for ClearTypedLine {
        fn handle(
            &self,
            _: &Event,
            _: RepeatCount,
            _: bool,
            context: &EventContext<'_>,
        ) -> Option<Cmd> {
            (!context.line().is_empty()).then_some(Cmd::Kill(Movement::WholeLine))
        }
    }

    /// Ctrl-Z ends the read first, so the job never stops with the terminal raw.
    #[cfg(unix)]
    struct Suspend(Arc<AtomicBool>);

    #[cfg(unix)]
    impl ConditionalEventHandler for Suspend {
        fn handle(&self, _: &Event, _: RepeatCount, _: bool, _: &EventContext<'_>) -> Option<Cmd> {
            self.0.store(true, Ordering::SeqCst);

            Some(Cmd::Interrupt)
        }
    }

    /// Completes and hints through the game's dispatcher, as the operator holding every node.
    struct Completion {
        console: ConsoleHandle,
        target: Option<PlayerSpec>,
        players: SharedPlayers,
        color: Option<ColorDepth>,
    }

    impl Completion {
        fn suggest(&self, line: &str, pos: usize) -> Suggestions {
            let players = self.players.lock().unwrap_or_else(PoisonError::into_inner);

            printable(self.console.suggest(line, pos, self.target, &**players))
        }
    }

    impl Completer for Completion {
        type Candidate = Pair;

        fn complete(
            &self,
            line: &str,
            pos: usize,
            _: &rustyline::Context<'_>,
        ) -> rustyline::Result<(usize, Vec<Pair>)> {
            let found = self.suggest(line, pos);
            let candidates = found
                .items
                .into_iter()
                .map(|item| Pair { display: item.label, replacement: item.insert });

            Ok((found.range.start, candidates.collect()))
        }
    }

    impl Hinter for Completion {
        type Hint = Shown;

        fn hint(&self, line: &str, pos: usize, _: &rustyline::Context<'_>) -> Option<Shown> {
            if pos < line.len() {
                return None;
            }

            hint(line, &self.suggest(line, pos))
        }
    }

    impl Highlighter for Completion {
        fn highlight_hint<'h>(&self, hint: &'h str) -> Cow<'h, str> {
            let Some(depth) = self.color else {
                return Cow::Borrowed(hint);
            };

            let muted = Reply::info(Text::new().muted(hint));

            Cow::Owned(ansi(&muted, depth).concat())
        }
    }

    impl Validator for Completion {}

    impl Helper for Completion {}

    /// Drops what a nickname's control characters would let rewrite the operator's screen.
    fn printable(mut found: Suggestions) -> Suggestions {
        found.items.retain(|item| {
            let mut text = item.label.chars().chain(item.insert.chars());

            !text.any(char::is_control)
        });

        found
    }

    /// The grey text after the cursor.
    #[derive(Debug, PartialEq, Eq)]
    enum Shown {
        /// The rest of a suggestion, which the Right arrow inserts.
        Rest(String),
        /// Shown only: the next argument's usage, or a rest the word's case doesn't match.
        Shape(String),
    }

    impl Hint for Shown {
        fn display(&self) -> &str {
            match self {
                Self::Rest(text) | Self::Shape(text) => text,
            }
        }

        fn completion(&self) -> Option<&str> {
            match self {
                Self::Rest(rest) => Some(rest),
                Self::Shape(_) => None,
            }
        }
    }

    /// The next argument's shape before a word is typed, then the rest of the first match.
    fn hint(line: &str, found: &Suggestions) -> Option<Shown> {
        let typed = line.get(found.range.clone())?;
        if typed.is_empty() {
            return found.hints.first().map(|shape| Shown::Shape(shape.clone()));
        }

        found.items.iter().find_map(|item| {
            let start = item.insert.get(..typed.len())?;
            let rest = item
                .insert
                .get(typed.len()..)
                .filter(|rest| !rest.is_empty())?;
            if start == typed {
                Some(Shown::Rest(rest.to_owned()))
            } else {
                // Suggestions ignore case; inserting after `GI` would leave `GIve`.
                start
                    .eq_ignore_ascii_case(typed)
                    .then(|| Shown::Shape(rest.to_owned()))
            }
        })
    }

    #[cfg(test)]
    mod tests {
        use std::ops::Range;

        use open_shen_commands::Suggestion;
        use open_shen_types::Uid;

        use super::*;

        /// rustyline's printer while a Tab waits for the next key.
        struct Stuck(std_mpsc::Receiver<()>);

        impl ExternalPrinter for Stuck {
            fn print(&mut self, _: String) -> rustyline::Result<()> {
                let _ = self.0.recv();

                Ok(())
            }
        }

        fn suggestions(range: Range<usize>, inserts: &[&str], hints: &[&str]) -> Suggestions {
            let item = |insert: &&str| Suggestion {
                insert: insert.to_string(),
                label: insert.to_string(),
            };

            Suggestions {
                range,
                items: inserts.iter().map(item).collect(),
                hints: hints.iter().map(|hint| hint.to_string()).collect(),
            }
        }

        #[test]
        fn the_prompt_shows_the_remembered_target() {
            assert_eq!(prompt(None), "> ");
            assert_eq!(
                prompt(Some(PlayerSpec::Uid(Uid(100_000_001)))),
                "@100000001 > "
            );
            assert_eq!(prompt(Some(PlayerSpec::World)), "@w > ");
        }

        #[test]
        fn a_started_word_is_hinted_with_the_rest_of_its_first_match() {
            let found = suggestions(0..2, &["gacha", "give"], &[]);

            assert_eq!(hint("gi", &found), Some(Shown::Rest("ve".to_owned())));
        }

        #[test]
        fn before_a_word_is_typed_the_hint_is_the_next_arguments_shape() {
            let found = suggestions(8..8, &["@s"], &["<count> (1 to 1,000,000)"]);

            assert_eq!(
                hint("give @s ", &found),
                Some(Shown::Shape("<count> (1 to 1,000,000)".to_owned()))
            );
        }

        #[test]
        fn a_finished_word_gets_no_hint() {
            let found = suggestions(0..4, &["give"], &[]);

            assert_eq!(hint("give", &found), None);
        }

        #[test]
        fn a_word_typed_in_another_case_is_hinted_but_gets_nothing_inserted() {
            let literal = suggestions(0..2, &["give"], &[]);
            let nickname = suggestions(5..8, &["Lumine"], &[]);

            assert_eq!(hint("GI", &literal), Some(Shown::Shape("ve".to_owned())));
            assert_eq!(
                hint("give lum", &nickname),
                Some(Shown::Shape("ine".to_owned()))
            );
        }

        #[test]
        fn a_suggestion_with_a_control_character_is_never_shown() {
            let found = suggestions(5..5, &["x\u{9b}2J", "Lumine", "Paimon\u{7f}"], &[]);

            let inserts: Vec<_> = printable(found)
                .items
                .into_iter()
                .map(|item| item.insert)
                .collect();

            assert_eq!(inserts, ["Lumine"]);
        }

        #[test]
        fn a_stuck_editor_turns_log_lines_away_instead_of_blocking_the_logger() {
            let (release, stuck) = std_mpsc::channel::<()>();
            let (mut print, _queued) = queue_lines(Stuck(stuck)).unwrap();

            let refused = (0..QUEUED_LOG_LINES + 2)
                .filter(|_| print("line\n".to_owned()).is_err())
                .count();
            drop(release);

            assert!(refused > 0);
        }

        #[test]
        fn lines_queued_behind_a_stuck_editor_are_left_for_stdout() {
            let (release, stuck) = std_mpsc::channel::<()>();
            let (mut print, queued) = queue_lines(Stuck(stuck)).unwrap();
            for line in ["first\n", "second\n", "third\n"] {
                print(line.to_owned()).unwrap();
            }
            drop(print);

            let left = unprinted(&queued);
            drop(release);

            assert!(left.ends_with(&["second\n".to_owned(), "third\n".to_owned()]));
        }

        #[test]
        fn color_follows_the_config_then_no_color_then_colorterm() {
            let truecolor = Some(OsStr::new("truecolor"));
            let empty = Some(OsStr::new(""));
            let set = Some(OsStr::new("1"));

            assert_eq!(
                color_depth(ConsoleColor::Auto, None, None),
                Some(ColorDepth::Indexed)
            );
            assert_eq!(
                color_depth(ConsoleColor::Auto, empty, truecolor),
                Some(ColorDepth::TrueColor)
            );
            assert_eq!(color_depth(ConsoleColor::Auto, set, truecolor), None);
            assert_eq!(color_depth(ConsoleColor::Never, None, truecolor), None);
        }

        #[test]
        fn the_editor_takes_only_a_foreground_terminal_on_both_ends_that_is_not_dumb() {
            for bits in 0..16_u8 {
                let terminal = Terminal {
                    stdin: bits & 1 != 0,
                    stdout: bits & 2 != 0,
                    dumb: bits & 4 != 0,
                    foreground: bits & 8 != 0,
                };

                assert_eq!(terminal.holds_editor(), bits == 0b1011, "{terminal:?}");
            }
        }

        #[test]
        fn only_the_rest_of_a_suggestion_is_inserted_by_the_right_arrow() {
            assert_eq!(Shown::Rest("ve".to_owned()).completion(), Some("ve"));
            assert_eq!(Shown::Shape("<count>".to_owned()).completion(), None);
        }
    }
}
