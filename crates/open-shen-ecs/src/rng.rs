use std::ops::RangeInclusive;

use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg64Mcg;

use crate::prelude::*;

#[derive(Resource, Debug)]
pub struct WorldRng(Pcg64Mcg);

impl WorldRng {
    pub fn from_seed(seed: u64) -> Self {
        Self(Pcg64Mcg::seed_from_u64(seed))
    }

    pub fn next_u32(&mut self) -> u32 {
        self.0.next_u32()
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0.next_u64()
    }

    /// Unbiased value in `0..bound` (widening multiply with rejection).
    ///
    /// 0 when `bound` is 0.
    pub fn below(&mut self, bound: u32) -> u32 {
        let value = self.below_u64(u64::from(bound));
        u32::try_from(value).expect("below_u64 stays under a u32 bound")
    }

    /// Panics when `start > end`, like `rand`'s `random_range`.
    pub fn range(&mut self, range: RangeInclusive<u32>) -> u32 {
        let (start, end) = range.into_inner();
        assert!(
            start <= end,
            "WorldRng::range on an empty range {start}..={end}"
        );
        let span = u64::from(end - start) + 1;
        let offset = self.below_u64(span);

        start + u32::try_from(offset).expect("offset stays under end - start + 1")
    }

    /// False when `denominator` is 0.
    pub fn chance(&mut self, numerator: u32, denominator: u32) -> bool {
        denominator != 0 && self.below(denominator) < numerator
    }

    /// `None` when every weight is 0.
    ///
    /// A zero-weight item is never picked.
    pub fn pick_weighted<'a, T>(&mut self, items: &'a [(T, u32)]) -> Option<&'a T> {
        let total: u64 = items.iter().map(|(_, weight)| u64::from(*weight)).sum();
        let mut roll = self.below_u64(total);
        for (item, weight) in items {
            let weight = u64::from(*weight);
            if roll < weight {
                return Some(item);
            }
            roll -= weight;
        }

        None
    }

    fn below_u64(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            return 0;
        }

        let threshold = bound.wrapping_neg() % bound;
        loop {
            let value = self.next_u64();
            // `wrapping_mul` is the low half of the widening product.
            if value.wrapping_mul(bound) >= threshold {
                let high = (u128::from(value) * u128::from(bound)) >> 64;
                return u64::try_from(high).expect("the high half of a u64 product fits a u64");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_repeats_the_same_sequence() {
        let mut first = WorldRng::from_seed(42);
        let mut second = WorldRng::from_seed(42);
        let mut other = WorldRng::from_seed(43);
        let a: Vec<u64> = (0..16).map(|_| first.next_u64()).collect();
        let b: Vec<u64> = (0..16).map(|_| second.next_u64()).collect();
        let c: Vec<u64> = (0..16).map(|_| other.next_u64()).collect();
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(first.below(1000), second.below(1000));
    }

    #[test]
    fn below_stays_under_its_bound_and_reaches_every_value() {
        let mut rng = WorldRng::from_seed(7);
        let mut seen = [false; 7];
        for _ in 0..1000 {
            let value = rng.below(7);
            assert!(value < 7);
            seen[value as usize] = true;
        }

        assert!(seen.iter().all(|hit| *hit));
        assert_eq!(rng.below(0), 0);
        assert_eq!(rng.below(1), 0);
        assert!(rng.below(u32::MAX) < u32::MAX);
    }

    #[test]
    fn range_stays_inside_its_inclusive_bounds() {
        let mut rng = WorldRng::from_seed(3);
        for _ in 0..200 {
            let value = rng.range(10..=12);
            assert!((10..=12).contains(&value));
        }

        assert_eq!(rng.range(5..=5), 5);
        let _ = rng.range(0..=u32::MAX);
    }

    #[test]
    #[should_panic(expected = "empty range")]
    fn range_panics_on_an_empty_range() {
        // The empty range is the case under test.
        #[allow(clippy::reversed_empty_ranges)]
        let empty = 9..=4;
        WorldRng::from_seed(3).range(empty);
    }

    #[test]
    fn chance_respects_its_extremes() {
        let mut rng = WorldRng::from_seed(11);
        for _ in 0..100 {
            assert!(rng.chance(5, 5));
            assert!(!rng.chance(0, 5));
            assert!(!rng.chance(1, 0));
        }
    }

    #[test]
    fn pick_weighted_never_returns_a_zero_weight_item() {
        let mut rng = WorldRng::from_seed(1);
        let items = [
            ("never", 0),
            ("rare", 1),
            ("never either", 0),
            ("common", 9),
        ];
        let mut seen_rare = false;
        for _ in 0..1000 {
            let picked = *rng.pick_weighted(&items).unwrap();
            assert!(picked == "rare" || picked == "common", "picked {picked}");
            seen_rare |= picked == "rare";
        }

        assert!(seen_rare);
        assert_eq!(rng.pick_weighted::<&str>(&[]), None);
        assert_eq!(rng.pick_weighted(&[("zero", 0)]), None);
        let heavy = [("a", u32::MAX), ("b", u32::MAX)];
        assert!(rng.pick_weighted(&heavy).is_some());
    }
}
