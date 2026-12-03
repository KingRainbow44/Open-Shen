use open_shen_ecs::prelude::*;

/// The `[game.combat]` switches this crate reads.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombatConfig {
    /// The official `is_abyss_kill_limbo_monster`: abyss damage ignores a monster's limbo.
    pub abyss_kill_limbo_monster: bool,
    /// Monster and gadget server buffs, off as official 3.4 never enables `CreatureBuffComp`.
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
