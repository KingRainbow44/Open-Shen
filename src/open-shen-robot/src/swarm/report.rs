//! The run's summary, its short text table and the CSV files beside it.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::swarm::pings::PingCounts;
use crate::swarm::plan::Scenario;
use crate::swarm::robot::{ClientReport, Outcome, Stage};
use crate::swarm::stats::{
    Histogram, LoadMax, Percentiles, SWARM_LAG_LIMIT_MS, Sample, Verdict, suggest_load_max,
};

/// The keys `prom::totals` gives the metrics the swarm reads.
pub(crate) mod keys {
    pub const CPU_MILLIS: &str = "open_shen_process_cpu_milliseconds_total";
    pub const RESIDENT_BYTES: &str = "open_shen_process_resident_bytes";
    pub const GATE_SESSIONS: &str = "open_shen_gate_sessions";
    pub const GAME_ONLINE: &str = "open_shen_game_players{state=\"online\"}";
    pub const TICK_OVERRUNS: &str = "open_shen_game_tick_overruns_total";
    pub const TICK_P99: &str = "open_shen_game_tick_seconds{quantile=\"0.99\"}";
    pub const TICK_LATE_P99: &str = "open_shen_game_tick_lateness_seconds{quantile=\"0.99\"}";
    pub const TICK_PERIOD: &str = "open_shen_game_tick_period_seconds";
    pub const GATE_BUSY: &str = "open_shen_gate_udp_busy_ratio";
    pub const ROUTER_QUEUE: &str = "open_shen_gate_router_queue_depth";
    pub const ROUTER_QUEUE_DEEPEST: &str = "open_shen_gate_router_queue_depth{max}";
    pub const RETRANSMITS: &str = "open_shen_gate_kcp_retransmits_total";
    pub const NODE_P99: &str = "open_shen_node_message_seconds{quantile=\"0.99\"}";
    pub const MULTI_P99: &str = "open_shen_multi_request_seconds{quantile=\"0.99\"}";
}

const ERRORS_LISTED: usize = 10;

/// One server's `/metrics` over the run.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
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
        (elapsed > 0.0).then_some(self.grew(keys::CPU_MILLIS)? / 1000.0 / elapsed)
    }

    /// How much a counter grew between the first and last scrape.
    fn grew(&self, key: &str) -> Option<f64> {
        Some(self.last.get(key)? - self.first.get(key)?)
    }

    pub fn is(&self, kind: &str) -> bool {
        matches!(self.process.as_deref(), Some(process) if process == kind || process == "all-in-one")
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Outcomes {
    pub planned: u64,
    pub logged_in: u64,
    pub finished: u64,
    pub not_started: u64,
    pub failed: u64,
    pub swarm_failed: u64,
    pub kicked: u64,
    pub aborted: u64,
}

impl Outcomes {
    fn add(&mut self, other: &Self) {
        self.planned += other.planned;
        self.logged_in += other.logged_in;
        self.finished += other.finished;
        self.not_started += other.not_started;
        self.failed += other.failed;
        self.swarm_failed += other.swarm_failed;
        self.kicked += other.kicked;
        self.aborted += other.aborted;
    }
}

/// Microsecond histograms; these, not percentiles, are what shards merge.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Histograms {
    pub login: Histogram,
    pub login_sdk: Histogram,
    pub login_dispatch: Histogram,
    pub login_enter: Histogram,
    pub rtt: Histogram,
    pub swarm_lag: Histogram,
}

impl Histograms {
    fn merge(&mut self, other: &Self) {
        self.login.merge(&other.login);
        self.login_sdk.merge(&other.login_sdk);
        self.login_dispatch.merge(&other.login_dispatch);
        self.login_enter.merge(&other.login_enter);
        self.rtt.merge(&other.rtt);
        self.swarm_lag.merge(&other.swarm_lag);
    }
}

/// Raw totals; rates are worked out when printed.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Totals {
    pub sent: u64,
    pub received: u64,
    /// Seconds robots spent in the world, summed.
    pub online_s: f64,
    pub handshake_retries: u64,
    pub coop_joined: u64,
    pub fight_hits: u64,
}

