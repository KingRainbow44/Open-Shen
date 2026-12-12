//! Which scenario each robot runs, which shard drives it and when it starts.

use std::str::FromStr;

use serde::Serialize;
use tokio::time::Duration;

pub(crate) const COOP_GROUP: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Scenario {
    Idle,
    Walk,
    Fight,
    Coop4,
}

impl Scenario {
    pub const ALL: [Self; 4] = [Self::Idle, Self::Walk, Self::Fight, Self::Coop4];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Walk => "walk",
            Self::Fight => "fight",
            Self::Coop4 => "coop4",
        }
    }

    /// Robots per plan unit: a co-op group joins one world together.
    const fn unit(self) -> u32 {
        match self {
            Self::Coop4 => COOP_GROUP,
            _ => 1,
        }
    }
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub(crate) enum PlanError {
    #[error("mix `{0}`: expected `scenario=weight`, scenarios idle, walk, fight and coop4")]
    Mix(String),
    #[error("mix has no weight above 0")]
    EmptyMix,
    #[error("ramp `{0}`: expected `<count>/s` or `<count>/m` above 0")]
    Ramp(String),
    #[error("shard `{0}`: expected `i/n` with 1 <= i <= n")]
    Shard(String),
    #[error("duration `{0}`: expected a number and s, m or h, as in `90s` or `15m`")]
    Duration(String),
    #[error("prefix `{0}`: must start with `{SWARM_MARKER}` and hold only a-z, 0-9, `-` and `_`")]
    Prefix(String),
}

/// Every robot account starts with it, so a swarm can't log into a real player's account.
pub(crate) const SWARM_MARKER: &str = "swarm";

pub(crate) fn check_prefix(prefix: &str) -> Result<(), PlanError> {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
    if prefix.starts_with(SWARM_MARKER) && prefix.chars().all(allowed) {
        return Ok(());
    }

    Err(PlanError::Prefix(prefix.to_owned()))
}

/// `90s`, `15m` or `1h`.
pub(crate) fn parse_duration(text: &str) -> Result<Duration, PlanError> {
    let bad = || PlanError::Duration(text.to_owned());
    let text = text.trim();
    let split = text.len().checked_sub(1).ok_or_else(bad)?;
    let (count, unit) = text.split_at_checked(split).ok_or_else(bad)?;
    let count: u64 = count.parse().map_err(|_| bad())?;
    let seconds = match unit {
        "s" => count,
        "m" => count * 60,
        "h" => count * 3600,
        _ => return Err(bad()),
    };

    Ok(Duration::from_secs(seconds))
}

/// Relative weights of the scenarios, as in `idle=50,walk=30,fight=10,coop4=10`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mix {
    weights: Vec<(Scenario, u32)>,
}

impl FromStr for Mix {
    type Err = PlanError;

    fn from_str(text: &str) -> Result<Self, PlanError> {
        let mut weights = Vec::new();

        for part in text
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
        {
            let bad = || PlanError::Mix(part.to_owned());
            let (name, weight) = part.split_once('=').ok_or_else(bad)?;
            let scenario = Scenario::ALL
                .into_iter()
                .find(|scenario| scenario.label() == name.trim())
                .ok_or_else(bad)?;
            let weight = weight.trim().parse().map_err(|_| bad())?;
            weights.push((scenario, weight));
        }

        if weights.iter().all(|&(_, weight)| weight == 0) {
            return Err(PlanError::EmptyMix);
        }

        Ok(Self { weights })
    }
}

/// Logins started per second, from `10/s` or `600/m`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ramp {
    per_second: f64,
}

impl FromStr for Ramp {
    type Err = PlanError;

    fn from_str(text: &str) -> Result<Self, PlanError> {
        let bad = || PlanError::Ramp(text.to_owned());
        let (count, unit) = text.trim().split_once('/').ok_or_else(bad)?;
        let count: f64 = count.trim().parse().map_err(|_| bad())?;
        let per_second = match unit.trim() {
            "s" => count,
            "m" => count / 60.0,
            _ => return Err(bad()),
        };
        if !(per_second.is_finite() && per_second > 0.0) {
            return Err(bad());
        }

        Ok(Self { per_second })
    }
}

impl Ramp {
    /// The rate one of `shards` swarm processes runs at, so their sum is this one.
    pub fn split(self, shards: u32) -> Self {
        Self { per_second: self.per_second / f64::from(shards) }
    }

    /// When the robot at `position` in its shard's order starts, from the swarm's start.
    pub fn start_of(self, position: usize) -> Duration {
        Duration::from_secs_f64(position as f64 / self.per_second)
    }

    /// How long the last of `count` robots waits for its turn.
    pub fn length(self, count: usize) -> Duration {
        self.start_of(count.saturating_sub(1))
    }
}

/// The `i`-th of `n` swarm processes, counted from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shard {
    pub index: u32,
    pub count: u32,
}

#[cfg(test)]
impl Shard {
    pub const WHOLE: Self = Self { index: 1, count: 1 };
}

