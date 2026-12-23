//! Thousands of robots logged in at once, for load tests.

mod merge;
mod packets;
mod pings;
mod plan;
mod prom;
mod report;
mod robot;
mod stats;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Args;
use open_shen_proto::Version;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::sync::{oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::{Duration, Instant, MissedTickBehavior, interval, sleep_until, timeout};

use crate::swarm::plan::{Mix, PlanError, Ramp, Shard, check_prefix, parse_duration, plan};
use crate::swarm::report::{RunConfig, ServerTrack, Summary, keys};
use crate::swarm::robot::{ClientReport, Live, Outcome, Shared};
use crate::swarm::stats::{Histogram, SWARM_LAG_LIMIT_MS, Sample};

pub(crate) const PASSWORD_VARIABLE: &str = "SWARM_PASSWORD";
const SCRAPE_WAIT: Duration = Duration::from_secs(5);
/// Robots still running this long after the end are aborted and counted as such.
const FINISH_GRACE: Duration = Duration::from_secs(30);
/// How often the lag probe wakes; a busy runtime wakes it late.
const LAG_PROBE: Duration = Duration::from_millis(10);

#[derive(Args, Debug)]
pub(crate) struct SwarmArgs {
    /// sdk and dispatch base URL, `http://127.0.0.1:28080`.
    #[arg(long)]
    sdk: String,
    #[arg(long, default_value = "dev")]
    region: String,
    /// The client the robots log in as, `7.2` or `7.3`.
    #[arg(long, default_value = "7.3", value_parser = parse_version)]
    version: Version,
    /// Robots across every shard. Account `<prefix>-<n>` is robot n, created by sdk `auto_create`.
    #[arg(long)]
    clients: u32,
    /// Logins started per second across every shard: `20/s` or `600/m`.
    #[arg(long, default_value = "10/s")]
    ramp: String,
    /// From the first login to the end of the run, ramp included: `90s`, `15m`, `1h`.
    #[arg(long, default_value = "5m")]
    duration: String,
    /// Scenario weights.
    #[arg(long, default_value = "idle=40,walk=40,fight=10,coop4=10")]
    mix: String,
    /// Starts with `swarm`, so no real account is ever logged into.
    #[arg(long, default_value = "swarm")]
    prefix: String,
    /// This process's part of the swarm, `i/n` from 1.
    #[arg(long, default_value = "1/1")]
    shard: String,
    /// A server's Prometheus page; repeat for each server.
    #[arg(long)]
    metrics: Vec<String>,
    #[arg(long)]
    out: PathBuf,
    #[arg(long, default_value = "10s")]
    sample_every: String,
    /// How often an idle robot runs its KCP update. Lower costs the swarm host more CPU.
    #[arg(long, default_value_t = 50)]
    kcp_tick_ms: u64,
    /// Runtime worker threads, the host's cores when absent.
    #[arg(long)]
    threads: Option<NonZeroUsize>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SwarmError {
    #[error("{0}")]
    Plan(#[from] PlanError),
    #[error("{0} is not set")]
    NoPassword(&'static str),
    #[error("{path}: {source}")]
    File { path: PathBuf, source: io::Error },
    #[error("{0}: {1}")]
    Json(PathBuf, serde_json::Error),
    #[error("no `summary*.json` in {0:?}")]
    NoSummaries(Vec<PathBuf>),
    #[error("runtime: {0}")]
    Runtime(io::Error),
    #[error("http client: {0}")]
    Http(#[from] reqwest::Error),
}

fn parse_version(text: &str) -> Result<Version, String> {
    Version::from_client_version(text).ok_or_else(|| format!("no codec for client `{text}`"))
}

/// Parsed and checked, before anything connects.
struct Settings {
    args: SwarmArgs,
    password: String,
    shard: Shard,
    ramp: Ramp,
    mix: Mix,
    duration: Duration,
    sample_every: Duration,
}

pub(crate) fn run(args: SwarmArgs) -> Result<(), SwarmError> {
    check_prefix(&args.prefix)?;
    let password =
        std::env::var(PASSWORD_VARIABLE).map_err(|_| SwarmError::NoPassword(PASSWORD_VARIABLE))?;
    let settings = Settings {
        password,
        shard: args.shard.parse()?,
        ramp: args.ramp.parse()?,
        mix: args.mix.parse()?,
        duration: parse_duration(&args.duration)?,
        sample_every: parse_duration(&args.sample_every)?.max(Duration::from_secs(1)),
        args,
    };

    fs::create_dir_all(&settings.args.out)
        .map_err(|source| file_error(&settings.args.out, source))?;

    let mut builder = tokio::runtime::Builder::new_multi_thread();
    if let Some(threads) = settings.args.threads {
        builder.worker_threads(threads.get());
    }
    let runtime = builder.enable_all().build().map_err(SwarmError::Runtime)?;

    runtime.block_on(drive(settings))
}

async fn drive(settings: Settings) -> Result<(), SwarmError> {
    let Settings { args, shard, ramp, mix, duration, .. } = &settings;
    let slots = plan(args.clients, mix, *shard);
    let ramp = ramp.split(shard.count);
    if ramp.length(slots.len()) >= *duration {
        eprintln!(
            "warning: the ramp takes {:?}, past the {duration:?} run; late robots never log in",
            ramp.length(slots.len())
        );
    }

    let hosts: HashMap<u32, watch::Sender<u32>> = slots
        .iter()
        .filter_map(|slot| slot.seat)
        .map(|seat| (seat.group, watch::Sender::new(0)))
        .collect();

    let started_at = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_default();
    let cpu_at_start = cpu_seconds();
    let start = Instant::now();
    let shared = Arc::new(Shared {
        version: args.version,
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?,
        sdk: args.sdk.trim_end_matches('/').to_owned(),
        region: args.region.clone(),
        prefix: args.prefix.clone(),
        password: settings.password.clone(),
        start,
        end: start + *duration,
        kcp_tick: Duration::from_millis(args.kcp_tick_ms.max(1)),
        stop: Default::default(),
        live: Live::default(),
        hosts,
    });

    let (stop_probe, probe_stopped) = oneshot::channel();
    let probe = tokio::spawn(probe_lag(shared.clone(), probe_stopped));

    let mut robots = JoinSet::new();
    for (position, &slot) in slots.iter().enumerate() {
        let shared = shared.clone();
        let starts_at = start + ramp.start_of(position);
        robots.spawn(async move { robot::run(slot, starts_at, &shared).await });
    }

    eprintln!(
        "swarm: {} robots in shard {}/{}, ramp over {:?}, ending in {duration:?}",
        slots.len(),
        shard.index,
        shard.count,
        ramp.length(slots.len())
    );

    let mut servers: Vec<ServerTrack> = args
        .metrics
        .iter()
        .map(|url| ServerTrack { url: url.clone(), ..ServerTrack::default() })
        .collect();
    let (mut reports, timeline) =
        watch_robots(&shared, &mut robots, &mut servers, settings.sample_every).await;

    let reported: HashSet<u32> = reports.iter().map(|report| report.index).collect();
    let aborted = slots.iter().filter(|slot| !reported.contains(&slot.index));
    reports.extend(aborted.map(|&slot| ClientReport::new(slot, Outcome::Aborted)));
    reports.sort_by_key(|report| report.index);

    let _ = stop_probe.send(());
    let lag = probe.await.unwrap_or_default();

    let run = RunConfig {
        started_at,
        shard: format!("{}/{}", shard.index, shard.count),
        clients: args.clients,
        mix: args.mix.clone(),
        ramp: args.ramp.clone(),
        duration_s: duration.as_secs_f64(),
        sample_every_s: settings.sample_every.as_secs_f64(),
        wall_s: start.elapsed().as_secs_f64(),
        swarm_cpu_s: cpu_seconds() - cpu_at_start,
    };

    let summary = report::summarize(run, &reports, servers, timeline, lag);
    let suffix = match shard.count {
        1 => String::new(),
        count => format!("-{}of{count}", shard.index),
    };
    write_file(
        &args.out,
        &format!("clients{suffix}.csv"),
        &report::clients_csv(&reports),
    )?;
    write_summary(&args.out, &suffix, &summary)
}

/// Samples the swarm and the servers until every robot reported, stopping early on Ctrl-C.
///
/// The timeline ends with the run, so the robots' logouts stay out of `Load.max`.
async fn watch_robots(
    shared: &Arc<Shared>,
    robots: &mut JoinSet<ClientReport>,
    servers: &mut [ServerTrack],
    sample_every: Duration,
) -> (Vec<ClientReport>, Vec<Sample>) {
    let mut reports = Vec::new();
    let mut timeline = Vec::new();
    let mut tick = interval(sample_every);
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let give_up = shared.end + FINISH_GRACE;
    let mut measuring = true;

    loop {
        tokio::select! {
            joined = robots.join_next() => match joined {
                Some(Ok(report)) => reports.push(report),
                Some(Err(error)) => eprintln!("a robot task ended without a report: {error}"),
                None => break,
            },
            _ = tick.tick() => {
                let sample = sample(shared, servers).await;
                eprintln!(
                    "[{:>6.0} s] online {}, failed {}, swarm failed {}, lag {:.0} ms",
                    shared.start.elapsed().as_secs_f64(),
                    sample.online,
                    sample.failed,
                    sample.swarm_failed,
                    sample.swarm_lag_ms
                );
                if measuring {
                    timeline.push(sample);
                }
            }
            () = sleep_until(shared.end), if measuring => {
                measuring = false;
                timeline.push(sample(shared, servers).await);
            }
            _ = tokio::signal::ctrl_c(), if !shared.stop.load(Ordering::Relaxed) => {
                eprintln!("stopping: robots log out at their next look");
                shared.stop.store(true, Ordering::Relaxed);
                if measuring {
                    measuring = false;
                    timeline.push(sample(shared, servers).await);
                }
            }
            () = sleep_until(give_up) => {
                eprintln!("{} robots still running past the grace, aborted", robots.len());
                robots.abort_all();
                while let Some(joined) = robots.join_next().await {
                    if let Ok(report) = joined {
                        reports.push(report);
                    }
                }
                break;
            }
        }
    }

    if measuring {
        timeline.push(sample(shared, servers).await);
    }

    (reports, timeline)
}

/// Sleeps on a fixed 10 ms schedule and records how late each wake is.
async fn probe_lag(shared: Arc<Shared>, mut stop: oneshot::Receiver<()>) -> Histogram {
    let mut lag = Histogram::default();
    let mut due = Instant::now();
    loop {
        due += LAG_PROBE;
        tokio::select! {
            _ = &mut stop => return lag,
            () = sleep_until(due) => {}
        }

        let late = u64::try_from(due.elapsed().as_micros()).unwrap_or(u64::MAX);
        lag.record(late);
        let live = &shared.live;
        live.lag_max_us.fetch_max(late, Ordering::Relaxed);
        live.lag_wakes.fetch_add(1, Ordering::Relaxed);
        if late as f64 > SWARM_LAG_LIMIT_MS * 1000.0 {
            live.lag_late.fetch_add(1, Ordering::Relaxed);
        }
        if due.elapsed() > LAG_PROBE {
            due = Instant::now();
        }
    }
}

async fn sample(shared: &Shared, servers: &mut [ServerTrack]) -> Sample {
    let live = &shared.live;
    let load = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
    let mut sample = Sample {
        at_unix_ms: unix_millis(),
        online: load(&live.online),
        attempts: load(&live.attempts),
        failed: load(&live.failed),
        swarm_failed: load(&live.swarm_failed),
        sent: load(&live.sent),
        received: load(&live.received),
        swarm_cpu_s: cpu_seconds(),
        swarm_lag_ms: live.lag_max_us.swap(0, Ordering::Relaxed) as f64 / 1000.0,
        swarm_lagged: {
            let late = live.lag_late.swap(0, Ordering::Relaxed) as f64;
            late / live.lag_wakes.swap(0, Ordering::Relaxed).max(1) as f64
        },
        ..Sample::default()
    };

    let at_s = shared.start.elapsed().as_secs_f64();
    let (mut players, mut sessions) = (None, None);
    for server in servers.iter_mut() {
        let Some(page) = scrape(&shared.http, &server.url).await else {
            server.failed_scrapes += 1;
            continue;
        };

        if server.process.is_none() {
            server.process = prom::process_label(&page);
        }
        let totals = prom::totals(&page);
        let value = |key: &str| totals.get(key).copied();
        let add = |into: &mut Option<f64>, value: Option<f64>| {
            if let Some(value) = value {
                *into = Some(into.unwrap_or(0.0) + value);
            }
        };
        let peak = |into: &mut Option<f64>, value: Option<f64>| {
            if let Some(value) = value {
                *into = Some(into.map_or(value, |seen: f64| seen.max(value)));
            }
        };

        if server.is("game") {
            add(&mut players, value(keys::GAME_ONLINE));
        }
        if server.is("gate") {
            add(&mut sessions, value(keys::GATE_SESSIONS));
        }
        peak(&mut sample.tick_p99_s, value(keys::TICK_P99));
        peak(&mut sample.tick_late_p99_s, value(keys::TICK_LATE_P99));
        peak(&mut sample.tick_period_s, value(keys::TICK_PERIOD));
        add(&mut sample.tick_overruns, value(keys::TICK_OVERRUNS));
        peak(&mut sample.gate_busy, value(keys::GATE_BUSY));
        add(&mut sample.retransmits, value(keys::RETRANSMITS));
        server.record(at_s, totals);
    }
    sample.region_online = players.or(sessions);

    sample
}

async fn scrape(http: &reqwest::Client, url: &str) -> Option<String> {
    let response = timeout(SCRAPE_WAIT, http.get(url).send())
        .await
        .ok()?
        .ok()?;
    timeout(SCRAPE_WAIT, response.text()).await.ok()?.ok()
}

/// `swarm-merge`: every `summary*.json` in `dirs` folded into `summary-merged.*` in `out`.
pub(crate) fn merge_run(dirs: &[PathBuf], out: Option<&Path>) -> Result<(), SwarmError> {
    let mut summaries = Vec::new();
    for dir in dirs {
        let entries = fs::read_dir(dir).map_err(|source| file_error(dir, source))?;
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| is_shard_summary(path))
            .collect();
        paths.sort();

        for path in paths {
            let text = fs::read_to_string(&path).map_err(|source| file_error(&path, source))?;
            let summary: Summary =
                serde_json::from_str(&text).map_err(|error| SwarmError::Json(path, error))?;
            summaries.push(summary);
        }
    }

    if summaries.is_empty() {
        return Err(SwarmError::NoSummaries(dirs.to_vec()));
    }

    let out = out.unwrap_or(&dirs[0]);
    fs::create_dir_all(out).map_err(|source| file_error(out, source))?;
    eprintln!("merging {} shard summaries", summaries.len());
    write_summary(out, "-merged", &merge::merge_summaries(summaries))
}

fn is_shard_summary(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    name.starts_with("summary") && name.ends_with(".json") && name != "summary-merged.json"
}

fn write_summary(out: &Path, suffix: &str, summary: &Summary) -> Result<(), SwarmError> {
    let json = serde_json::to_string_pretty(summary).expect("a summary always serializes");
    let text = report::text(summary);
    write_file(
        out,
        &format!("timeline{suffix}.csv"),
        &report::timeline_csv(&summary.timeline),
    )?;
    write_file(out, &format!("summary{suffix}.json"), &json)?;
    write_file(out, &format!("summary{suffix}.txt"), &text)?;
    print!("{text}");

    Ok(())
}

fn write_file(out: &Path, name: &str, text: &str) -> Result<(), SwarmError> {
    let path = out.join(name);
    fs::write(&path, text).map_err(|source| file_error(&path, source))
}

fn unix_millis() -> u64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// User and system CPU time of this process so far.
#[cfg(unix)]
fn cpu_seconds() -> f64 {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: `usage` is a valid out pointer, and `RUSAGE_SELF` asks for this process.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } != 0 {
        return 0.0;
    }
    // SAFETY: a zero return means `getrusage` filled `usage`.
    let usage = unsafe { usage.assume_init() };
    let seconds = |time: libc::timeval| time.tv_sec as f64 + time.tv_usec as f64 / 1e6;

    seconds(usage.ru_utime) + seconds(usage.ru_stime)
}

#[cfg(not(unix))]
fn cpu_seconds() -> f64 {
    0.0
}

fn file_error(path: &Path, source: io::Error) -> SwarmError {
    SwarmError::File { path: path.to_owned(), source }
}
