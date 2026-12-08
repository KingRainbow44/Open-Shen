use open_shen_ecs::prelude::*;

/// `[game.dungeon]`, inserted by the game.
///
/// Every switch is off by default.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct DungeonConfig {
    /// A lone host may not enter, which also gates 7.2's forbid MP type.
    pub single_only_in_co_op: bool,
    /// Honours the row's `forbiddenRestart`, which the 3.4 server never reads.
    pub forbid_restart: bool,
    /// Replaces only an unanswered entry, where official replaces any unfinished one.
    pub refuse_unfinished_entry: bool,
}
