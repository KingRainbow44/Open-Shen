use open_shen_ecs::prelude::*;
use open_shen_types::{QuestId, Uid};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameTimeChanged {
    pub owner: Uid,
    pub minutes: u64,
}

impl Event for GameTimeChanged {}

/// Hour timer only: a time jump emits `GameTimeChanged` alone, as official `forceSetGameTime`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameHourPassed {
    pub owner: Uid,
    pub hour: u32,
}

impl Event for GameHourPassed {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeftQuestSceneRange {
    pub uid: Uid,
    pub quest: QuestId,
}

impl Event for LeftQuestSceneRange {}

/// Emitted only with `[game.world.speed_check] kick` on; the game kicks the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedKick {
    pub uid: Uid,
}

impl Event for SpeedKick {}

/// A player spawned into a world whose four peers are taken; the game kicks the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldFullKick {
    pub uid: Uid,
}

impl Event for WorldFullKick {}