impl FromStr for Shard {
    type Err = PlanError;

    fn from_str(text: &str) -> Result<Self, PlanError> {
        let bad = || PlanError::Shard(text.to_owned());
        let (index, count) = text.trim().split_once('/').ok_or_else(bad)?;
        let index: u32 = index.trim().parse().map_err(|_| bad())?;
        let count: u32 = count.trim().parse().map_err(|_| bad())?;
        if index == 0 || index > count {
            return Err(bad());
        }

        Ok(Self { index, count })
    }
}

/// A co-op group across the whole swarm, and this robot's place in it. Member 0 hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Seat {
    pub group: u32,
    pub member: u32,
}

/// One robot: its number across every shard names its account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    pub index: u32,
    pub scenario: Scenario,
    pub seat: Option<Seat>,
}

/// The robots `shard` drives out of `clients` across the swarm, in start order.
///
/// Scenarios interleave by weight, so every point of the ramp carries the whole mix.
/// Every shard runs the whole mix, and a co-op group lands in one shard, as its members
/// coordinate in process.
pub(crate) fn plan(clients: u32, mix: &Mix, shard: Shard) -> Vec<Slot> {
    let units = unit_counts(clients, mix);
    let mut current: Vec<i64> = vec![0; units.len()];
    let total: i64 = units.iter().map(|&(_, count)| i64::from(count)).sum();
    let mut left: Vec<u32> = units.iter().map(|&(_, count)| count).collect();

    let mut slots = Vec::new();
    let (mut index, mut group) = (0, 0);

    // Smooth weighted round robin over the units still left, so the order stays interleaved.
    for _ in 0..total {
        let mut best = None;
        for (at, &(_, count)) in units.iter().enumerate() {
            if left[at] == 0 {
                continue;
            }
            current[at] += i64::from(count);
            if best.is_none_or(|best: usize| current[at] > current[best]) {
                best = Some(at);
            }
        }

        let best = best.expect("a unit is left while the loop runs");
        current[best] -= total;
        left[best] -= 1;

        let scenario = units[best].0;
        // Each scenario's units go round the shards, so every shard runs the whole mix.
        let taken = units[best].1 - left[best] - 1;
        let mine = taken % shard.count == shard.index - 1;
        for member in 0..scenario.unit() {
            let seat = (scenario == Scenario::Coop4).then_some(Seat { group, member });
            if mine {
                slots.push(Slot { index, scenario, seat });
            }
            index += 1;
        }

        if scenario == Scenario::Coop4 {
            group += 1;
        }
    }

    slots
}

