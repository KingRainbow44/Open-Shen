//! With world-play and feature-activity, the chess play's levels, settles, leavers and matches.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::chess;
use open_shen_feature_match::request::ChessMatchCheck;
use open_shen_types::Uid;
use open_shen_world_play::ChessDungeonSettled;
use open_shen_world_play::multistage::chess::{ChessReads, leaves_running_play};
use open_shen_world_scene::info::InfoHooks;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(ChessReads { level });
        world.insert_resource(ChessMatchCheck { check: Some(chess::check_match_dungeon) });
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.player_leaving.push(punish_leaver);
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

    let (dungeon_id, success) = (event.dungeon_id, event.success);
    chess::on_dungeon_settle(world, player, dungeon_id, success, event.tower_count);
}

/// A leave hook, so a logout's punish lands before the save snapshot.
fn punish_leaver(world: &mut World, player: Entity) {
    if leaves_running_play(world, player) {
        chess::deal_punish(world, player);
    }
}
