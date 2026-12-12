//! The run's summary, its short text table and the CSV files beside it.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;

use crate::swarm::plan::Scenario;
use crate::swarm::robot::{ClientReport, Outcome, Stage};
use crate::swarm::stats::{LoadMax, Percentiles, Sample, percentiles, suggest_load_max};

const CPU_SECONDS: &str = "open_shen_process_cpu_seconds";
const RESIDENT_BYTES: &str = "open_shen_process_resident_bytes";
const GATE_SESSIONS: &str = "open_shen_gate_sessions";
const GAME_PLAYERS: &str = "open_shen_game_players";
pub(crate) const TICK_OVERRUNS: &str = "open_shen_game_tick_overruns_total";
pub(crate) const TICK_P99: &str = "open_shen_game_tick_seconds{quantile=\"0.99\"}";
const ERRORS_LISTED: usize = 10;

/// One server's `/metrics` over the run.
#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct ServerTrack {
    pub url: String,
    pub process: Option<String>,
    pub scrapes: u32,
    pub failed_scrapes: u32,
    pub first_at_s: f64,
    pub last_at_s: f64,
    pub first: BTreeMap<String, f64>,
    pub last: BTreeMap<String, f64>,
    pub max: BTreeMap<String, f64>,
}

impl ServerTrack {
    pub fn record(&mut self, at_s: f64, totals: BTreeMap<String, f64>) {
        if self.scrapes == 0 {
            self.first = totals.clone();
            self.first_at_s = at_s;
        }
        for (key, &value) in &totals {
            let max = self.max.entry(key.clone()).or_insert(value);
            *max = max.max(value);
        }

        self.scrapes += 1;
        self.last_at_s = at_s;
        self.last = totals;
    }

    /// Cores busy on average between the first and last scrape.
    fn cpu_cores(&self) -> Option<f64> {
        let elapsed = self.last_at_s - self.first_at_s;
        let used = self.last.get(CPU_SECONDS)? - self.first.get(CPU_SECONDS)?;
        (elapsed > 0.0).then(|| used / elapsed)
    }

    fn is(&self, kind: &str) -> bool {
        matches!(self.process.as_deref(), Some(process) if process == kind || process == "all-in-one")
    }
}

#[derive(Debug, Default, Serialize)]
pub(crate) struct Outcomes {
    pub planned: usize,
    pub logged_in: usize,
    pub finished: usize,
    pub not_started: usize,
    pub failed: usize,
    pub kicked: usize,
}

#[derive(Debug, Default, Serialize)]
pub(crate) struct LoginMs {
    pub total: Option<Percentiles>,
    pub sdk: Option<Percentiles>,
    pub dispatch: Option<Percentiles>,
    pub enter: Option<Percentiles>,
}

#[derive(Debug, Default, Serialize)]
pub(crate) struct Packets {
    pub sent: u64,
    pub received: u64,
    pub sent_per_s: f64,
    pub received_per_s: f64,
    /// Over the time robots spent in the world, so ramp and login don't dilute it.
    pub per_robot_sent_per_s: f64,
    pub per_robot_received_per_s: f64,
}

#[derive(Debug, Serialize)]
pub(crate) struct ErrorCount {
    pub stage: Stage,
    pub error: String,
    pub count: usize,
}

#[derive(Debug, Serialize)]
pub(crate) struct ServerSummary {
    pub url: String,
    pub process: Option<String>,
    pub cpu_cores: Option<f64>,
    pub resident_max_mib: Option<f64>,
    pub track: ServerTrack,
}

/// What the swarm was asked to do, echoed into the summary.
#[derive(Debug, Serialize)]
pub(crate) struct RunConfig {
    pub started_at: String,
    pub shard: String,
    pub clients: u32,
    pub mix: String,
    pub ramp: String,
    pub duration_s: f64,
    pub wall_s: f64,
}

#[derive(Debug, Serialize)]
pub(crate) struct Summary {
    pub run: RunConfig,
    pub outcomes: Outcomes,
    pub scenarios: BTreeMap<Scenario, usize>,
    pub login_ms: LoginMs,
    pub rtt_ms: Option<Percentiles>,
    pub packets: Packets,
    pub coop_joined: usize,
    pub fight_hits: u64,
    pub errors: Vec<ErrorCount>,
    pub servers: Vec<ServerSummary>,
    pub load_max: Option<LoadMax>,
    pub timeline: Vec<Sample>,
}

