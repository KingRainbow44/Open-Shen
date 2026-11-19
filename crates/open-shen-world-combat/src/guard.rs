//! HP guards: the ability state piles and godmode.

use open_shen_ecs::prelude::*;
use tracing::warn;

/// Counter that reads true while above zero, as the official `PileBoolValue(OnceTrue)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pile(u16);

impl Pile {
    pub fn push(&mut self) {
        self.0 = self.0.saturating_add(1);
    }

    pub fn pop(&mut self) {
        match self.0.checked_sub(1) {
            Some(count) => self.0 = count,
            None => warn!("popped an HP guard pile that was already empty"),
        }
    }

    pub fn is_set(self) -> bool {
        self.0 > 0
    }
}

/// `invincible` and `lock_hp` are read by the callers that deal damage, never by `change_hp`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct HpGuards {
    pub invincible: Pile,
    pub lock_hp: Pile,
    pub lock_heal: Pile,
    pub limbo: Pile,
    /// The ability property `Actor_HpThresholdRatio`.
    pub hp_threshold_ratio: f32,
}

impl HpGuards {
    /// The hit, fall and attack-by-energy paths deal no damage under either.
    pub fn blocks_damage(&self) -> bool {
        self.invincible.is_set() || self.lock_hp.is_set()
    }
}

/// On the player entity while godmode is on; runtime only, so a relog clears it.
#[derive(Component, Clone, Copy, Debug)]
pub struct GmInvincible;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pile_stays_set_until_every_push_is_popped() {
        let mut pile = Pile::default();
        pile.push();
        pile.push();
        pile.pop();
        assert!(pile.is_set());

        pile.pop();
        assert!(!pile.is_set());
    }

    #[test]
    fn popping_an_empty_pile_stays_zero() {
        let mut pile = Pile::default();
        pile.pop();
        assert_eq!(pile, Pile::default());

        pile.push();
        assert!(pile.is_set());
    }

    #[test]
    fn blocks_damage_reads_invincible_or_lock_hp() {
        let mut guards = HpGuards::default();
        assert!(!guards.blocks_damage());

        guards.lock_heal.push();
        guards.limbo.push();
        assert!(!guards.blocks_damage());

        guards.invincible.push();
        assert!(guards.blocks_damage());
        guards.invincible.pop();
        guards.lock_hp.push();
        assert!(guards.blocks_damage());
    }
}
