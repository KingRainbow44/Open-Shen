//! Thousands of robots logged in at once, for load tests.

mod packets;
mod plan;
mod prom;
mod report;
mod robot;
mod stats;

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use clap::Args;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::{Duration, Instant, MissedTickBehavior, interval, timeout};

use crate::swarm::plan::{Mix, PlanError, Ramp, Shard, parse_duration, plan};
use crate::swarm::report::{RunConfig, ServerTrack, TICK_OVERRUNS, TICK_P99};
use crate::swarm::robot::{ClientReport, Live, Shared};
use crate::swarm::stats::Sample;

pub(crate) const PASSWORD_VARIABLE: &str = "SWARM_PASSWORD";
const SCRAPE_WAIT: Duration = Duration::from_secs(5);
/// Robots still running this long after the end are counted as they stand.
const FINISH_GRACE: Duration = Duration::from_secs(30);

#[derive(Args, Debug)]
pub(crate) struct SwarmArgs {
    /// sdk and dispatch base URL, `http://127.0.0.1:28080`.
    #[arg(long)]
    sdk: String,
    #[arg(long, default_value = "dev")]
    region: String,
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
    threads: Option<usize>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SwarmError {
    #[error("{0}")]
    Plan(#[from] PlanError),
    #[error("{0} is not set")]
    NoPassword(&'static str),
    #[error("{path}: {source}")]
    File { path: PathBuf, source: io::Error },
    #[error("runtime: {0}")]
    Runtime(io::Error),
    #[error("http client: {0}")]
    Http(#[from] reqwest::Error),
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
    let password =
        std::env::var(PASSWORD_VARIABLE).map_err(|_| SwarmError::NoPassword(PASSWORD_VARIABLE))?;
    let settings = Settings {
        password,
        shard: args.shard.parse()?,
        ramp: args.ramp.parse()?,
        mix: args.mix.parse()?,
        duration: parse_duration(&args.duration)?,
        sample_every: parse_duration(&args.sample_every)?,
        args,
    };

    fs::create_dir_all(&settings.args.out)
        .map_err(|source| file_error(&settings.args.out, source))?;

    let mut builder = tokio::runtime::Builder::new_multi_thread();
    if let Some(threads) = settings.args.threads {
        builder.worker_threads(threads);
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
    let start = Instant::now();
    let shared = Arc::new(Shared {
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
    reports.sort_by_key(|report| report.index);

    let wall_s = start.elapsed().as_secs_f64();
    let run = RunConfig {
        started_at,
        shard: format!("{}/{}", shard.index, shard.count),
        clients: args.clients,
        mix: args.mix.clone(),
        ramp: args.ramp.clone(),
        duration_s: duration.as_secs_f64(),
        wall_s,
    };

    write_outputs(&args.out, *shard, run, &reports, servers, timeline)
}

/// Samples the swarm and the servers until every robot reported, stopping early on Ctrl-C.
async fn watch_robots(
    shared: &Arc<Shared>,
    robots: &mut JoinSet<ClientReport>,
    servers: &mut [ServerTrack],
    sample_every: Duration,
) -> (Vec<ClientReport>, Vec<Sample>) {
    let mut reports = Vec::new();
    let mut timeline = Vec::new();
    let mut tick = interval(sample_every.max(Duration::from_secs(1)));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let give_up = shared.end + FINISH_GRACE;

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
                    "[{:>6.0} s] online {}, failed {}, sent {}, received {}",
                    sample.at_s, sample.online, sample.failed, sample.sent, sample.received
                );
                timeline.push(sample);
            }
            _ = tokio::signal::ctrl_c(), if !shared.stop.load(Ordering::Relaxed) => {
                eprintln!("stopping: robots log out at their next look");
                shared.stop.store(true, Ordering::Relaxed);
            }
            () = tokio::time::sleep_until(give_up) => {
                eprintln!("{} robots still running past the grace, left out", robots.len());
                robots.abort_all();
                break;
            }
        }
    }

    timeline.push(sample(shared, servers).await);

    (reports, timeline)
}

async fn sample(shared: &Shared, servers: &mut [ServerTrack]) -> Sample {
    let live = &shared.live;
    let at_s = shared.start.elapsed().as_secs_f64();
    let mut sample = Sample {
        at_s,
        online: live.online.load(Ordering::Relaxed),
        failed: live.failed.load(Ordering::Relaxed),
        sent: live.sent.load(Ordering::Relaxed),
        received: live.received.load(Ordering::Relaxed),
        ..Sample::default()
    };

    for server in servers.iter_mut() {
        let Some(page) = scrape(&shared.http, &server.url).await else {
            server.failed_scrapes += 1;
            continue;
        };

        if server.process.is_none() {
            server.process = prom::process_label(&page);
        }
        let totals = prom::totals(&page);
        if let Some(&overruns) = totals.get(TICK_OVERRUNS) {
            *sample.tick_overruns.get_or_insert(0.0) += overruns;
        }
        if let Some(&p99) = totals.get(TICK_P99) {
            sample.tick_p99_s = Some(sample.tick_p99_s.map_or(p99, |seen| seen.max(p99)));
        }
        server.record(at_s, totals);
    }

    sample
}

async fn scrape(http: &reqwest::Client, url: &str) -> Option<String> {
    let response = timeout(SCRAPE_WAIT, http.get(url).send())
        .await
        .ok()?
        .ok()?;
    timeout(SCRAPE_WAIT, response.text()).await.ok()?.ok()
}

fn write_outputs(
    out: &Path,
    shard: Shard,
    run: RunConfig,
    reports: &[ClientReport],
    servers: Vec<ServerTrack>,
    timeline: Vec<Sample>,
) -> Result<(), SwarmError> {
    let suffix = match shard.count {
        1 => String::new(),
        count => format!("-{}of{count}", shard.index),
    };
    let write = |name: &str, extension: &str, text: &str| {
        let path = out.join(format!("{name}{suffix}.{extension}"));
        fs::write(&path, text).map_err(|source| file_error(&path, source))
    };

    write("clients", "csv", &report::clients_csv(reports))?;
    write("timeline", "csv", &report::timeline_csv(&timeline))?;

    let summary = report::summarize(run, reports, servers, timeline);
    let json = serde_json::to_string_pretty(&summary).expect("a summary always serializes");
    let text = report::text(&summary);
    write("summary", "json", &json)?;
    write("summary", "txt", &text)?;
    print!("{text}");

    Ok(())
}

fn file_error(path: &Path, source: io::Error) -> SwarmError {
    SwarmError::File { path: path.to_owned(), source }
}
