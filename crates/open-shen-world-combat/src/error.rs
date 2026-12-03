use open_shen_ecs::prelude::Entity;
use open_shen_types::{LifeState, MonsterId};

use crate::buff::BuffId;

#[derive(Debug, thiserror::Error)]
pub enum CombatError {
    #[error("{0:?} has no fight props")]
    NotACreature(Entity),
    #[error("{0:?} is already {1:?}")]
    SameLifeState(Entity, LifeState),
    #[error("{0:?} is not dead")]
    NotDead(Entity),
    #[error("monster {0} has no row or curve for level {1}")]
    UnknownMonster(MonsterId, u32),
    #[error("buff {0:?} has no row")]
    UnknownBuff(BuffId),
    #[error("buff {0:?} is not of the holder's type")]
    WrongBuffType(BuffId),
    #[error("{0:?} has no player with a game clock")]
    NoPlayerClock(Entity),
    #[error("creature buffs are off ([game.combat] creature_buffs)")]
    CreatureBuffsOff,
}
