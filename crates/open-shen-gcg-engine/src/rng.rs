/// xoshiro256** seeded through SplitMix64, so a seed means the same duel on every build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuelRng {
    state: [u64; 4],
}

impl DuelRng {
    pub fn new(seed: u64) -> Self {
        let mut mix = seed;
        let state = [(); 4].map(|()| split_mix(&mut mix));

        Self { state }
    }

    pub fn next_u64(&mut self) -> u64 {
        let [s0, s1, s2, s3] = &mut self.state;
        let result = s1.wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let shifted = *s1 << 17;
        *s2 ^= *s0;
        *s3 ^= *s1;
        *s1 ^= *s2;
        *s0 ^= *s3;
        *s2 ^= shifted;
        *s3 = s3.rotate_left(45);

        result
    }

    /// Uniform in `0..bound`.
    ///
    /// `bound` must not be 0.
    pub fn below(&mut self, bound: u32) -> u32 {
        let bound = u64::from(bound);
        let zone = u64::MAX - u64::MAX % bound;

        loop {
            let value = self.next_u64();
            if value < zone {
                return u32::try_from(value % bound).expect("below a u32 bound");
            }
        }
    }

    /// Fisher-Yates, last index first.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for last in (1..items.len()).rev() {
            let bound = u32::try_from(last + 1).expect("a duel shuffles fewer than 2^32 cards");
            let pick = self.below(bound) as usize;
            items.swap(last, pick);
        }
    }
}

fn split_mix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut mixed = *state;
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);

    mixed ^ (mixed >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fixed_seed_produces_the_reference_xoshiro_sequence() {
        let mut zero = DuelRng::new(0);
        let mut answer = DuelRng::new(42);

        let zero: Vec<u64> = (0..3).map(|_| zero.next_u64()).collect();
        let answer: Vec<u64> = (0..3).map(|_| answer.next_u64()).collect();

        assert_eq!(
            zero,
            [
                0x99ec_5f36_cb75_f2b4,
                0xbf6e_1f78_4956_452a,
                0x1a5f_849d_4933_e6e0
            ]
        );
        assert_eq!(
            answer,
            [
                0x1578_0b2e_0c2e_c716,
                0x6104_d986_6d11_3a7e,
                0xae17_5332_39e4_99a1
            ]
        );
    }

    #[test]
    fn below_stays_in_range_and_reaches_every_value() {
        let mut rng = DuelRng::new(7);
        let mut seen = [false; 8];

        for _ in 0..400 {
            let value = rng.below(8);
            assert!(value < 8);
            seen[value as usize] = true;
        }

        assert!(seen.iter().all(|seen| *seen));
    }

    #[test]
    fn shuffle_permutes_and_depends_only_on_the_seed() {
        let mut first: Vec<u32> = (0..30).collect();
        let mut second = first.clone();

        DuelRng::new(9).shuffle(&mut first);
        DuelRng::new(9).shuffle(&mut second);

        assert_eq!(first, second);
        assert_ne!(first, (0..30).collect::<Vec<u32>>());
        let mut sorted = first.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..30).collect::<Vec<u32>>());
    }
}
