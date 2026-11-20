use open_shen_ecs::prelude::*;

/// `[game.dungeon]`, inserted by the game; every switch is off by default.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct DungeonConfig {
    /// Stricter than official, which lets the host enter alone while guests wait outside.
    pub single_only_in_co_op: bool,
    /// Stricter than official: the 3.4 server never reads the row's `forbiddenRestart`.
    pub forbid_restart: bool,
}
