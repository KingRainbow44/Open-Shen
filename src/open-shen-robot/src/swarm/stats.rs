//! Percentiles of the robots' samples and the `Load.max` the timeline supports.

use serde::Serialize;

/// Nearest-rank percentiles of one sample set, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub(crate) struct Percentiles {
    pub count: usize,
    pub min: f64,
    pub p50: f64,
    pub p90: f64,
    pub p99: f64,
    pub max: f64,
    pub mean: f64,
}

/// None for no samples. Sorts `samples_us` in place.
pub(crate) fn percentiles(samples_us: &mut [u32]) -> Option<Percentiles> {
    if samples_us.is_empty() {
        return None;
    }

    samples_us.sort_unstable();
    let count = samples_us.len();
    let ms = |us: u32| f64::from(us) / 1000.0;
    let rank = |percent: usize| ms(samples_us[(count * percent).div_ceil(100).max(1) - 1]);
    let sum: u64 = samples_us.iter().map(|&us| u64::from(us)).sum();

    Some(Percentiles {
        count,
        min: ms(samples_us[0]),
        p50: rank(50),
        p90: rank(90),
        p99: rank(99),
        max: ms(samples_us[count - 1]),
        mean: sum as f64 / count as f64 / 1000.0,
    })
}

/// One row of the swarm's timeline, taken every sample interval.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Sample {
    pub at_s: f64,
    /// Robots in the world at the sample.
    pub online: u64,
    /// Robots that failed or were kicked so far.
    pub failed: u64,
    /// Packets every robot sent and received so far.
    pub sent: u64,
    pub received: u64,
    /// Sum over every game's `open_shen_game_tick_overruns_total`, if any game exports it.
    pub tick_overruns: Option<f64>,
    /// Highest `open_shen_game_tick_seconds` p99 of any game.
    pub tick_p99_s: Option<f64>,
}

/// Measured means the server fell over; lower bound means the run ended with it still healthy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Bound {
    Measured,
    LowerBound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct LoadMax {
    /// Players per game process.
    pub game: u64,
    /// Sessions per gate process, its `max_sessions`.
    pub gate: u64,
    /// The most robots online at a healthy sample.
    pub healthy_online: u64,
    pub bound: Bound,
}

/// A tick slower than this budget is an overrun of the 10 Hz world tick.
pub(crate) const TICK_BUDGET_S: f64 = 0.1;

/// Kept below the measured ceiling, so a burst of logins has room.
const HEADROOM: f64 = 0.8;

/// The `Load.max` per game and gate the timeline supports, from its last healthy sample.
///
/// A sample is unhealthy once a robot failed since the last one, or a game's tick fell behind:
/// a p99 over the tick budget, or new overruns.
pub(crate) fn suggest_load_max(timeline: &[Sample], games: u64, gates: u64) -> Option<LoadMax> {
    if games == 0 || gates == 0 {
        return None;
    }

    let first_overruns = timeline.first()?.tick_overruns;
    let mut healthy_online = None;
    let mut bound = Bound::LowerBound;

    for sample in timeline {
        let failed = sample.failed > 0;
        let slow = sample.tick_p99_s.is_some_and(|p99| p99 > TICK_BUDGET_S);
        let behind = sample.tick_overruns > first_overruns;
        if failed || slow || behind {
            bound = Bound::Measured;
            break;
        }

        healthy_online = healthy_online.max(Some(sample.online));
    }

    let healthy_online = healthy_online?;
    let per = |count: u64| (healthy_online as f64 * HEADROOM / count as f64) as u64;

    Some(LoadMax {
        game: per(games),
        gate: per(gates),
        healthy_online,
        bound,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_use_the_nearest_rank_in_milliseconds() {
        let mut samples: Vec<u32> = (1..=100).rev().map(|ms| ms * 1000).collect();
        let found = percentiles(&mut samples).unwrap();
        assert_eq!(found.count, 100);
        assert_eq!((found.min, found.max), (1.0, 100.0));
        assert_eq!((found.p50, found.p90, found.p99), (50.0, 90.0, 99.0));
        assert_eq!(found.mean, 50.5);
    }

    #[test]
    fn one_sample_is_every_percentile_and_none_is_no_percentiles() {
        let found = percentiles(&mut [2500]).unwrap();
        assert_eq!((found.p50, found.p99, found.max), (2.5, 2.5, 2.5));
        assert_eq!(percentiles(&mut []), None);
    }

    fn sample(online: u64, failed: u64, overruns: f64, p99: f64) -> Sample {
        Sample {
            online,
            failed,
            tick_overruns: Some(overruns),
            tick_p99_s: Some(p99),
            ..Sample::default()
        }
    }

    #[test]
    fn the_last_healthy_sample_before_the_first_failure_sets_the_load() {
        let timeline = [
            sample(100, 0, 0.0, 0.01),
            sample(500, 0, 0.0, 0.03),
            sample(900, 2, 0.0, 0.04),
            sample(800, 2, 0.0, 0.02),
        ];
        let load = suggest_load_max(&timeline, 2, 1).unwrap();
        assert_eq!(load.healthy_online, 500);
        assert_eq!(load.bound, Bound::Measured);
        assert_eq!((load.game, load.gate), (200, 400));
    }

    #[test]
    fn a_tick_over_budget_or_new_overruns_end_the_healthy_stretch() {
        let slow = [sample(100, 0, 0.0, 0.01), sample(300, 0, 0.0, 0.15)];
        assert_eq!(suggest_load_max(&slow, 1, 1).unwrap().healthy_online, 100);

        let behind = [sample(100, 0, 3.0, 0.01), sample(300, 0, 9.0, 0.02)];
        assert_eq!(suggest_load_max(&behind, 1, 1).unwrap().healthy_online, 100);
    }

    #[test]
    fn a_run_that_stays_healthy_gives_a_lower_bound_from_its_peak() {
        let timeline = [sample(100, 0, 0.0, 0.01), sample(400, 0, 0.0, 0.02)];
        let load = suggest_load_max(&timeline, 1, 1).unwrap();
        assert_eq!(load.bound, Bound::LowerBound);
        assert_eq!((load.healthy_online, load.game), (400, 320));
    }

    #[test]
    fn without_games_samples_or_a_healthy_sample_there_is_no_suggestion() {
        assert_eq!(suggest_load_max(&[sample(10, 0, 0.0, 0.0)], 0, 1), None);
        assert_eq!(suggest_load_max(&[], 1, 1), None);
        assert_eq!(suggest_load_max(&[sample(10, 1, 0.0, 0.0)], 1, 1), None);
    }
}
