//! With world-play and feature-activity, the mechanicus play's settle to its watchers.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::mechanicus::dungeon_settled;
use open_shen_world_play::MechanicusDungeonSettled;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_event(on_settled);
}

fn on_settled(world: &mut World, event: &MechanicusDungeonSettled) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let (dungeon_id, success) = (event.dungeon_id, event.success);
    dungeon_settled(world, player, dungeon_id, success, event.kill_monsters);
}
