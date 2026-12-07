#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskStep {
    Add(u64),
    Sub(u64),
    Xor(u64),
}

/// A value obfuscation chain, `[mask = "(value - 49379) ^ 11523"]` in Starlight-Protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mask(&'static [MaskStep]);

impl Mask {
    pub const fn new(steps: &'static [MaskStep]) -> Self {
        Self(steps)
    }

    /// Real value to wire value, steps left to right, wrapping.
    pub const fn encode(self, real: u64) -> u64 {
        let mut value = real;
        let mut index = 0;
        while index < self.0.len() {
            value = match self.0[index] {
                MaskStep::Add(operand) => value.wrapping_add(operand),
                MaskStep::Sub(operand) => value.wrapping_sub(operand),
                MaskStep::Xor(operand) => value ^ operand,
            };
            index += 1;
        }

        value
    }

    /// Wire value to real value, inverse steps right to left, wrapping.
    pub const fn decode(self, wire: u64) -> u64 {
        let mut value = wire;
        let mut index = self.0.len();
        while index > 0 {
            index -= 1;
            value = match self.0[index] {
                MaskStep::Add(operand) => value.wrapping_sub(operand),
                MaskStep::Sub(operand) => value.wrapping_add(operand),
                MaskStep::Xor(operand) => value ^ operand,
            };
        }

        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLES: [u64; 6] = [0, 1, 49379, 0xffff_ffff, 1 << 40, u64::MAX];

    #[test]
    fn mask_decode_inverts_encode_for_every_step_order() {
        const STEPS: [MaskStep; 3] = [MaskStep::Add(7), MaskStep::Sub(555), MaskStep::Xor(0x5a5a)];
        const ORDERS: [[MaskStep; 3]; 6] = [
            [STEPS[0], STEPS[1], STEPS[2]],
            [STEPS[0], STEPS[2], STEPS[1]],
            [STEPS[1], STEPS[0], STEPS[2]],
            [STEPS[1], STEPS[2], STEPS[0]],
            [STEPS[2], STEPS[0], STEPS[1]],
            [STEPS[2], STEPS[1], STEPS[0]],
        ];
        for order in &ORDERS {
            let mask = Mask::new(order);
            for real in SAMPLES {
                assert_eq!(mask.decode(mask.encode(real)), real, "{order:?} on {real}");
            }
        }

        let identity = Mask::new(&[]);
        assert_eq!(identity.encode(42), 42);
    }

    #[test]
    fn mask_with_a_negative_operand_round_trips() {
        const MASK: Mask = Mask::new(&[MaskStep::Add(-123i64 as u64), MaskStep::Xor(9)]);
        assert_eq!(MASK.encode(123), 9);

        for real in SAMPLES {
            assert_eq!(MASK.decode(MASK.encode(real)), real);
        }
    }

    #[test]
    fn mask_on_i32_matches_32_bit_wrapping_arithmetic() {
        const MASK: Mask = Mask::new(&[MaskStep::Sub(49379), MaskStep::Xor(11523)]);
        for real in [0i32, 1, -1, 49379, i32::MAX, i32::MIN] {
            let expected = real.wrapping_sub(49379) ^ 11523;
            let wire = MASK.encode(real as u64) as i32;
            assert_eq!(wire, expected, "real {real}");
            assert_eq!(MASK.decode(wire as u64) as i32, real);
            assert_eq!(MASK.decode(wire as u32 as u64) as i32, real);
        }
    }

    #[test]
    fn mask_matches_the_enter_scene_done_rsp_token_formula() {
        const TOKEN: Mask = Mask::new(&[MaskStep::Xor(49009), MaskStep::Sub(34315)]);
        const RETCODE: Mask = Mask::new(&[MaskStep::Xor(27936), MaskStep::Sub(48812)]);
        assert_eq!(TOKEN.encode(1000) as i32, 13966);
        assert_eq!(TOKEN.decode(13966) as i32, 1000);
        assert_eq!(RETCODE.encode(0) as i32, -20876);
    }
}
