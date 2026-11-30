//! With world-play and feature-activity, the chess play's team levels, settles, leavers and
//! dungeon matches for 062.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::chess;
use open_shen_feature_match::request::ChessMatchCheck;
use open_shen_types::Uid;
use open_shen_world_play::multistage::chess::ChessReads;
use open_shen_world_play::{ChessDungeonSettled, ChessPlayLeft};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(ChessReads { level });
        world.insert_resource(ChessMatchCheck {
            check: Some(chess::check_match_dungeon),
        });
    });
    r.on_event(on_settled);
    r.on_event(on_left);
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

fn on_left(world: &mut World, event: &ChessPlayLeft) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        chess::deal_punish(world, player);
    }
}
