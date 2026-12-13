use std::time::Duration;

use metrics::{counter, gauge, histogram};
use open_shen_transport::proto::{CommitOutcome, KickOutcome, LoginOutcome};
use open_shen_transport::{ServerState, ServiceKind};

use crate::store::online::PlayerState;
use crate::store::{DownReason, Mode, NodeStore};

pub(crate) fn login(outcome: LoginOutcome) {
    let outcome = match outcome {
        LoginOutcome::GRANTED => "granted",
        LoginOutcome::NODE_RECOVERING => "node_recovering",
        LoginOutcome::NO_GAME_SERVER => "no_game_server",
        LoginOutcome::TARGET_OFFLINE => "target_offline",
        LoginOutcome::STILL_ONLINE_ELSEWHERE => "still_online_elsewhere",
        LoginOutcome::HELD => "held",
        _ => "none",
    };
    counter!("open_shen_node_logins_total", "outcome" => outcome).increment(1);
}

pub(crate) fn commit(outcome: CommitOutcome) {
    let outcome = match outcome {
        CommitOutcome::COMMITTED => "committed",
        CommitOutcome::SUPERSEDED => "superseded",
        CommitOutcome::NOT_PENDING => "not_pending",
        _ => "none",
    };
    counter!("open_shen_node_commits_total", "outcome" => outcome).increment(1);
}

pub(crate) fn kick(outcome: KickOutcome) {
    let outcome = match outcome {
        KickOutcome::KICKED => "kicked",
        _ => "not_online",
    };
    counter!("open_shen_node_kicks_total", "outcome" => outcome).increment(1);
}

/// One message's handling; node runs them one at a time, so this caps its rate.
pub(crate) fn handled(elapsed: Duration) {
    histogram!("open_shen_node_message_seconds").record(elapsed.as_secs_f64());
}

pub(crate) fn server_down(reason: DownReason) {
    counter!("open_shen_node_server_down_total", "reason" => reason.label()).increment(1);
}

/// Every gauge, zeros included, so a label set that empties reads 0 rather than its last value.
///
/// `recovering` is whether any partition still refuses logins after opening empty.
pub(crate) fn gauges(store: &NodeStore, recovering: bool) {
    let mut players = [0_u32; 3];
    for entry in store.players.values() {
        let index = match entry.state {
            PlayerState::Pending => 0,
            PlayerState::Online => 1,
            PlayerState::SaveWait => 2,
        };
        players[index] += 1;
    }

    for (state, count) in ["pending", "online", "save_wait"].into_iter().zip(players) {
        gauge!("open_shen_node_players", "state" => state).set(f64::from(count));
    }

    gauge!("open_shen_node_homes").set(store.homes.len() as f64);
    for kind in ServiceKind::ALL {
        for (state, label) in [
            (ServerState::Live, "live"),
            (ServerState::Draining, "draining"),
        ] {
            let count = store
                .list(Some(kind))
                .iter()
                .filter(|record| record.state == state)
                .count();
            gauge!("open_shen_node_servers", "kind" => kind.label(), "state" => label)
                .set(count as f64);
        }
    }

    gauge!("open_shen_node_commands").set(distinct_commands(store) as f64);
    let recovering = recovering || matches!(store.mode(), Mode::Recovering { .. });
    gauge!("open_shen_node_recovering").set(f64::from(u8::from(recovering)));
}

/// Counted here rather than through `NodeStore::commands`, which warns on conflicts.
fn distinct_commands(store: &NodeStore) -> usize {
    let names = store.servers.games().flat_map(|game| &game.commands);
    names
        .map(|info| info.name.as_str())
        .collect::<std::collections::HashSet<_>>()
        .len()
}
