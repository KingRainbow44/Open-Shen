//! With world-play and feature-activity, 051's `FleurFairReads` from 062's opening fleur fair.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::dungeon_context::opening_of_type;
use open_shen_feature_activity::fleur_fair::latest_dungeon_section;
use open_shen_resources::NewActivityType;
use open_shen_types::Uid;
use open_shen_world_play::multistage::fleur_fair::FleurFairReads;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(FleurFairReads { section });
    });
}

fn section(world: &World, uid: Uid) -> Option<(u32, u32)> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    let (activity, _) = opening_of_type(world, player, NewActivityType::FleurFair)?;

    Some((activity.0, latest_dungeon_section(world, player)))
}
