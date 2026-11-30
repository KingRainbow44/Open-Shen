//! With world-play and feature-activity, a coin collect gallery reads each player's skill choice.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::coin_collect::chosen_skill;
use open_shen_types::Uid;
use open_shen_world_play::gallery::coin_collect::CoinCollectChoice;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(CoinCollectChoice(choice));
    });
}

fn choice(world: &World, uid: Uid, level_id: u32) -> Option<u32> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    chosen_skill(world, player, level_id)
}
