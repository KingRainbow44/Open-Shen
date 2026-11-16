const CLIPPY_CONFIG: &str = include_str!("../../../clippy.toml");

#[test]
fn clippy_config_bans_messages_and_observers() {
    let banned = [
        "bevy_ecs::message::Messages",
        "bevy_ecs::message::MessageReader",
        "bevy_ecs::message::MessageWriter",
        "bevy_ecs::observer::Observer",
        "bevy_ecs::observer::On",
        "bevy_ecs::reflect::ReflectComponent",
        "bevy_ecs::system::Commands::trigger",
        "bevy_ecs::system::command::trigger",
        "bevy_ecs::system::command::trigger_with",
        "bevy_ecs::system::command::write_message",
        "bevy_ecs::system::entity_command::observe",
        "bevy_ecs::world::DeferredWorld::write_message_batch",
        "bevy_ecs::world::DeferredWorld::write_message_default",
        "bevy_ecs::world::EntityWorldMut::trigger",
        "bevy_ecs::world::World::add_observer",
        "bevy_ecs::world::World::trigger",
        "bevy_ecs::world::World::trigger_ref_with",
        "bevy_ecs::world::World::write_message",
    ];
    for path in banned {
        assert!(
            CLIPPY_CONFIG.contains(&format!("path = \"{path}\"")),
            "clippy.toml does not ban {path}"
        );
    }
}
