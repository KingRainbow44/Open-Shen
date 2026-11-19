//! The stdin frontend: one operator line at a time, replies printed to stdout.

use open_shen_transport::Broker;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use super::{ConsoleHandle, TargetChange};
use crate::{GameConfig, GameError, GameServer};

/// Reads lines until EOF or `shutdown`; the remembered target lives for the process.
pub async fn run_stdin(handle: ConsoleHandle, shutdown: CancellationToken) {
    let mut lines = read_lines();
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
            TargetChange::Set(uid) => target = Some(uid),
            TargetChange::Clear => target = None,
        }
        for reply in executed.lines {
            println!("{reply}");
        }
    }
}

/// A plain thread: tokio's stdin read can't be cancelled and would stall runtime shutdown.
fn read_lines() -> mpsc::Receiver<String> {
    let (lines, received) = mpsc::channel(1);
    let reader = std::thread::Builder::new()
        .name("console-stdin".to_owned())
        .spawn(move || {
            for line in std::io::stdin().lines() {
                let Ok(line) = line else { break };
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
    let reader = config
        .game
        .console
        .stdin
        .then(|| tokio::spawn(run_stdin(game.console(), stop.clone())));

    let served = game.run(config, broker, shutdown).await;
    stop.cancel();
    if let Some(reader) = reader
        && let Err(error) = reader.await
    {
        warn!("stdin console task failed: {error}");
    }

    served
}
