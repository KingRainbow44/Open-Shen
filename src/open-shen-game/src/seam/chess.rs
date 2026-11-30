//! With world-play and feature-activity, the chess play's team levels and its settles for 062.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::chess;
use open_shen_types::Uid;
use open_shen_world_play::ChessDungeonSettled;
use open_shen_world_play::multistage::chess::ChessReads;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(ChessReads { level });
    });
    r.on_event(on_settled);
}

fn level(world: &World, uid: Uid) -> Option<u32> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    chess::opening_level(world, player)
}

fn on_settled(world: &mut World, event: &ChessDungeonSettled) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    chess::on_dungeon_settle(world, player, event.dungeon_id, event.success);
}
