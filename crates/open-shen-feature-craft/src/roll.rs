//! The random draws official craft code takes from `std`, over `WorldRng`.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_types::{ItemCount, ItemId};

/// Uniform in `[0, 1)` from the top 53 bits.
pub(crate) fn unit(rng: &mut WorldRng) -> f64 {
    (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64
}

/// `std::binomial_distribution(trials, probability)`, one draw per trial.
pub(crate) fn binomial(rng: &mut WorldRng, trials: u32, probability: f64) -> u32 {
    if probability <= 0.0 {
        return 0;
    }
    if probability >= 1.0 {
        return trials;
    }
    (0..trials).filter(|_| unit(rng) < probability).count() as u32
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
}
