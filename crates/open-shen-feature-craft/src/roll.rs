//! The random draws official craft code takes from `std`, over `WorldRng`.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_types::{ItemCount, ItemId};

/// Uniform in `[0, 1)` from the top 53 bits.
pub(crate) fn unit(rng: &mut WorldRng) -> f64 {
    (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64
}

/// Above the largest 7.2 stack limit (1,000,000), so any count a bag can pay for draws exactly.
const EXACT_TRIALS: u32 = 1 << 20;

/// `std::binomial_distribution(trials, probability)`, normal past `EXACT_TRIALS` trials.
pub(crate) fn binomial(rng: &mut WorldRng, trials: u32, probability: f64) -> u32 {
    if probability <= 0.0 {
        return 0;
    }
    if probability >= 1.0 {
        return trials;
    }
    if trials <= EXACT_TRIALS {
        return (0..trials).filter(|_| unit(rng) < probability).count() as u32;
    }

    let mean = f64::from(trials) * probability;
    let deviation = (mean * (1.0 - probability)).sqrt();
    let draw = mean + deviation * standard_normal(rng);

    draw.round().clamp(0.0, f64::from(trials)) as u32
}

/// Box-Muller; `1 - unit` keeps the log off zero.
fn standard_normal(rng: &mut WorldRng) -> f64 {
    let radius = (-2.0 * (1.0 - unit(rng)).ln()).sqrt();
    radius * (std::f64::consts::TAU * unit(rng)).cos()
}

/// Adds saturating, as official `SAFE_ADD` into an item map.
pub(crate) fn add(map: &mut BTreeMap<ItemId, u32>, item: ItemId, count: u32) {
    let held = map.entry(item).or_default();
    *held = held.saturating_add(count);
}

/// Zero counts dropped, in item id order.
pub(crate) fn lines(map: &BTreeMap<ItemId, u32>) -> Vec<ItemCount> {
    map.iter()
        .filter(|(_, count)| **count > 0)
        .map(|(&item, &count)| ItemCount { item, count })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binomial_takes_every_trial_at_certainty_and_none_at_zero() {
        let mut rng = WorldRng::from_seed(7);

        assert_eq!(binomial(&mut rng, 25, 1.0), 25);
        assert_eq!(binomial(&mut rng, 25, 0.0), 0);
        let half = binomial(&mut rng, 10_000, 0.5);
        assert!((4_500..5_500).contains(&half), "{half}");
    }

    #[test]
    fn binomial_over_u32_max_trials_answers_near_the_mean() {
        let mut rng = WorldRng::from_seed(7);

        let half = binomial(&mut rng, u32::MAX, 0.5);

        let mean = u32::MAX / 2;
        assert!(half.abs_diff(mean) < 1_000_000, "{half}");
    }
}
