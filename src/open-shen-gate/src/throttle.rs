use std::sync::atomic::{AtomicU32, Ordering};

/// The house power-of-two gate for a log line on a path the client can hammer.
pub(crate) struct Throttle(AtomicU32);

impl Throttle {
    pub const fn new() -> Self {
        Self(AtomicU32::new(0))
    }

    /// The running count when this hit should log: the 1st, 2nd, 4th, 8th and so on.
    pub fn hit(&self) -> Option<u32> {
        let count = self.0.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        (count == 1 || count.is_power_of_two()).then_some(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_throttle_logs_on_powers_of_two() {
        let throttle = Throttle::new();
        let logged: Vec<u32> = (0..9).filter_map(|_| throttle.hit()).collect();
        assert_eq!(logged, [1, 2, 4, 8]);
    }
}