pub(crate) fn summarize(
    run: RunConfig,
    reports: &[ClientReport],
    servers: Vec<ServerTrack>,
    timeline: Vec<Sample>,
) -> Summary {
    let mut outcomes = Outcomes { planned: reports.len(), ..Outcomes::default() };
    let mut scenarios = BTreeMap::new();
    let mut errors: BTreeMap<(Stage, String), usize> = BTreeMap::new();
    let (mut total, mut sdk, mut dispatch, mut enter) = (vec![], vec![], vec![], vec![]);
    let mut rtt = Vec::new();
    let mut packets = Packets::default();
    let mut online_s = 0.0;
    let mut coop_joined = 0;
    let mut fight_hits = 0;

    for report in reports {
        *scenarios.entry(report.scenario).or_insert(0) += 1;
        match &report.outcome {
            Outcome::Finished => outcomes.finished += 1,
            Outcome::NotStarted => outcomes.not_started += 1,
            Outcome::Failed { stage, error } => {
                outcomes.failed += 1;
                *errors.entry((*stage, error.clone())).or_insert(0) += 1;
            }
            Outcome::Kicked { stage, reason } => {
                outcomes.kicked += 1;
                *errors.entry((*stage, reason.clone())).or_insert(0) += 1;
            }
        }

        if let Some(login) = report.login {
            outcomes.logged_in += 1;
            total.push(login.total_us());
            sdk.push(login.sdk_us);
            dispatch.push(login.dispatch_us);
            enter.push(login.enter_us);
        }

        rtt.extend_from_slice(&report.rtt_us);
        packets.sent += report.sent;
        packets.received += report.received;
        online_s += report.online_s;
        coop_joined += usize::from(report.joined && report.scenario == Scenario::Coop4);
        fight_hits += report.hits;
    }

    if run.wall_s > 0.0 {
        packets.sent_per_s = packets.sent as f64 / run.wall_s;
        packets.received_per_s = packets.received as f64 / run.wall_s;
    }
    if online_s > 0.0 {
        packets.per_robot_sent_per_s = packets.sent as f64 / online_s;
        packets.per_robot_received_per_s = packets.received as f64 / online_s;
    }

    let mut errors: Vec<ErrorCount> = errors
        .into_iter()
        .map(|((stage, error), count)| ErrorCount { stage, error, count })
        .collect();
    errors.sort_by_key(|error| std::cmp::Reverse(error.count));
    errors.truncate(ERRORS_LISTED);

    let games = servers.iter().filter(|server| server.is("game")).count() as u64;
    let gates = servers.iter().filter(|server| server.is("gate")).count() as u64;
    let load_max = suggest_load_max(&timeline, games, gates);

    let servers = servers
        .into_iter()
        .map(|track| ServerSummary {
            url: track.url.clone(),
            process: track.process.clone(),
            cpu_cores: track.cpu_cores(),
            resident_max_mib: track.max.get(RESIDENT_BYTES).map(|bytes| bytes / 1048576.0),
            track,
        })
        .collect();

    Summary {
        run,
        outcomes,
        scenarios,
        login_ms: LoginMs {
            total: percentiles(&mut total),
            sdk: percentiles(&mut sdk),
            dispatch: percentiles(&mut dispatch),
            enter: percentiles(&mut enter),
        },
        rtt_ms: percentiles(&mut rtt),
        packets,
        coop_joined,
        fight_hits,
        errors,
        servers,
        load_max,
        timeline,
    }
}

