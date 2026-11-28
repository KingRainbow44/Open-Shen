use open_shen_ecs::prelude::*;

/// `[game.quest]`, inserted by the game; every switch is off by default.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct QuestConfig {
    /// Stricter than official, whose `checkCond` holds a cond kind it has no case for.
    pub strict_unsupported_cond: bool,
}
