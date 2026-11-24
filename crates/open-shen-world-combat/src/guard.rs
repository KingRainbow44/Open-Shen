//! HP guards: the ability state piles and godmode.

use open_shen_ecs::prelude::*;

/// The slot a writer owns, numbered as official `PileBoolValue::set(idx, value)` numbers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PileSlot {
    /// Entity configs, scripts, GM and the `LockHP` and `NoHeal` ability states share it.
    Base = 0,
    /// The `Invincible` ability state.
    InvincibleState = 1,
}

/// Official `PileBoolValue(OnceTrue)`: set while any slot is; a slot set twice clears at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pile(u8);

impl Pile {
    pub fn set(&mut self, slot: PileSlot, on: bool) {
        let bit = 1 << slot as u8;
        if on {
            self.0 |= bit;
        } else {
            self.0 &= !bit;
        }
    }

    pub fn is_set(self) -> bool {
        self.0 != 0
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

/// On the player entity while godmode is on; saved with the player (`persist::GM_INVINCIBLE`).
#[derive(Component, Clone, Copy, Debug)]
pub struct GmInvincible;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pile_is_set_while_any_slot_is() {
        let mut pile = Pile::default();
        pile.set(PileSlot::Base, true);
        pile.set(PileSlot::InvincibleState, true);
        pile.set(PileSlot::Base, false);
        assert!(pile.is_set());

        pile.set(PileSlot::InvincibleState, false);
        assert!(!pile.is_set());
    }

    #[test]
    fn a_slot_set_twice_clears_at_once_as_official() {
        let mut pile = Pile::default();
        pile.set(PileSlot::Base, true);
        pile.set(PileSlot::Base, true);
        pile.set(PileSlot::Base, false);
        assert!(!pile.is_set());

        pile.set(PileSlot::InvincibleState, false);
        assert_eq!(pile, Pile::default());
    }

    #[test]
    fn blocks_damage_reads_invincible_or_lock_hp() {
        let mut guards = HpGuards::default();
        assert!(!guards.blocks_damage());

        guards.lock_heal.set(PileSlot::Base, true);
        guards.limbo.set(PileSlot::Base, true);
        assert!(!guards.blocks_damage());

        guards.invincible.set(PileSlot::InvincibleState, true);
        assert!(guards.blocks_damage());
        guards.invincible.set(PileSlot::InvincibleState, false);
        guards.lock_hp.set(PileSlot::Base, true);
        assert!(guards.blocks_damage());
    }
}
