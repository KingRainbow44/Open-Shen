//! With world-play and feature-activity, 051's `FleurFairReads` and its dungeon's end for 062.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::dungeon_context::opening_of_type;
use open_shen_feature_activity::fleur_fair::{
    DungeonFinish, dungeon_finished, dungeon_won, latest_dungeon_section,
};
use open_shen_resources::NewActivityType;
use open_shen_types::{RewardId, Uid};
use open_shen_world_play::multistage::fleur_fair::FleurFairReads;
use open_shen_world_play::{FleurFairDungeonFinished, FleurFairDungeonWon};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(FleurFairReads { section });
    });
    r.on_event(on_finished);
    r.on_event(on_won);
}

fn section(world: &World, uid: Uid) -> Option<(u32, u32)> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    let (activity, _) = opening_of_type(world, player, NewActivityType::FleurFair)?;

    Some((activity.0, latest_dungeon_section(world, player)))
}

fn on_finished(world: &mut World, event: &FleurFairDungeonFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let finish = DungeonFinish {
        success: event.success,
        gallery_cost_s: event.gallery_cost_s,
        boss_cost_s: event.boss_cost_s,
        min_energy: event.min_energy,
        gallery_ids: event.gallery_ids.clone(),
        uid_values: event.uid_values.clone(),
        buff_num: event.buff_num,
    };
    dungeon_finished(world, player, &finish);
}

fn on_won(world: &mut World, event: &FleurFairDungeonWon) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    dungeon_won(world, player, RewardId(event.reward_id));
}
