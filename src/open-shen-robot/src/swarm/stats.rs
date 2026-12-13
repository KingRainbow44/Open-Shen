//! Mergeable latency histograms, the timeline sample and the `Load.max` the timeline supports.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Values below this are their own bucket; above it each power of two splits into this many.
const SUB_BUCKETS: u64 = 64;

/// Microsecond samples in log-linear buckets, under 1 % off, that add across shards.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Histogram {
    pub buckets: BTreeMap<u32, u64>,
    pub count: u64,
    pub sum_us: u64,
    pub min_us: u64,
    pub max_us: u64,
}

impl Histogram {
    pub fn record(&mut self, us: u64) {
        *self.buckets.entry(bucket_of(us)).or_insert(0) += 1;
        self.min_us = if self.count == 0 {
            us
        } else {
            self.min_us.min(us)
        };
        self.max_us = self.max_us.max(us);
        self.sum_us = self.sum_us.saturating_add(us);
        self.count += 1;
    }

    pub fn merge(&mut self, other: &Self) {
        if other.count == 0 {
            return;
        }

        for (&bucket, &count) in &other.buckets {
            *self.buckets.entry(bucket).or_insert(0) += count;
        }
        self.min_us = if self.count == 0 {
            other.min_us
        } else {
            self.min_us.min(other.min_us)
        };
        self.max_us = self.max_us.max(other.max_us);
        self.sum_us = self.sum_us.saturating_add(other.sum_us);
        self.count += other.count;
    }

    /// Nearest-rank, each bucket read as its midpoint. None for no samples.
    pub fn percentiles(&self) -> Option<Percentiles> {
        if self.count == 0 {
            return None;
        }

        let ms = |us: u64| us as f64 / 1000.0;
        let rank = |percent: u64| {
            let wanted = (self.count * percent).div_ceil(100).max(1);
            let mut seen = 0;
            let bucket = self.buckets.iter().find_map(|(&bucket, &count)| {
                seen += count;
                (seen >= wanted).then_some(bucket)
            });
            let (low, width) = bucket_range(bucket.expect("the buckets hold `count` samples"));
            ms((low + width / 2).clamp(self.min_us, self.max_us))
        };

        Some(Percentiles {
            count: self.count,
            min: ms(self.min_us),
            p50: rank(50),
            p90: rank(90),
            p99: rank(99),
            max: ms(self.max_us),
            mean: self.sum_us as f64 / self.count as f64 / 1000.0,
        })
    }
}

fn bucket_of(us: u64) -> u32 {
    if us < 2 * SUB_BUCKETS {
        return us as u32;
    }

    // Shifted so the top seven bits are left: 64 to 127 sub-buckets per power of two.
    let shift = 63 - us.leading_zeros() - SUB_BUCKETS.trailing_zeros();
    (u64::from(shift) * SUB_BUCKETS + (us >> shift)) as u32
}

/// The lowest value of `bucket` and its width.
fn bucket_range(bucket: u32) -> (u64, u64) {
    let bucket = u64::from(bucket);
    if bucket < 2 * SUB_BUCKETS {
        return (bucket, 1);
    }

    let shift = bucket / SUB_BUCKETS - 1;
    ((bucket - shift * SUB_BUCKETS) << shift, 1 << shift)
}

/// Percentiles of one histogram, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub(crate) struct Percentiles {
    pub count: u64,
    pub min: f64,
    pub p50: f64,
    pub p90: f64,
    pub p99: f64,
    pub max: f64,
    pub mean: f64,
}

/// One row of the timeline. Robot counts are this shard's, server numbers the whole region's.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Sample {
    pub at_unix_ms: u64,
    /// Robots in the world at the sample.
    pub online: u64,
    /// Cumulative from the start: logins begun, server-side failures, swarm-side failures.
    pub attempts: u64,
    pub failed: u64,
    pub swarm_failed: u64,
    /// Cumulative packets every robot sent and received.
    pub sent: u64,
    pub received: u64,
    /// Cumulative CPU time of the swarm process.
    pub swarm_cpu_s: f64,
    /// The swarm runtime's worst timer lateness since the previous sample.
    pub swarm_lag_ms: f64,
    /// Share of the lag probe's wakes since the previous sample later than `SWARM_LAG_LIMIT_MS`.
    #[serde(default)]
    pub swarm_lagged: f64,
    /// Players online by the servers' own count: the games', else the gates' sessions.
    pub region_online: Option<f64>,
    /// Highest over every game.
    pub tick_p99_s: Option<f64>,
    pub tick_late_p99_s: Option<f64>,
    pub tick_period_s: Option<f64>,
    /// Cumulative over every game.
    pub tick_overruns: Option<f64>,
    /// Highest over every gate's udp shards.
    pub gate_busy: Option<f64>,
    /// Cumulative over every gate.
    pub retransmits: Option<f64>,
}

