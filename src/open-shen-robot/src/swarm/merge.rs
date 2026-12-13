//! `swarm-merge`: the shards' summaries folded into one, timelines lined up by wall clock.

use crate::swarm::report::Summary;
use crate::swarm::stats::Sample;

/// Adds the shards up and works the timeline and `Load.max` out again over the whole swarm.
///
/// The servers come from the shard that scraped them most.
pub(crate) fn merge_summaries(mut shards: Vec<Summary>) -> Summary {
    shards.sort_by_key(|shard| std::cmp::Reverse(scrapes(shard)));
    let bin_ms = (shards[0].run.sample_every_s * 1000.0) as u64;
    let timelines: Vec<Vec<Sample>> = shards
        .iter_mut()
        .map(|shard| std::mem::take(&mut shard.timeline))
        .collect();

    let mut shards = shards.into_iter();
    let mut merged = shards
        .next()
        .expect("merge_run passes at least one summary");
    let count = timelines.len();
    for shard in shards {
        merged.run.started_at = merged.run.started_at.min(shard.run.started_at.clone());
        merged.run.wall_s = merged.run.wall_s.max(shard.run.wall_s);
        merged.run.swarm_cpu_s += shard.run.swarm_cpu_s;
        merged.merge(shard);
    }

    merged.run.shard = format!("{count} merged");
    merged.timeline = merge_timelines(&timelines, bin_ms);
    merged.derive();

    merged
}

fn scrapes(summary: &Summary) -> u32 {
    summary
        .servers
        .iter()
        .map(|server| server.track.scrapes)
        .sum()
}

/// One sample per `bin_ms` from the earliest sample on, each shard at its latest by then.
///
/// Robot counts add over the shards and the swarm lag is the worst shard's.
/// A shard that sent nothing for a whole bin has stopped: its gauges drop out, its totals stay.
/// Server numbers, which every shard scrapes alike, come from the newest sample.
pub(crate) fn merge_timelines(shards: &[Vec<Sample>], bin_ms: u64) -> Vec<Sample> {
    let times = shards.iter().flatten().map(|sample| sample.at_unix_ms);
    let (Some(first), Some(last)) = (times.clone().min(), times.max()) else {
        return Vec::new();
    };

    let bin_ms = bin_ms.max(1);
    let mut merged = Vec::new();
    let mut at = first / bin_ms * bin_ms;
    loop {
        let latest: Vec<(&Sample, bool)> = shards
            .iter()
            .filter_map(|shard| {
                let sample = shard.iter().rfind(|sample| sample.at_unix_ms <= at)?;
                let stopped = at >= shard.last()?.at_unix_ms + bin_ms;
                Some((sample, !stopped))
            })
            .collect();
        let newest = latest
            .iter()
            .map(|&(sample, _)| sample)
            .max_by_key(|sample| sample.at_unix_ms);
        if let Some(newest) = newest {
            let all = || latest.iter().map(|&(sample, _)| sample);
            let live = || {
                latest
                    .iter()
                    .filter(|&&(_, live)| live)
                    .map(|&(sample, _)| sample)
            };
            let mut sample = Sample { at_unix_ms: at, ..newest.clone() };
            sample.online = live().map(|sample| sample.online).sum();
            sample.attempts = all().map(|sample| sample.attempts).sum();
            sample.failed = all().map(|sample| sample.failed).sum();
            sample.swarm_failed = all().map(|sample| sample.swarm_failed).sum();
            sample.sent = all().map(|sample| sample.sent).sum();
            sample.received = all().map(|sample| sample.received).sum();
            sample.swarm_cpu_s = all().map(|sample| sample.swarm_cpu_s).sum();
            sample.swarm_lag_ms = live().map(|sample| sample.swarm_lag_ms).fold(0.0, f64::max);
            sample.swarm_lagged = live().map(|sample| sample.swarm_lagged).fold(0.0, f64::max);
            merged.push(sample);
        }

        if at >= last {
            return merged;
        }
        at += bin_ms;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(at_unix_ms: u64, online: u64, sent: u64, lag: f64) -> Sample {
        Sample {
            at_unix_ms,
            online,
            attempts: online,
            sent,
            swarm_lag_ms: lag,
            region_online: Some(at_unix_ms as f64),
            ..Sample::default()
        }
    }

    #[test]
    fn shards_add_up_at_each_bin_from_their_latest_sample() {
        let first = vec![
            at(100_000, 10, 1, 1.0),
            at(110_000, 20, 5, 2.0),
            at(120_000, 0, 9, 1.0),
        ];
        let second = vec![at(103_000, 5, 2, 7.0), at(113_000, 15, 4, 3.0)];
        let merged = merge_timelines(&[first, second], 10_000);

        let at_ms: Vec<u64> = merged.iter().map(|sample| sample.at_unix_ms).collect();
        assert_eq!(at_ms, [100_000, 110_000, 120_000]);
        let online: Vec<u64> = merged.iter().map(|sample| sample.online).collect();
        assert_eq!(online, [10, 25, 15]);
        let sent: Vec<u64> = merged.iter().map(|sample| sample.sent).collect();
        assert_eq!(sent, [1, 7, 13]);
        assert_eq!(merged[1].swarm_lag_ms, 7.0);
        assert_eq!(merged[1].region_online, Some(110_000.0));
        assert_eq!(merged[2].region_online, Some(120_000.0));
    }

    #[test]
    fn a_stopped_shard_keeps_its_totals_but_not_its_gauges() {
        let stopped = vec![at(100_000, 10, 4, 9.0), at(110_000, 10, 6, 9.0)];
        let running = vec![
            at(100_000, 5, 1, 1.0),
            at(110_000, 5, 2, 1.0),
            at(120_000, 5, 3, 1.0),
            at(130_000, 5, 4, 1.0),
        ];
        let merged = merge_timelines(&[stopped, running], 10_000);

        let online: Vec<u64> = merged.iter().map(|sample| sample.online).collect();
        assert_eq!(online, [15, 15, 5, 5]);
        let sent: Vec<u64> = merged.iter().map(|sample| sample.sent).collect();
        assert_eq!(sent, [5, 8, 9, 10]);
        assert_eq!(merged[1].swarm_lag_ms, 9.0);
        assert_eq!(merged[2].swarm_lag_ms, 1.0);
    }

    #[test]
    fn no_samples_merge_into_none() {
        assert!(merge_timelines(&[Vec::new(), Vec::new()], 10_000).is_empty());
    }
}
