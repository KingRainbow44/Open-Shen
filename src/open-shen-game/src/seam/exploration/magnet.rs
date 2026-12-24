//! Nod-Krai's magnet balls, which charge the magnet skill of the player who picks one up.

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_resources::ItemUseOp;
use open_shen_world_ability::add_magnet_power;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_event(item_used);
}

fn item_used(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemUsed { item, count } = event.kind else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return;
    };

    let charge = row
        .item_use
        .iter()
        .find(|item_use| item_use.use_op == ItemUseOp::AddMagnetPower)
        .and_then(|item_use| item_use.use_param.first()?.parse::<f32>().ok());
    if let Some(per_ball) = charge {
        add_magnet_power(world, event.player, per_ball * count as f32);
    }
}
