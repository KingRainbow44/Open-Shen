//! The open state conds this crate answers for, and the quest conds it asks player-quest.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::{self, CondKey, CondKind, register_cond};
use open_shen_types::{MainQuestId, QuestId};

use crate::{CityId, offering, reputation};

pub(crate) fn register(world: &mut World) {
    register_cond(world, CondKind::CityReputationLevel, city_reputation_level);
    register_cond(world, CondKind::OfferingLevel, offering_level);
}

/// Params are `[offering_id, level]`, official `OPEN_STATE_OFFERING_LEVEL`.
fn offering_level(world: &World, player: Entity, [offering_id, level]: [u32; 2]) -> bool {
    offering::level(world, player, offering_id) >= level
}

/// Params are `[city_id, level]`.
fn city_reputation_level(world: &World, player: Entity, [city, level]: [u32; 2]) -> bool {
    reputation::level(world, player, CityId(city)).is_some_and(|current| current >= level)
}

pub(crate) fn quest_finished(world: &World, player: Entity, quest: QuestId) -> bool {
    let key = CondKey {
        kind: CondKind::QuestFinished,
        params: [quest.0, 0],
    };
    cond::eval(world, player, key)
}

pub(crate) fn parent_quest_finished(world: &World, player: Entity, main: MainQuestId) -> bool {
    let key = CondKey {
        kind: CondKind::MainQuestFinished,
        params: [main.0, 0],
    };
    cond::eval(world, player, key)
}
