use open_shen_ecs::prelude::*;
use open_shen_types::LifeState;
use open_shen_world_combat::Life;
use open_shen_world_scene::team::on_field;

/// Every field avatar of the player is dead; a player with none on the field counts as dead.
pub(crate) fn all_dead(world: &World, player: Entity) -> bool {
    on_field(world, player).into_iter().all(|avatar| {
        world
            .get::<Life>(avatar)
            .is_none_or(|life| life.state == LifeState::Dead)
    })
}