/// Units per scenario by largest remainder. Robots too few for a whole co-op group idle.
fn unit_counts(clients: u32, mix: &Mix) -> Vec<(Scenario, u32)> {
    let total: u64 = mix
        .weights
        .iter()
        .map(|&(_, weight)| u64::from(weight))
        .sum();
    let mut counts: Vec<(Scenario, u32, u64)> = Vec::new();

    for &(scenario, weight) in &mix.weights {
        let share = u64::from(clients) * u64::from(weight);
        let whole = u32::try_from(share / total).expect("a share is at most `clients`");
        counts.push((scenario, whole, share % total));
    }

    let assigned: u32 = counts.iter().map(|&(_, count, _)| count).sum();
    let mut by_remainder: Vec<usize> = (0..counts.len()).collect();
    by_remainder.sort_by_key(|&at| std::cmp::Reverse(counts[at].2));
    for &at in by_remainder.iter().take((clients - assigned) as usize) {
        counts[at].1 += 1;
    }

    let mut units = Vec::new();
    let mut spare = 0;
    for (scenario, count, _) in counts {
        spare += count % scenario.unit();
        units.push((scenario, count / scenario.unit()));
    }

    match units
        .iter_mut()
        .find(|(scenario, _)| *scenario == Scenario::Idle)
    {
        Some((_, idle)) => *idle += spare,
        None => units.push((Scenario::Idle, spare)),
    }
    units.retain(|&(_, count)| count > 0);

    units
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(slots: &[Slot], scenario: Scenario) -> usize {
        slots
            .iter()
            .filter(|slot| slot.scenario == scenario)
            .count()
    }

    fn mix(text: &str) -> Mix {
        text.parse().unwrap()
    }

    #[test]
    fn a_mix_reads_scenario_weights_and_refuses_unknown_names() {
        let parsed = mix("idle=5, walk=3,coop4=2");
        let expected = vec![
            (Scenario::Idle, 5),
            (Scenario::Walk, 3),
            (Scenario::Coop4, 2),
        ];
        assert_eq!(parsed.weights, expected);
        assert!(matches!("run=1".parse::<Mix>(), Err(PlanError::Mix(_))));
        assert_eq!("idle=0".parse::<Mix>(), Err(PlanError::EmptyMix));
    }

    #[test]
    fn a_ramp_reads_per_second_and_per_minute_rates() {
        let ramp: Ramp = "10/s".parse().unwrap();
        assert_eq!(ramp.start_of(0), Duration::ZERO);
        assert_eq!(ramp.start_of(25), Duration::from_millis(2500));
        assert_eq!(ramp.length(101), Duration::from_secs(10));

        let per_minute: Ramp = "120/m".parse().unwrap();
        assert_eq!(per_minute.start_of(4), Duration::from_secs(2));
        assert!("0/s".parse::<Ramp>().is_err());
        assert!("10/h".parse::<Ramp>().is_err());
    }

    #[test]
    fn shards_split_the_ramp_so_their_sum_is_the_whole_rate() {
        let ramp: Ramp = "40/s".parse().unwrap();
        assert_eq!(ramp.split(4).start_of(10), Duration::from_secs(1));
    }

    #[test]
    fn durations_read_seconds_minutes_and_hours() {
        assert_eq!(parse_duration("90s"), Ok(Duration::from_secs(90)));
        assert_eq!(parse_duration("15m"), Ok(Duration::from_secs(900)));
        assert_eq!(parse_duration("1h"), Ok(Duration::from_secs(3600)));
        assert!(parse_duration("15").is_err());
        assert!(parse_duration("m").is_err());
        assert!(parse_duration("").is_err());
    }

    #[test]
    fn a_prefix_must_carry_the_swarm_marker() {
        for good in ["swarm", "swarm-eu", "swarm_2"] {
            assert_eq!(check_prefix(good), Ok(()), "{good}");
        }
        for bad in [
            "", "bob", "admin", "test", "Swarm", "swar", "xswarm", "swarm eu", "swarm.1",
        ] {
            assert!(check_prefix(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_shard_counts_from_one() {
        assert_eq!("2/3".parse(), Ok(Shard { index: 2, count: 3 }));
        assert!("0/3".parse::<Shard>().is_err());
        assert!("4/3".parse::<Shard>().is_err());
    }

    #[test]
    fn the_plan_gives_each_scenario_its_share_and_numbers_robots_from_zero() {
        let slots = plan(100, &mix("idle=50,walk=30,fight=12,coop4=8"), Shard::WHOLE);
        assert_eq!(slots.len(), 100);
        let indices: Vec<u32> = slots.iter().map(|slot| slot.index).collect();
        assert_eq!(indices, (0..100).collect::<Vec<_>>());
        assert_eq!(count(&slots, Scenario::Idle), 50);
        assert_eq!(count(&slots, Scenario::Walk), 30);
        assert_eq!(count(&slots, Scenario::Fight), 12);
        assert_eq!(count(&slots, Scenario::Coop4), 8);
    }

    #[test]
    fn the_plan_interleaves_scenarios_instead_of_running_them_in_blocks() {
        let slots = plan(10, &mix("idle=1,walk=1"), Shard::WHOLE);
        let first: Vec<Scenario> = slots.iter().take(4).map(|slot| slot.scenario).collect();
        assert_eq!(
            first,
            [
                Scenario::Idle,
                Scenario::Walk,
                Scenario::Idle,
                Scenario::Walk
            ]
        );
    }

    #[test]
    fn co_op_robots_come_in_whole_groups_with_the_host_first_and_the_rest_idle() {
        let slots = plan(10, &mix("coop4=1"), Shard::WHOLE);
        assert_eq!(count(&slots, Scenario::Coop4), 8);
        assert_eq!(count(&slots, Scenario::Idle), 2);

        let seats: Vec<Seat> = slots.iter().filter_map(|slot| slot.seat).collect();
        let first: Vec<(u32, u32)> = seats[..4].iter().map(|s| (s.group, s.member)).collect();
        assert_eq!(first, [(0, 0), (0, 1), (0, 2), (0, 3)]);
        assert_eq!(seats[4], Seat { group: 1, member: 0 });
    }

    #[test]
    fn every_shard_runs_every_scenario_of_the_mix() {
        let mix = mix("idle=1,walk=1");
        for index in 1..=2 {
            let shard = plan(8, &mix, Shard { index, count: 2 });
            assert_eq!(count(&shard, Scenario::Idle), 2, "shard {index}");
            assert_eq!(count(&shard, Scenario::Walk), 2, "shard {index}");
        }
    }

    #[test]
    fn shards_cover_every_robot_once_and_keep_each_group_together() {
        let mix = mix("idle=3,walk=2,fight=1,coop4=4");
        let whole = plan(103, &mix, Shard::WHOLE);
        let mut seen: Vec<Slot> = (1..=3)
            .flat_map(|index| plan(103, &mix, Shard { index, count: 3 }))
            .collect();
        seen.sort_by_key(|slot| slot.index);
        assert_eq!(seen, whole);

        for index in 1..=3 {
            let shard = plan(103, &mix, Shard { index, count: 3 });
            for slot in shard.iter().filter(|slot| slot.seat.is_some()) {
                let group = slot.seat.unwrap().group;
                let members = shard
                    .iter()
                    .filter(|other| other.seat.is_some_and(|seat| seat.group == group))
                    .count();
                assert_eq!(members, COOP_GROUP as usize);
            }
        }
    }
}
