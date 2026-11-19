//! The stdin frontend: one operator line at a time, replies printed to stdout.

use std::io::IsTerminal;

use open_shen_transport::Broker;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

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
    let reader = (config.game.console.stdin && !backgrounded())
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

/// A background job reading its terminal gets SIGTTIN, which stops the whole server.
fn backgrounded() -> bool {
    if !std::io::stdin().is_terminal() {
        return false;
    }
    let Ok(stat) = std::fs::read_to_string("/proc/self/stat") else {
        return false;
    };

    let background = in_background(&stat).unwrap_or(false);
    if background {
        info!("stdin console off: the server runs in its terminal's background");
    }
    background
}

/// From `/proc/self/stat`: the process group is not its terminal's foreground group (`tpgid`).
fn in_background(stat: &str) -> Option<bool> {
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let (pgrp, tpgid) = (*fields.get(2)?, *fields.get(5)?);

    Some(tpgid != "-1" && pgrp != tpgid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_group_other_than_the_terminals_foreground_one_is_in_the_background() {
        let stat =
            |pgrp, tpgid| format!("4242 (open shen) S 1 {pgrp} 4000 34816 {tpgid} 4194560 0");
        assert_eq!(in_background(&stat(4242, 4242)), Some(false));
        assert_eq!(in_background(&stat(4242, 4300)), Some(true));
        assert_eq!(in_background(&stat(4242, -1)), Some(false));
        assert_eq!(
            in_background("4242 (a) b) S 1 4242 4000 34816 4300 0"),
            Some(true)
        );
        assert_eq!(in_background("4242 (open"), None);
    }
}
