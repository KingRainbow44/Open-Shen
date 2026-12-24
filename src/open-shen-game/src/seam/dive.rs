//! World-combat's dive meter, kept as player-core's dive stamina props.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::props::{PlayerProp, prop, set_prop};
use open_shen_world_combat::StaminaHooks;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        if let Some(mut hooks) = world.get_resource_mut::<StaminaHooks>() {
            hooks.change_dive = Some(change_dive);
        }
    });
}

/// `set_prop` keeps the result between 0 and the player's own maximum.
fn change_dive(world: &mut World, player: Entity, delta: i32) {
    let current = prop(world, player, PlayerProp::CurPersistDiveStamina);
    let changed = current + i64::from(delta);
    set_prop(world, player, PlayerProp::CurPersistDiveStamina, changed);
}
