use open_shen_ecs::prelude::*;

/// `[game.quest]`, inserted by the game.
///
/// Every switch is off by default.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct QuestConfig {
    /// Stricter than the client data: a cond kind with no case does not hold.
    pub strict_unsupported_cond: bool,
}
