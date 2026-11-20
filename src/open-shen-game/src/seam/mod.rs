//! Where world and player crates meet: event routes, intent executors and info hooks.

pub mod audit;
mod avatar;
mod dungeon;
mod equip;
mod facts;
mod intents;
mod interact;
mod item;
mod monster_drop;
mod pathfinding;
mod quest;
mod quest_entity;
mod quest_exec;
mod revive;
mod routes;
mod scene;
mod team;
mod watcher;

use open_shen_ecs::prelude::{Plugin, Registrar};

pub(crate) use quest_entity::destroy_created;

/// Registered last, so its subscribers run after every same-side subscriber.
pub const PLUGIN: Plugin = Plugin {
    name: "game-seam",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_world_scene::PLUGIN);
    r.add(open_shen_player_core::PLUGIN);
    facts::register(r);
    routes::register(r);
    intents::register(r);
    crate::multi::mail::register(r);
    avatar::register(r);
    equip::register(r);
    scene::register(r);
    pathfinding::register(r);
    team::register(r);
    revive::register(r);
    item::register(r);
    if r.has(open_shen_world_dungeon::PLUGIN.name) {
        dungeon::register(r);
    }
    if r.has(open_shen_world_gadget::PLUGIN.name) {
        interact::register(r);
        monster_drop::register(r);
        routes::register_gadget(r);
    }
    if r.has(open_shen_player_quest::PLUGIN.name) {
        quest::register(r);
        quest_exec::register(r);
        if r.has(open_shen_world_group::PLUGIN.name) {
            quest_exec::register_groups(r);
            if r.has(open_shen_world_gadget::PLUGIN.name) {
                quest_entity::register(r);
            }
        }
    }
    if r.has(open_shen_player_watcher::PLUGIN.name) {
        if r.has(open_shen_player_quest::PLUGIN.name) {
            watcher::register_quest(r);
        }
        if r.has(open_shen_world_gadget::PLUGIN.name) {
            watcher::register_world(r);
        }
    }
    #[cfg(feature = "feature-social")]
    if r.has(open_shen_feature_social::PLUGIN.name) {
        r.on_intent(crate::console::chat::on_contact_message);
        let login = open_shen_ecs::prelude::PlayerPhase::Login;
        r.on_player(login, crate::console::chat::on_login);
        crate::multi::social::register(r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stock_registry_registers_the_seam_last() {
        let registry = crate::GameBuilder::stock().assemble().unwrap().registry;
        let expected = [
            "world-scene",
            "player-core",
            "world-combat",
            "world-ability",
            "world-group",
            "world-gadget",
            "world-dungeon",
            "script",
            #[cfg(feature = "script-world-ability")]
            "script-world-ability",
            #[cfg(feature = "script-world-gadget")]
            "script-world-gadget",
            "player-quest",
            #[cfg(feature = "script-player-quest")]
            "script-player-quest",
            "player-watcher",
            #[cfg(feature = "feature-craft")]
            "feature-craft",
            #[cfg(feature = "feature-mail")]
            "feature-mail",
            #[cfg(feature = "feature-social")]
            "feature-social",
            #[cfg(feature = "feature-tower")]
            "feature-tower",
            "game-login",
            "game-coop",
            "game-seam",
        ];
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
