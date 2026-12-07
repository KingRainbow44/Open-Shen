use open_shen_ecs::prelude::*;

/// The `[game.combat]` switches this crate reads.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombatConfig {
    /// Abyss damage ignores a monster's limbo.
    pub abyss_kill_limbo_monster: bool,
    /// Monster and gadget server buffs. Off by default, as in 3.4.
    pub creature_buffs: bool,
}

impl Default for CombatConfig {
    fn default() -> Self {
        Self {
            abyss_kill_limbo_monster: true,
            creature_buffs: false,
        }
    }
}