/// What ended the healthy stretch of the timeline, if anything did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Verdict {
    /// The region degraded, so the last healthy window is its measured ceiling.
    Degraded { reason: String },
    /// The swarm itself fell behind, so later windows say nothing about the servers.
    SwarmLimited { lag_ms: f64 },
    /// Healthy to the end: no ceiling was found.
    NotReached,
    /// The idle tick lateness already exceeds the budget, so no window can be judged.
    BaselineAboveBudget { late_ms: f64 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct LoadMax {
    pub verdict: Verdict,
    /// The most players online in a healthy window.
    pub healthy_online: u64,
    /// Whether `healthy_online` is the servers' count; false means this shard's robots.
    pub region_wide: bool,
    /// Players per game and sessions per gate, only once the region degraded.
    pub game: Option<u64>,
    pub gate: Option<u64>,
}

/// Used when no game exports its tick period.
pub(crate) const DEFAULT_TICK_BUDGET_S: f64 = 0.1;
/// A window losing more of its active robots than this is unhealthy.
const FAILURE_BUDGET: f64 = 0.01;
/// Busier than this, a gate's udp driver is saturated.
const GATE_BUSY_LIMIT: f64 = 0.9;
/// Swarm timers later than this make a window's latencies the swarm's, not the servers'.
pub(crate) const SWARM_LAG_LIMIT_MS: f64 = 50.0;
/// One host hiccup is not a lagging swarm; this share of late wakes in a window is.
const SWARM_LAGGED_SHARE: f64 = 0.01;
/// Kept below the measured ceiling, so a burst of logins has room.
const HEADROOM: f64 = 0.8;

/// Walks the timeline window by window until one degrades or the swarm lags.
///
/// None without a game or gate among the servers, or with fewer than two samples.
pub(crate) fn suggest_load_max(timeline: &[Sample], games: u64, gates: u64) -> Option<LoadMax> {
    if (games == 0 && gates == 0) || timeline.len() < 2 {
        return None;
    }

    // One failed scrape, likeliest under load, mustn't swap the servers' count for the robots'.
    let region_wide = timeline.iter().any(|sample| sample.region_online.is_some());
    let online = |sample: &Sample| match sample.region_online {
        Some(players) => players as u64,
        None if region_wide => 0,
        None => sample.online,
    };

    // The first quiet sample is the host's own lateness, so only a rise over it is the load's.
    let baseline = timeline.iter().find_map(|sample| sample.tick_late_p99_s);
    let late_budget = timeline
        .iter()
        .find_map(|sample| sample.tick_period_s)
        .unwrap_or(DEFAULT_TICK_BUDGET_S);
    if let Some(late) = baseline.filter(|&late| late > late_budget) {
        return Some(LoadMax {
            verdict: Verdict::BaselineAboveBudget { late_ms: late * 1e3 },
            healthy_online: 0,
            region_wide,
            game: None,
            gate: None,
        });
    }
    let baseline = baseline.unwrap_or(0.0);

    let mut healthy_online = 0;
    let mut verdict = Verdict::NotReached;
    for pair in timeline.windows(2) {
        let (before, now) = (&pair[0], &pair[1]);
        if now.swarm_lagged > SWARM_LAGGED_SHARE {
            verdict = Verdict::SwarmLimited { lag_ms: now.swarm_lag_ms };
            break;
        }
        if let Some(reason) = degraded(before, now, baseline) {
            verdict = Verdict::Degraded { reason };
            break;
        }

        healthy_online = healthy_online.max(online(now));
    }

    let degraded = matches!(verdict, Verdict::Degraded { .. });
    let per = |count: u64| {
        (degraded && count > 0).then(|| (healthy_online as f64 * HEADROOM / count as f64) as u64)
    };

    Some(LoadMax {
        game: per(games),
        gate: per(gates),
        healthy_online,
        region_wide,
        verdict,
    })
}

/// Why the window from `before` to `now` is unhealthy, None while it is healthy.
///
/// Tick start lateness counts only past `baseline_late_s`, the run's own idle lateness.
fn degraded(before: &Sample, now: &Sample, baseline_late_s: f64) -> Option<String> {
    let failed = now.failed.saturating_sub(before.failed);
    let active = before.online + now.attempts.saturating_sub(before.attempts);
    if failed as f64 > active.max(1) as f64 * FAILURE_BUDGET {
        return Some(format!("{failed} of {active} active robots failed"));
    }

    let budget = now.tick_period_s.unwrap_or(DEFAULT_TICK_BUDGET_S);
    if let Some(p99) = now.tick_p99_s.filter(|&p99| p99 > budget) {
        return Some(format!(
            "tick p99 {:.1} ms over {:.0} ms",
            p99 * 1e3,
            budget * 1e3
        ));
    }
    if let Some(late) = now
        .tick_late_p99_s
        .filter(|&late| late - baseline_late_s > budget)
    {
        return Some(format!(
            "tick start lateness p99 {:.1} ms over an idle {:.1} ms",
            late * 1e3,
            baseline_late_s * 1e3
        ));
    }
    if let Some(busy) = now.gate_busy.filter(|&busy| busy > GATE_BUSY_LIMIT) {
        return Some(format!("gate udp driver {:.0} % busy", busy * 100.0));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(values_ms: impl IntoIterator<Item = u64>) -> Histogram {
        let mut histogram = Histogram::default();
        for ms in values_ms {
            histogram.record(ms * 1000);
        }

        histogram
    }

    fn close(found: f64, wanted: f64) -> bool {
        (found - wanted).abs() <= wanted * 0.01
    }

    #[test]
    fn percentiles_are_within_one_percent_of_the_nearest_rank() {
        let found = filled((1..=100).rev()).percentiles().unwrap();
        assert_eq!(found.count, 100);
        assert_eq!((found.min, found.max), (1.0, 100.0));
        assert!(close(found.p50, 50.0), "{found:?}");
        assert!(close(found.p90, 90.0), "{found:?}");
        assert!(close(found.p99, 99.0), "{found:?}");
        assert_eq!(found.mean, 50.5);
    }

    #[test]
    fn small_values_are_exact_and_every_bucket_maps_back_onto_itself() {
        let found = filled([0]).percentiles().unwrap();
        assert_eq!((found.p50, found.max), (0.0, 0.0));
        assert_eq!(Histogram::default().percentiles(), None);

        for us in [
            0,
            1,
            63,
            64,
            127,
            128,
            129,
            1000,
            123_456,
            u64::from(u32::MAX),
            u64::MAX,
        ] {
            let (low, width) = bucket_range(bucket_of(us));
            assert!(low <= us && us - low < width, "{us}: {low} + {width}");
            assert!(
                width == 1 || (width as f64) / (low as f64) <= 1.0 / 64.0,
                "{us}"
            );
        }
    }

    #[test]
    fn merged_shards_equal_one_histogram_of_every_sample() {
        let mut merged = filled(1..=50);
        merged.merge(&filled(51..=100));
        assert_eq!(merged, filled(1..=100));

        let json = serde_json::to_string(&merged).unwrap();
        assert_eq!(serde_json::from_str::<Histogram>(&json).unwrap(), merged);
    }

    fn window(online: u64, attempts: u64, failed: u64) -> Sample {
        Sample {
            online,
            attempts,
            failed,
            region_online: Some(online as f64 * 2.0),
            tick_p99_s: Some(0.01),
            tick_late_p99_s: Some(0.001),
            tick_period_s: Some(0.1),
            ..Sample::default()
        }
    }

    #[test]
    fn a_window_over_its_failure_budget_ends_the_stretch_and_sets_the_load() {
        let timeline = [
            window(0, 0, 0),
            window(100, 100, 0),
            window(500, 500, 0),
            window(900, 900, 50),
        ];
        let load = suggest_load_max(&timeline, 2, 1).unwrap();
        assert!(matches!(load.verdict, Verdict::Degraded { .. }), "{load:?}");
        assert_eq!((load.healthy_online, load.region_wide), (1000, true));
        assert_eq!((load.game, load.gate), (Some(400), Some(800)));
    }

    #[test]
    fn failures_are_judged_per_window_not_since_the_start() {
        let mut timeline = vec![window(0, 0, 0), window(100, 100, 1)];
        for step in 2..10 {
            timeline.push(window(step * 1000, step * 1000, 1));
        }
        let load = suggest_load_max(&timeline, 1, 1).unwrap();
        assert_eq!(load.verdict, Verdict::NotReached);
        assert_eq!(load.healthy_online, 18_000);
    }

    #[test]
    fn swarm_side_failures_do_not_count_against_the_region() {
        let mut failing = window(200, 200, 0);
        failing.swarm_failed = 100;
        let load = suggest_load_max(&[window(0, 0, 0), failing], 1, 1).unwrap();
        assert_eq!(load.verdict, Verdict::NotReached);
    }

    #[test]
    fn a_late_tick_start_or_a_busy_gate_degrades_the_region() {
        let mut late = window(300, 300, 0);
        late.tick_late_p99_s = Some(0.15);
        let load = suggest_load_max(&[window(0, 0, 0), window(100, 100, 0), late], 1, 1).unwrap();
        assert!(matches!(load.verdict, Verdict::Degraded { .. }));
        assert_eq!(load.healthy_online, 200);

        let mut slow = window(300, 300, 0);
        slow.tick_period_s = Some(0.02);
        slow.tick_p99_s = Some(0.03);
        let load = suggest_load_max(&[window(0, 0, 0), window(100, 100, 0), slow], 1, 1).unwrap();
        assert!(matches!(load.verdict, Verdict::Degraded { .. }));

        let mut busy = window(300, 300, 0);
        busy.gate_busy = Some(0.95);
        let load = suggest_load_max(&[window(0, 0, 0), window(100, 100, 0), busy], 1, 1).unwrap();
        assert!(matches!(load.verdict, Verdict::Degraded { .. }));
    }

    #[test]
    fn a_lagging_swarm_stops_the_judgement_without_a_suggestion() {
        let mut lagging = window(300, 300, 0);
        lagging.swarm_lag_ms = 120.0;
        lagging.swarm_lagged = 0.2;
        let load = suggest_load_max(&[window(0, 0, 0), window(100, 100, 0), lagging], 1, 1);
        let load = load.unwrap();
        assert_eq!(load.verdict, Verdict::SwarmLimited { lag_ms: 120.0 });
        assert_eq!((load.healthy_online, load.game), (200, None));
    }

    #[test]
    fn one_lag_spike_does_not_stop_the_judgement() {
        let mut spike = window(300, 300, 0);
        spike.swarm_lag_ms = 120.0;
        spike.swarm_lagged = 0.002;
        let load = suggest_load_max(&[window(0, 0, 0), spike], 1, 1).unwrap();
        assert_eq!(load.verdict, Verdict::NotReached);
    }

    #[test]
    fn a_scrape_missing_from_one_sample_keeps_the_server_count() {
        let mut missed = window(500, 500, 0);
        missed.region_online = None;
        let load = suggest_load_max(&[window(0, 0, 0), window(300, 300, 0), missed], 1, 1).unwrap();
        assert_eq!((load.healthy_online, load.region_wide), (600, true));
    }

    #[test]
    fn a_healthy_run_is_not_reached_and_suggests_nothing() {
        let load = suggest_load_max(&[window(0, 0, 0), window(400, 400, 0)], 1, 1).unwrap();
        assert_eq!(load.verdict, Verdict::NotReached);
        assert_eq!(
            (load.healthy_online, load.game, load.gate),
            (800, None, None)
        );
    }

    #[test]
    fn without_server_counts_the_robots_stand_in_and_say_so() {
        let mut first = window(0, 0, 0);
        let mut second = window(40, 40, 0);
        first.region_online = None;
        second.region_online = None;
        let load = suggest_load_max(&[first, second], 1, 1).unwrap();
        assert_eq!((load.healthy_online, load.region_wide), (40, false));
    }

    fn with_late(mut sample: Sample, late_s: f64) -> Sample {
        sample.tick_late_p99_s = Some(late_s);
        sample
    }

    #[test]
    fn lateness_is_judged_against_the_runs_own_idle_baseline() {
        let timeline = [
            with_late(window(0, 0, 0), 0.09),
            with_late(window(100, 100, 0), 0.12),
            with_late(window(300, 300, 0), 0.17),
        ];
        let load = suggest_load_max(&timeline, 1, 1).unwrap();
        assert_eq!(load.verdict, Verdict::NotReached);
        assert_eq!(load.healthy_online, 600);

        let late = with_late(window(500, 500, 0), 0.25);
        let load = suggest_load_max(&[timeline[0].clone(), timeline[1].clone(), late], 1, 1);
        assert!(matches!(load.unwrap().verdict, Verdict::Degraded { .. }));
    }

    #[test]
    fn a_baseline_over_the_budget_is_reported_instead_of_a_capacity() {
        let timeline = [
            with_late(window(0, 0, 0), 0.15),
            with_late(window(100, 100, 0), 0.16),
        ];
        let load = suggest_load_max(&timeline, 1, 1).unwrap();
        assert_eq!(
            load.verdict,
            Verdict::BaselineAboveBudget { late_ms: 150.0 }
        );
        assert_eq!((load.healthy_online, load.game, load.gate), (0, None, None));
    }

    #[test]
    fn a_gate_only_region_gets_a_gate_suggestion_and_no_servers_none() {
        let timeline = [window(0, 0, 0), window(100, 100, 0), window(200, 200, 90)];
        let load = suggest_load_max(&timeline, 0, 1).unwrap();
        assert_eq!((load.game, load.gate), (None, Some(160)));

        assert_eq!(suggest_load_max(&timeline, 0, 0), None);
        assert_eq!(suggest_load_max(&[window(10, 10, 0)], 1, 1), None);
    }
}
