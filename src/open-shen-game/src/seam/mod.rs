//! Where world and player crates meet: event routes and intent executors.

pub mod audit;
mod intents;
mod routes;

use open_shen_ecs::prelude::{Plugin, Registrar};

/// Registered last, so its subscribers run after every same-side subscriber.
pub const PLUGIN: Plugin = Plugin {
    name: "game-seam",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_world_scene::PLUGIN);
    r.add(open_shen_player_core::PLUGIN);
    routes::register(r);
    intents::register(r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stock_plugins_and_the_seam_register_without_a_conflict() {
        let mut registrar = Registrar::new();
        registrar.add(open_shen_world_scene::PLUGIN);
        registrar.add(open_shen_player_core::PLUGIN);
        registrar.add(crate::login::plugin());
        registrar.add(PLUGIN);
        let registry = registrar.finish().unwrap();
        let expected = ["world-scene", "player-core", "game-login", "game-seam"];
        assert_eq!(registry.plugins(), expected);
    }

    #[test]
    fn the_seam_registers_after_the_plugins_it_joins() {
        let mut registrar = Registrar::new();
        registrar.add(PLUGIN);
        let registry = registrar.finish().unwrap();
        assert_eq!(
            registry.plugins(),
            ["world-scene", "player-core", "game-seam"]
        );
    }
}