/// The short table a run prints and the phase docs quote.
pub(crate) fn text(summary: &Summary) -> String {
    let mut out = String::new();
    let run = &summary.run;
    let outcomes = &summary.outcomes;

    let _ = writeln!(
        out,
        "swarm {} shard {}: {} robots, mix {}, ramp {}, {:.0} s",
        run.started_at, run.shard, run.clients, run.mix, run.ramp, run.duration_s
    );
    let _ = writeln!(
        out,
        "robots      {} planned, {} logged in, {} finished, {} failed, {} kicked, {} not started",
        outcomes.planned,
        outcomes.logged_in,
        outcomes.finished,
        outcomes.failed,
        outcomes.kicked,
        outcomes.not_started
    );

    let login = &summary.login_ms;
    let _ = writeln!(out, "login ms    {}", spread(login.total));
    let _ = writeln!(out, "  sdk       {}", spread(login.sdk));
    let _ = writeln!(out, "  dispatch  {}", spread(login.dispatch));
    let _ = writeln!(out, "  enter     {}", spread(login.enter));
    let _ = writeln!(out, "rtt ms      {}", spread(summary.rtt_ms));

    let packets = &summary.packets;
    let _ = writeln!(
        out,
        "packets/s   sent {:.1}, received {:.1}; per robot in world {:.2} / {:.2}",
        packets.sent_per_s,
        packets.received_per_s,
        packets.per_robot_sent_per_s,
        packets.per_robot_received_per_s
    );

    let fight = summary
        .scenarios
        .get(&Scenario::Fight)
        .copied()
        .unwrap_or(0);
    if fight > 0 {
        let _ = writeln!(
            out,
            "fight       {fight} robots, {} hits sent",
            summary.fight_hits
        );
    }

    let coop = summary
        .scenarios
        .get(&Scenario::Coop4)
        .copied()
        .unwrap_or(0);
    if coop > 0 {
        let _ = writeln!(
            out,
            "coop4       {coop} robots, {} joined",
            summary.coop_joined
        );
    }

    for error in &summary.errors {
        let _ = writeln!(
            out,
            "error       {}x {:?}: {}",
            error.count, error.stage, error.error
        );
    }

    for server in &summary.servers {
        let _ = writeln!(out, "{}", server_line(server));
    }

    match summary.load_max {
        Some(load) => {
            let _ = writeln!(
                out,
                "Load.max    game {}, gate {} ({:?}, {} online while healthy)",
                load.game, load.gate, load.bound, load.healthy_online
            );
        }
        None => {
            let _ = writeln!(
                out,
                "Load.max    no suggestion (no game and gate metrics, or no healthy sample)"
            );
        }
    }

    out
}

fn spread(found: Option<Percentiles>) -> String {
    let Some(found) = found else {
        return "no samples".to_owned();
    };
    format!(
        "p50 {:.1}  p90 {:.1}  p99 {:.1}  max {:.1}  (n {})",
        found.p50, found.p90, found.p99, found.max, found.count
    )
}

fn server_line(server: &ServerSummary) -> String {
    let track = &server.track;
    let mut line = format!(
        "server      {} ({})",
        server.url,
        server.process.as_deref().unwrap_or("unknown")
    );

    if let Some(cores) = server.cpu_cores {
        let _ = write!(line, ", cpu {cores:.2} cores");
    }
    if let Some(mib) = server.resident_max_mib {
        let _ = write!(line, ", rss max {mib:.0} MiB");
    }
    if let Some(sessions) = track.max.get(GATE_SESSIONS) {
        let _ = write!(line, ", gate sessions max {sessions}");
    }
    if let Some(players) = track.max.get(GAME_PLAYERS) {
        let _ = write!(line, ", players max {players}");
    }
    if let Some(p99) = track.max.get(TICK_P99) {
        let _ = write!(line, ", tick p99 max {:.1} ms", p99 * 1000.0);
    }
    if let (Some(first), Some(last)) = (
        track.first.get(TICK_OVERRUNS),
        track.last.get(TICK_OVERRUNS),
    ) {
        let _ = write!(line, ", tick overruns {}", last - first);
    }
    if track.failed_scrapes > 0 {
        let _ = write!(line, ", {} scrapes failed", track.failed_scrapes);
    }

    line
}

pub(crate) fn clients_csv(reports: &[ClientReport]) -> String {
    let mut out = String::from(
        "index,scenario,outcome,stage,login_ms,rtt_p50_ms,sent,received,online_s,joined\n",
    );

    for report in reports {
        let (outcome, stage) = match &report.outcome {
            Outcome::Finished => ("finished", String::new()),
            Outcome::NotStarted => ("not_started", String::new()),
            Outcome::Failed { stage, .. } => ("failed", format!("{stage:?}")),
            Outcome::Kicked { stage, .. } => ("kicked", format!("{stage:?}")),
        };
        let login = report
            .login
            .map(|login| format!("{:.1}", f64::from(login.total_us()) / 1000.0))
            .unwrap_or_default();
        let rtt = percentiles(&mut report.rtt_us.clone())
            .map(|found| format!("{:.1}", found.p50))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "{},{},{outcome},{stage},{login},{rtt},{},{},{:.1},{}",
            report.index,
            report.scenario.label(),
            report.sent,
            report.received,
            report.online_s,
            report.joined
        );
    }

    out
}