impl Totals {
    fn add(&mut self, other: &Self) {
        self.sent += other.sent;
        self.received += other.received;
        self.online_s += other.online_s;
        self.handshake_retries += other.handshake_retries;
        self.coop_joined += other.coop_joined;
        self.fight_hits += other.fight_hits;
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ErrorCount {
    pub stage: Stage,
    pub error: String,
    pub count: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ServerSummary {
    pub url: String,
    pub process: Option<String>,
    pub cpu_cores: Option<f64>,
    pub resident_max_mib: Option<f64>,
    pub track: ServerTrack,
}

/// What the swarm was asked to do, echoed into the summary.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RunConfig {
    pub started_at: String,
    pub shard: String,
    pub clients: u32,
    pub mix: String,
    pub ramp: String,
    pub duration_s: f64,
    pub sample_every_s: f64,
    pub wall_s: f64,
    pub swarm_cpu_s: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Summary {
    pub run: RunConfig,
    pub outcomes: Outcomes,
    pub scenarios: BTreeMap<String, u64>,
    pub histograms: Histograms,
    pub pings: PingCounts,
    pub totals: Totals,
    pub errors: Vec<ErrorCount>,
    pub servers: Vec<ServerSummary>,
    pub load_max: Option<LoadMax>,
    pub timeline: Vec<Sample>,
    /// Worked out from `histograms`, for reading; ignored when shards merge.
    #[serde(default, skip_deserializing)]
    pub percentiles_ms: BTreeMap<String, Percentiles>,
}

impl Summary {
    /// Recomputes what is derived from the rest: the percentiles and `Load.max`.
    pub fn derive(&mut self) {
        let histograms = &self.histograms;
        let named = [
            ("login", &histograms.login),
            ("login_sdk", &histograms.login_sdk),
            ("login_dispatch", &histograms.login_dispatch),
            ("login_enter", &histograms.login_enter),
            ("rtt", &histograms.rtt),
            ("swarm_lag", &histograms.swarm_lag),
        ];
        self.percentiles_ms = named
            .into_iter()
            .filter_map(|(name, histogram)| Some((name.to_owned(), histogram.percentiles()?)))
            .collect();

        let count = |kind: &str| {
            let servers = self.servers.iter().filter(|server| server.track.is(kind));
            servers.count() as u64
        };
        self.load_max = suggest_load_max(&self.timeline, count("game"), count("gate"));
    }

    pub fn merge(&mut self, other: Self) {
        self.outcomes.add(&other.outcomes);
        for (scenario, count) in other.scenarios {
            *self.scenarios.entry(scenario).or_insert(0) += count;
        }
        self.histograms.merge(&other.histograms);
        self.pings.add(&other.pings);
        self.totals.add(&other.totals);
        self.errors.extend(other.errors);
        self.errors = group_errors(
            std::mem::take(&mut self.errors)
                .into_iter()
                .map(|error| ((error.stage, error.error), error.count)),
        );
    }
}

pub(crate) fn summarize(
    run: RunConfig,
    reports: &[ClientReport],
    servers: Vec<ServerTrack>,
    timeline: Vec<Sample>,
    swarm_lag: Histogram,
) -> Summary {
    let mut outcomes = Outcomes {
        planned: reports.len() as u64,
        ..Outcomes::default()
    };
    let mut scenarios = BTreeMap::new();
    let mut errors = Vec::new();
    let mut histograms = Histograms { swarm_lag, ..Histograms::default() };
    let mut pings = PingCounts::default();
    let mut totals = Totals::default();

    for report in reports {
        *scenarios
            .entry(report.scenario.label().to_owned())
            .or_insert(0) += 1;
        match &report.outcome {
            Outcome::Finished => outcomes.finished += 1,
            Outcome::NotStarted => outcomes.not_started += 1,
            Outcome::Aborted => outcomes.aborted += 1,
            Outcome::Failed { stage, error } => {
                outcomes.failed += 1;
                errors.push(((*stage, error.clone()), 1));
            }
            Outcome::SwarmFailed { stage, error } => {
                outcomes.swarm_failed += 1;
                errors.push(((*stage, format!("swarm: {error}")), 1));
            }
            Outcome::Kicked { stage, reason } => {
                outcomes.kicked += 1;
                errors.push(((*stage, reason.clone()), 1));
            }
        }

        if let Some(login) = report.login {
            outcomes.logged_in += 1;
            histograms.login.record(u64::from(login.total_us()));
            histograms.login_sdk.record(u64::from(login.sdk_us));
            histograms
                .login_dispatch
                .record(u64::from(login.dispatch_us));
            histograms.login_enter.record(u64::from(login.enter_us));
        }

        histograms.rtt.merge(&report.rtt);
        pings.add(&report.pings);
        totals.sent += report.sent;
        totals.received += report.received;
        totals.online_s += report.online_s;
        totals.handshake_retries += u64::from(report.handshake_retries);
        totals.coop_joined += u64::from(report.joined && report.scenario == Scenario::Coop4);
        totals.fight_hits += report.hits;
    }

    let servers = servers
        .into_iter()
        .map(|track| ServerSummary {
            url: track.url.clone(),
            process: track.process.clone(),
            cpu_cores: track.cpu_cores(),
            resident_max_mib: track
                .max
                .get(keys::RESIDENT_BYTES)
                .map(|bytes| bytes / 1048576.0),
            track,
        })
        .collect();

    let mut summary = Summary {
        run,
        outcomes,
        scenarios,
        histograms,
        pings,
        totals,
        errors: group_errors(errors),
        servers,
        load_max: None,
        timeline,
        percentiles_ms: BTreeMap::new(),
    };
    summary.derive();

    summary
}

/// Counts summed per stage and message, the most frequent first.
fn group_errors(errors: impl IntoIterator<Item = ((Stage, String), u64)>) -> Vec<ErrorCount> {
    let mut grouped: BTreeMap<(Stage, String), u64> = BTreeMap::new();
    for (key, count) in errors {
        *grouped.entry(key).or_insert(0) += count;
    }

    let mut errors: Vec<ErrorCount> = grouped
        .into_iter()
        .map(|((stage, error), count)| ErrorCount { stage, error, count })
        .collect();
    errors.sort_by_key(|error| std::cmp::Reverse(error.count));
    errors.truncate(ERRORS_LISTED);

    errors
}

/// The short table a run prints and the phase docs quote.
pub(crate) fn text(summary: &Summary) -> String {
    let mut out = String::new();
    let run = &summary.run;
    let outcomes = &summary.outcomes;
    let totals = &summary.totals;
    let ms = |name: &str| spread(summary.percentiles_ms.get(name));

    let _ = writeln!(
        out,
        "swarm {} shard {}: {} robots, mix {}, ramp {}, {:.0} s",
        run.started_at, run.shard, run.clients, run.mix, run.ramp, run.duration_s
    );
    let _ = writeln!(
        out,
        "robots      {} planned, {} logged in, {} finished, {} failed, {} kicked, {} aborted, \
         {} swarm-side failures, {} not started",
        outcomes.planned,
        outcomes.logged_in,
        outcomes.finished,
        outcomes.failed,
        outcomes.kicked,
        outcomes.aborted,
        outcomes.swarm_failed,
        outcomes.not_started
    );
    let _ = writeln!(out, "login ms    {}", ms("login"));
    let _ = writeln!(out, "  sdk       {}", ms("login_sdk"));
    let _ = writeln!(out, "  dispatch  {}", ms("login_dispatch"));
    let _ = writeln!(out, "  enter     {}", ms("login_enter"));
    let _ = writeln!(out, "rtt ms      {}", ms("rtt"));

    let pings = &summary.pings;
    let loss = pings.lost as f64 * 100.0 / pings.sent.max(1) as f64;
    let _ = writeln!(
        out,
        "pings       {} sent, {} answered, {} late, {} lost ({loss:.2} %); {} handshake retries",
        pings.sent, pings.answered, pings.late, pings.lost, totals.handshake_retries
    );

    let wall_s = run.wall_s.max(f64::EPSILON);
    let online_s = totals.online_s.max(f64::EPSILON);
    let _ = writeln!(
        out,
        "packets/s   sent {:.1}, received {:.1}; per robot in world {:.2} / {:.2}",
        totals.sent as f64 / wall_s,
        totals.received as f64 / wall_s,
        totals.sent as f64 / online_s,
        totals.received as f64 / online_s
    );

    let lag = summary.histograms.swarm_lag.percentiles();
    let lagged = lag.is_some_and(|lag| lag.p99 > SWARM_LAG_LIMIT_MS);
    let _ = writeln!(
        out,
        "swarm       cpu {:.2} cores, {:.3} ms CPU per robot-second; lag ms {}{}",
        run.swarm_cpu_s / wall_s,
        run.swarm_cpu_s * 1000.0 / online_s,
        spread(lag.as_ref()),
        if lagged {
            " (lagged: latencies include swarm delay)"
        } else {
            ""
        }
    );

    let scenario = |name: &str| summary.scenarios.get(name).copied().unwrap_or(0);
    if scenario("fight") > 0 {
        let _ = writeln!(
            out,
            "fight       {} robots, {} hits sent",
            scenario("fight"),
            totals.fight_hits
        );
    }
    if scenario("coop4") > 0 {
        let _ = writeln!(
            out,
            "coop4       {} robots, {} joined",
            scenario("coop4"),
            totals.coop_joined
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

    let _ = writeln!(out, "{}", load_line(summary.load_max.as_ref()));

    out
}

fn load_line(load: Option<&LoadMax>) -> String {
    let Some(load) = load else {
        return "Load.max    no judgement (no game or gate metrics, or too few samples)".to_owned();
    };

    let counted = if load.region_wide {
        ""
    } else {
        " (robots of this shard: no server player count)"
    };
    let per = |value: Option<u64>| value.map_or_else(|| "-".to_owned(), |value| value.to_string());
    match &load.verdict {
        Verdict::Degraded { reason } => format!(
            "Load.max    game {}, gate {} (healthy up to {} online{counted}, then {reason})",
            per(load.game),
            per(load.gate),
            load.healthy_online
        ),
        Verdict::NotReached => format!(
            "Load.max    not reached: healthy up to {} online{counted}; run more robots",
            load.healthy_online
        ),
        Verdict::BaselineAboveBudget { late_ms } => format!(
            "Load.max    no judgement: baseline already above budget (idle tick lateness {late_ms:.0} ms)"
        ),
        Verdict::SwarmLimited { lag_ms } => format!(
            "Load.max    not reached: the swarm lagged {lag_ms:.0} ms past {} online{counted}",
            load.healthy_online
        ),
    }
}

fn spread(found: Option<&Percentiles>) -> String {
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
    let peaks = [
        (keys::GATE_SESSIONS, "gate sessions max", 1.0, ""),
        (keys::GAME_ONLINE, "players max", 1.0, ""),
        (keys::TICK_P99, "tick p99 max", 1000.0, " ms"),
        (keys::TICK_LATE_P99, "tick lateness p99 max", 1000.0, " ms"),
        (keys::GATE_BUSY, "udp busy max", 100.0, " %"),
        (keys::ROUTER_QUEUE_DEEPEST, "router queue max", 1.0, ""),
        (keys::ROUTER_QUEUE, "router queues total max", 1.0, ""),
        (keys::NODE_P99, "node message p99 max", 1000.0, " ms"),
        (keys::MULTI_P99, "multi request p99 max", 1000.0, " ms"),
    ];
    for (key, label, scale, unit) in peaks {
        if let Some(value) = track.max.get(key) {
            let _ = write!(line, ", {label} {:.1}{unit}", value * scale);
        }
    }
    for (key, label) in [
        (keys::TICK_OVERRUNS, "tick overruns"),
        (keys::RETRANSMITS, "retransmits"),
    ] {
        if let Some(grew) = track.grew(key) {
            let _ = write!(line, ", {label} {grew}");
        }
    }
    if track.failed_scrapes > 0 {
        let _ = write!(line, ", {} scrapes failed", track.failed_scrapes);
    }

    line
}

pub(crate) fn clients_csv(reports: &[ClientReport]) -> String {
    let mut out = String::from(
        "index,scenario,outcome,stage,login_ms,rtt_p50_ms,pings_sent,pings_lost,\
         handshake_retries,sent,received,online_s,joined\n",
    );

    for report in reports {
        let (outcome, stage) = match &report.outcome {
            Outcome::Finished => ("finished", String::new()),
            Outcome::NotStarted => ("not_started", String::new()),
            Outcome::Aborted => ("aborted", String::new()),
            Outcome::Failed { stage, .. } => ("failed", format!("{stage:?}")),
            Outcome::SwarmFailed { stage, .. } => ("swarm_failed", format!("{stage:?}")),
            Outcome::Kicked { stage, .. } => ("kicked", format!("{stage:?}")),
        };
        let login = report
            .login
            .map(|login| format!("{:.1}", f64::from(login.total_us()) / 1000.0))
            .unwrap_or_default();
        let rtt = report
            .rtt
            .percentiles()
            .map(|found| format!("{:.1}", found.p50))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "{},{},{outcome},{stage},{login},{rtt},{},{},{},{},{},{:.1},{}",
            report.index,
            report.scenario.label(),
            report.pings.sent,
            report.pings.lost,
            report.handshake_retries,
            report.sent,
            report.received,
            report.online_s,
            report.joined
        );
    }

    out
}

pub(crate) fn timeline_csv(timeline: &[Sample]) -> String {
    let mut out = String::from(
        "at_unix_ms,online,attempts,failed,swarm_failed,sent,received,swarm_cpu_s,swarm_lag_ms,\
         swarm_lagged,region_online,tick_p99_ms,tick_late_p99_ms,tick_period_ms,tick_overruns,gate_busy,\
         retransmits\n",
    );
    let optional = |value: Option<f64>| value.map(|value| value.to_string()).unwrap_or_default();
    let ms = |value: Option<f64>| optional(value.map(|seconds| seconds * 1000.0));

    for sample in timeline {
        let _ = writeln!(
            out,
            "{},{},{},{},{},{},{},{:.3},{:.1},{:.4},{},{},{},{},{},{},{}",
            sample.at_unix_ms,
            sample.online,
            sample.attempts,
            sample.failed,
            sample.swarm_failed,
            sample.sent,
            sample.received,
            sample.swarm_cpu_s,
            sample.swarm_lag_ms,
            sample.swarm_lagged,
            optional(sample.region_online),
            ms(sample.tick_p99_s),
            ms(sample.tick_late_p99_s),
            ms(sample.tick_period_s),
            optional(sample.tick_overruns),
            optional(sample.gate_busy),
            optional(sample.retransmits)
        );
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::swarm::plan::Slot;
    use crate::swarm::robot::LoginTimes;

    fn report(
        index: u32,
        scenario: Scenario,
        outcome: Outcome,
        login_ms: Option<u32>,
    ) -> ClientReport {
        let slot = Slot { index, scenario, seat: None };
        let mut report = ClientReport::new(slot, outcome);
        report.login = login_ms.map(|ms| LoginTimes {
            sdk_us: ms * 500,
            dispatch_us: 0,
            enter_us: ms * 500,
        });
        report.rtt.record(20_000);
        report.rtt.record(40_000);
        report.pings = PingCounts { sent: 3, answered: 2, late: 0, lost: 1 };
        (report.sent, report.received, report.online_s) = (100, 300, 10.0);
        report.joined = scenario == Scenario::Coop4;

        report
    }

    pub(crate) fn run() -> RunConfig {
        RunConfig {
            started_at: "now".into(),
            shard: "1/1".into(),
            clients: 3,
            mix: "idle=1".into(),
            ramp: "1/s".into(),
            duration_s: 20.0,
            sample_every_s: 10.0,
            wall_s: 20.0,
            swarm_cpu_s: 2.0,
        }
    }

    fn reports() -> Vec<ClientReport> {
        let failed = Outcome::Failed { stage: Stage::Sdk, error: "refused".into() };
        let socket = Outcome::SwarmFailed { stage: Stage::Gate, error: "socket".into() };
        vec![
            report(0, Scenario::Idle, Outcome::Finished, Some(800)),
            report(1, Scenario::Coop4, Outcome::Finished, Some(1200)),
            report(2, Scenario::Walk, failed.clone(), None),
            report(3, Scenario::Walk, failed, None),
            report(4, Scenario::Idle, Outcome::Aborted, None),
            report(5, Scenario::Idle, socket, None),
        ]
    }

    #[test]
    fn the_summary_counts_outcomes_groups_errors_and_keeps_raw_totals() {
        let summary = summarize(
            run(),
            &reports(),
            Vec::new(),
            Vec::new(),
            Histogram::default(),
        );

        let outcomes = &summary.outcomes;
        assert_eq!(
            (outcomes.finished, outcomes.failed, outcomes.aborted),
            (2, 2, 1)
        );
        assert_eq!((outcomes.swarm_failed, outcomes.logged_in), (1, 2));
        assert_eq!(summary.percentiles_ms["login"].max, 1200.0);
        assert_eq!(summary.percentiles_ms["login_sdk"].min, 400.0);
        assert_eq!(summary.histograms.rtt.count, 12);
        assert_eq!((summary.pings.sent, summary.pings.lost), (18, 6));
        assert_eq!(summary.errors.len(), 2);
        assert_eq!(summary.errors[0].count, 2);
        assert_eq!((summary.totals.sent, summary.totals.coop_joined), (600, 1));

        let text = text(&summary);
        assert!(text.contains("2 failed"), "{text}");
        assert!(text.contains("1 aborted"), "{text}");
        assert!(text.contains("6 lost"), "{text}");
    }

    #[test]
    fn a_summary_survives_json_and_two_shards_merge_into_their_sum() {
        let shard = || {
            summarize(
                run(),
                &reports(),
                Vec::new(),
                Vec::new(),
                Histogram::default(),
            )
        };
        let json = serde_json::to_string(&shard()).unwrap();
        let mut merged: Summary = serde_json::from_str(&json).unwrap();
        merged.merge(shard());
        merged.derive();

        assert_eq!(merged.outcomes.planned, 12);
        assert_eq!(merged.scenarios["idle"], 6);
        assert_eq!(merged.histograms.rtt.count, 24);
        assert_eq!(merged.errors[0].count, 4);
        assert_eq!(merged.percentiles_ms["login"].count, 4);
    }

    #[test]
    fn a_server_track_keeps_first_last_and_peak_and_rates_cpu() {
        let mut track = ServerTrack {
            process: Some("all-in-one".into()),
            ..ServerTrack::default()
        };
        let totals = |cpu_ms: f64, sessions: f64| {
            BTreeMap::from([
                (keys::CPU_MILLIS.to_owned(), cpu_ms),
                (keys::GATE_SESSIONS.to_owned(), sessions),
            ])
        };
        track.record(0.0, totals(10_000.0, 5.0));
        track.record(10.0, totals(15_000.0, 20.0));
        track.record(20.0, totals(20_000.0, 8.0));

        assert_eq!(track.cpu_cores(), Some(0.5));
        assert_eq!(track.max[keys::GATE_SESSIONS], 20.0);
        assert_eq!(track.last[keys::GATE_SESSIONS], 8.0);
        assert!(track.is("game") && track.is("gate"));
    }

    #[test]
    fn only_a_degraded_region_prints_a_load_suggestion() {
        let load = |verdict| LoadMax {
            verdict,
            healthy_online: 500,
            region_wide: true,
            game: Some(400),
            gate: Some(400),
        };
        let degraded = load_line(Some(&load(Verdict::Degraded { reason: "x".into() })));
        assert!(degraded.contains("game 400"), "{degraded}");
        let healthy = load_line(Some(&load(Verdict::NotReached)));
        assert!(
            healthy.contains("not reached") && !healthy.contains("400"),
            "{healthy}"
        );
    }
}
