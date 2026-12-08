//! With world-play and feature-activity, the Irodori chess settle's level record.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::irodori::chess_dungeon_settled;
use open_shen_types::Uid;
use open_shen_world_play::multistage::irodori_chess::{IrodoriChessContext, IrodoriChessRecord};

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(IrodoriChessRecord { settle });
    });
}

fn settle(world: &mut World, uid: Uid, context: &IrodoriChessContext, score: u32) -> Option<bool> {
    let player = world.resource::<PlayerIndex>().get(uid)?;

    chess_dungeon_settled(world, player, context.level_id, context.is_hard_map, score)
}