pub(crate) fn timeline_csv(timeline: &[Sample]) -> String {
    let mut out = String::from("at_s,online,failed,sent,received,tick_overruns,tick_p99_ms\n");
    let optional = |value: Option<f64>| value.map(|value| value.to_string()).unwrap_or_default();

    for sample in timeline {
        let _ = writeln!(
            out,
            "{:.1},{},{},{},{},{},{}",
            sample.at_s,
            sample.online,
            sample.failed,
            sample.sent,
            sample.received,
            optional(sample.tick_overruns),
            optional(sample.tick_p99_s.map(|p99| p99 * 1000.0))
        );
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::swarm::robot::LoginTimes;

    fn report(
        index: u32,
        scenario: Scenario,
        outcome: Outcome,
        login_ms: Option<u32>,
    ) -> ClientReport {
        ClientReport {
            index,
            scenario,
            outcome,
            login: login_ms.map(|ms| LoginTimes {
                sdk_us: ms * 500,
                dispatch_us: 0,
                enter_us: ms * 500,
            }),
            rtt_us: vec![20_000, 40_000],
            sent: 100,
            received: 300,
            online_s: 10.0,
            hits: 0,
            joined: scenario == Scenario::Coop4,
        }
    }

    fn run() -> RunConfig {
        RunConfig {
            started_at: "now".into(),
            shard: "1/1".into(),
            clients: 3,
            mix: "idle=1".into(),
            ramp: "1/s".into(),
            duration_s: 20.0,
            wall_s: 20.0,
        }
    }

    #[test]
    fn the_summary_counts_outcomes_groups_errors_and_rates_packets() {
        let failed = Outcome::Failed { stage: Stage::Sdk, error: "refused".into() };
        let reports = [
            report(0, Scenario::Idle, Outcome::Finished, Some(800)),
            report(1, Scenario::Coop4, Outcome::Finished, Some(1200)),
            report(2, Scenario::Walk, failed.clone(), None),
            report(3, Scenario::Walk, failed, None),
        ];
        let summary = summarize(run(), &reports, Vec::new(), Vec::new());

        assert_eq!((summary.outcomes.finished, summary.outcomes.failed), (2, 2));
        assert_eq!(summary.outcomes.logged_in, 2);
        assert_eq!(summary.login_ms.total.unwrap().max, 1200.0);
        assert_eq!(summary.login_ms.sdk.unwrap().min, 400.0);
        assert_eq!(summary.rtt_ms.unwrap().count, 8);
        assert_eq!(summary.errors.len(), 1);
        assert_eq!(summary.errors[0].count, 2);
        assert_eq!(summary.packets.sent_per_s, 20.0);
        assert_eq!(summary.packets.per_robot_received_per_s, 30.0);
        assert_eq!(summary.coop_joined, 1);
        assert!(text(&summary).contains("2 failed"));
    }

    #[test]
    fn a_server_track_keeps_first_last_and_peak_and_rates_cpu() {
        let mut track = ServerTrack {
            process: Some("all-in-one".into()),
            ..ServerTrack::default()
        };
        let totals = |cpu: f64, sessions: f64| {
            BTreeMap::from([
                (CPU_SECONDS.to_owned(), cpu),
                (GATE_SESSIONS.to_owned(), sessions),
            ])
        };
        track.record(0.0, totals(10.0, 5.0));
        track.record(10.0, totals(15.0, 20.0));
        track.record(20.0, totals(20.0, 8.0));

        assert_eq!(track.cpu_cores(), Some(0.5));
        assert_eq!(track.max[GATE_SESSIONS], 20.0);
        assert_eq!(track.last[GATE_SESSIONS], 8.0);
        assert!(track.is("game") && track.is("gate"));
    }
}
