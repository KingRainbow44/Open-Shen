//! Where world and player crates meet: event routes, intent executors and info hooks.

#[cfg(feature = "feature-achievement")]
mod achievement;
#[cfg(feature = "feature-activity")]
pub(crate) mod activity;
#[cfg(feature = "feature-activity")]
mod activity_drop;
#[cfg(feature = "feature-activity")]
mod activity_dungeon;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod arena_challenge;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod aster;
pub mod audit;
mod avatar;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
pub(crate) mod bounce_conjuring;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod buoyant_combat;
#[cfg(feature = "world-play")]
mod char_amusement;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod chess;
mod climate;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod coin_collect;
#[cfg(feature = "feature-craft")]
mod craft;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod crystal_link;
mod draft;
mod dungeon;
mod dungeon_entry;
#[cfg(feature = "feature-activity")]
mod echo_shell;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod effigy_v2;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod electrohercules;
mod equip;
#[cfg(feature = "feature-exploration")]
mod exploration;
pub(crate) mod facts;
#[cfg(feature = "feature-exploration")]
pub(crate) mod fishing;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod fleur_fair;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod fungus_fighter;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
pub(crate) mod fungus_training;
#[cfg(feature = "feature-gacha")]
pub(crate) mod gacha;
#[cfg(all(feature = "feature-activity", feature = "feature-widget"))]
mod gacha_activity;
mod game_time_lock;
#[cfg(all(feature = "feature-activity", feature = "feature-gcg"))]
mod gcg_festival;
#[cfg(all(feature = "feature-activity", feature = "feature-gcg"))]
mod gcg_pve;
#[cfg(feature = "feature-activity")]
mod graven_innocence;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
pub(crate) mod hide_and_seek;
#[cfg(all(feature = "world-home", feature = "feature-home"))]
pub(crate) mod home;
#[cfg(all(feature = "world-home", feature = "feature-home"))]
pub(crate) mod home_world;
#[cfg(feature = "feature-exploration")]
mod hunting;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod instable_spray;
mod intents;
mod interact;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod irodori_chess;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod irodori_master;
mod item;
#[cfg(feature = "feature-activity")]
mod ley_line;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod luminance;
mod matched_play;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod mechanicus;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod mist_trial;
mod monster_drop;
#[cfg(feature = "world-play")]
pub(crate) mod mp_play;
#[cfg(feature = "world-play")]
pub(crate) mod mp_play_battle;
#[cfg(feature = "feature-exploration")]
mod pari;
mod pathfinding;
mod phlogiston;
mod quest;
mod quest_entity;
mod quest_exec;
mod quest_transmit;
mod quest_vehicle;
mod rand_task;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
mod ranked_match;
pub(crate) mod rename_audit;
#[cfg(feature = "feature-reunion")]
mod reunion;
mod reunion_brief;
mod revive;
#[cfg(feature = "feature-activity")]
mod rogue_diary;
#[cfg(feature = "feature-activity")]
mod roguelike;
#[cfg(feature = "feature-role-combat")]
pub(crate) mod role_combat;
#[cfg(feature = "feature-role-combat")]
mod role_combat_stage;
mod routes;
mod scene;
#[cfg(feature = "world-play")]
pub(crate) mod scene_play;
#[cfg(feature = "feature-shop")]
mod shop;
mod spring;
#[cfg(feature = "feature-gcg")]
mod tavern;
mod team;
#[cfg(feature = "feature-tower")]
mod tower;
mod tree;
#[cfg(feature = "feature-activity")]
mod trial_avatar;
// Only the home glue calls it yet: the equip, item and interact handlers move onto it later.
#[cfg_attr(
    not(any(test, all(feature = "world-home", feature = "feature-home"))),
    expect(dead_code)
)]
mod txn;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
pub(crate) mod vintage;
mod watcher;
mod weather_lock;
#[cfg(feature = "feature-widget")]
mod widget;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
pub(crate) mod winter_camp;

use open_shen_ecs::prelude::{Plugin, Registrar};

#[cfg(feature = "feature-activity")]
pub(crate) use dungeon::enter_activity_dungeon;
pub(crate) use dungeon::enter_by_gm;
pub(crate) use facts::refresh as refresh_facts;
pub(crate) use quest_entity::destroy_created;
pub(crate) use rand_task::create_by_gm as create_rand_task_by_gm;
pub(crate) use team::set_up_current_team;
#[cfg(feature = "feature-widget")]
pub(crate) use widget::{capture_by_console, settle_avatar_catch};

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
    game_time_lock::register(r);
    intents::register(r);
    crate::multi::mail::register(r);
    avatar::register(r);
    equip::register(r);
    scene::register(r);
    pathfinding::register(r);
    team::register(r);
    revive::register(r);
    spring::register(r);
    item::register(r);
    reunion_brief::register(r);
    weather_lock::register(r);
    phlogiston::register(r);
    if r.has(open_shen_world_combat::PLUGIN.name) {
        climate::register(r);
        if r.has(open_shen_player_quest::PLUGIN.name) {
            climate::register_quest(r);
        }
    }
    if r.has(open_shen_feature_match::PLUGIN.name) {
        crate::multi::matching::register(r);
        draft::register(r);
        matched_play::register(r);
    }
    if r.has(open_shen_world_dungeon::PLUGIN.name) {
        dungeon::register(r);
        dungeon_entry::register(r);
        if r.has(open_shen_player_quest::PLUGIN.name) {
            dungeon::register_quest(r);
        }
    }
    if r.has(open_shen_world_gadget::PLUGIN.name) {
        interact::register(r);
        monster_drop::register(r);
        tree::register(r);
        routes::register_gadget(r);
        scene::register_vehicle(r);
    }
    if r.has(open_shen_player_quest::PLUGIN.name) {
        quest::register(r);
        quest_exec::register(r);
        if r.has(open_shen_world_group::PLUGIN.name) {
            quest_exec::register_groups(r);
            quest_transmit::register(r);
            rand_task::register(r);
            if r.has(open_shen_world_gadget::PLUGIN.name) {
                quest_entity::register(r);
            }
        }
        if r.has(open_shen_world_gadget::PLUGIN.name) {
            quest::register_gadget(r);
            quest_vehicle::register(r);
        }
    }
    if r.has(open_shen_player_watcher::PLUGIN.name) {
        if r.has(open_shen_player_quest::PLUGIN.name) {
            watcher::register_quest(r);
        }
        if r.has(open_shen_world_gadget::PLUGIN.name) {
            watcher::register_world(r);
        }
        #[cfg(feature = "world-play")]
        if r.has(open_shen_world_play::PLUGIN.name) {
            watcher::register_play(r);
        }
    }
    #[cfg(feature = "feature-achievement")]
    if r.has(open_shen_feature_achievement::PLUGIN.name)
        && r.has(open_shen_world_gadget::PLUGIN.name)
    {
        achievement::register(r);
    }
    #[cfg(feature = "feature-achievement")]
    if r.has(open_shen_feature_achievement::PLUGIN.name)
        && r.has(open_shen_player_quest::PLUGIN.name)
    {
        achievement::register_quest(r);
    }
    #[cfg(feature = "feature-activity")]
    if r.has(open_shen_feature_activity::PLUGIN.name) {
        activity::register(r);
        echo_shell::register(r);
        graven_innocence::register(r);
        trial_avatar::register_reward(r);
        if r.has(open_shen_world_gadget::PLUGIN.name) {
            activity_drop::register(r);
        }
        if r.has(open_shen_world_dungeon::PLUGIN.name) {
            activity_dungeon::register(r);
            ley_line::register(r);
            rogue_diary::register(r);
            roguelike::register(r);
            trial_avatar::register(r);
        }
        if r.has(open_shen_player_quest::PLUGIN.name) {
            activity::register_quest(r);
            if r.has(open_shen_world_dungeon::PLUGIN.name) {
                roguelike::register_quest(r);
            }
        }
    }
    #[cfg(all(feature = "world-play", feature = "feature-activity"))]
    if r.has(open_shen_world_play::PLUGIN.name) && r.has(open_shen_feature_activity::PLUGIN.name) {
        arena_challenge::register(r);
        aster::register(r);
        bounce_conjuring::register(r);
        buoyant_combat::register(r);
        char_amusement::register_activity(r);
        chess::register(r);
        coin_collect::register(r);
        crystal_link::register(r);
        effigy_v2::register(r);
        electrohercules::register(r);
        fleur_fair::register(r);
        fungus_fighter::register(r);
        fungus_training::register(r);
        hide_and_seek::register(r);
        instable_spray::register(r);
        irodori_chess::register(r);
        irodori_master::register(r);
        luminance::register(r);
        matched_play::register_activity(r);
        mechanicus::register(r);
        mist_trial::register(r);
        ranked_match::register(r);
        vintage::register(r);
    }
    #[cfg(feature = "world-play")]
    if r.has(open_shen_world_play::PLUGIN.name) {
        char_amusement::register(r);
        if r.has(open_shen_feature_match::PLUGIN.name) && r.has(open_shen_world_group::PLUGIN.name)
        {
            scene_play::register(r);
            mp_play::register(r);
            mp_play_battle::register(r);
            #[cfg(feature = "feature-activity")]
            if r.has(open_shen_feature_activity::PLUGIN.name) {
                mp_play::register_activity(r);
                scene_play::register_activity(r);
            }
        }
        if r.has(open_shen_player_quest::PLUGIN.name) {
            quest::register_play(r);
        }
    }
    #[cfg(feature = "feature-craft")]
    if r.has(open_shen_feature_craft::PLUGIN.name) && r.has(open_shen_player_quest::PLUGIN.name) {
        craft::register_quest(r);
    }
    #[cfg(feature = "feature-exploration")]
    if r.has(open_shen_feature_exploration::PLUGIN.name)
        && r.has(open_shen_world_gadget::PLUGIN.name)
    {
        exploration::register(r);
        fishing::register(r);
        hunting::register(r);
        pari::register(r);
    }
    #[cfg(feature = "feature-exploration")]
    if r.has(open_shen_feature_exploration::PLUGIN.name)
        && r.has(open_shen_player_quest::PLUGIN.name)
    {
        exploration::register_quest(r);
    }
    #[cfg(feature = "feature-gacha")]
    if r.has(open_shen_feature_gacha::PLUGIN.name) {
        gacha::register(r);
    }
    #[cfg(all(feature = "feature-activity", feature = "feature-widget"))]
    if r.has(open_shen_feature_activity::PLUGIN.name)
        && r.has(open_shen_feature_widget::PLUGIN.name)
        && r.has(open_shen_world_gadget::PLUGIN.name)
    {
        gacha_activity::register(r);
    }
    #[cfg(feature = "feature-gcg")]
    if r.has(open_shen_feature_gcg::PLUGIN.name) {
        crate::multi::gcg::register(r);
        if r.has(open_shen_player_quest::PLUGIN.name) {
            quest::register_gcg(r);
        }
        if r.has(open_shen_player_watcher::PLUGIN.name) {
            watcher::register_gcg(r);
        }
        if r.has(open_shen_world_group::PLUGIN.name) && r.has(open_shen_world_dungeon::PLUGIN.name)
        {
            tavern::register(r);
        }
    }
    #[cfg(all(feature = "feature-activity", feature = "feature-gcg"))]
    if r.has(open_shen_feature_activity::PLUGIN.name) && r.has(open_shen_feature_gcg::PLUGIN.name) {
        gcg_festival::register(r);
        gcg_pve::register(r);
    }
    #[cfg(all(feature = "world-home", feature = "feature-home"))]
    if r.has(open_shen_world_home::PLUGIN.name) && r.has(open_shen_feature_home::PLUGIN.name) {
        home::register(r);
    }
    #[cfg(feature = "feature-reunion")]
    if r.has(open_shen_feature_reunion::PLUGIN.name) {
        reunion::register(r);
    }
    #[cfg(feature = "feature-role-combat")]
    if r.has(open_shen_feature_role_combat::PLUGIN.name)
        && r.has(open_shen_world_dungeon::PLUGIN.name)
    {
        role_combat::register(r);
    }
    #[cfg(feature = "feature-shop")]
    if r.has(open_shen_feature_shop::PLUGIN.name) {
        shop::register(r);
        if r.has(open_shen_player_quest::PLUGIN.name) {
            shop::register_quest(r);
        }
    }
    #[cfg(feature = "feature-tower")]
    if r.has(open_shen_feature_tower::PLUGIN.name) && r.has(open_shen_world_dungeon::PLUGIN.name) {
        tower::register(r);
    }
    #[cfg(feature = "feature-widget")]
    if r.has(open_shen_feature_widget::PLUGIN.name) && r.has(open_shen_world_gadget::PLUGIN.name) {
        widget::register(r);
        if r.has(open_shen_player_quest::PLUGIN.name) {
            widget::register_quest(r);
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
    use open_shen_ecs::prelude::*;
    use open_shen_player_core::team::facts::WorldFacts;
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::EnterType;
    use open_shen_types::SceneId;
    use open_shen_world_scene::events::EnteredScene;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::coop::testing::{self, HOST};
    use crate::runtime::testing::LEVEL;

    /// The scene a world-side subscriber saw in `WorldFacts` when `EnteredScene` reached it.
    #[derive(Resource)]
    struct SeenScene(SceneId);

    fn see_scene(world: &mut World, event: &EnteredScene) {
        let player = world.resource::<PlayerIndex>().get(event.uid).unwrap();
        let seen = WorldFacts::of(world, player).scene_id;
        world.insert_resource(SeenScene(seen));
    }

    const WORLD_SIDE: Plugin = Plugin {
        name: "world-side-probe",
        api: 1,
        build: |r| {
            r.add(open_shen_world_scene::PLUGIN);
            r.on_event(see_scene);
        },
    };

    #[test]
    fn crossings_for_missing_plugins_are_skipped() {
        let core = crate::GameBuilder::new().assemble().unwrap().registry;
        let stock = crate::GameBuilder::stock().assemble().unwrap().registry;
        for kind in [
            MessageKind::PlayerEnterDungeonReq,
            MessageKind::DungeonEntryInfoReq,
            MessageKind::GadgetInteractReq,
        ] {
            assert!(core.handler(kind).is_none(), "{kind:?} without its plugin");
            assert!(stock.handler(kind).is_some(), "{kind:?} with its plugin");
        }
    }

    #[test]
    fn seam_subscribers_run_after_same_side_subscribers() {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(crate::coop::plugin());
        registrar.add(WORLD_SIDE);
        registrar.add(PLUGIN);
        registrar.persist(LEVEL);
        let registry = std::sync::Arc::new(registrar.finish().unwrap());
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let entered = EnteredScene {
            uid: HOST,
            scene_id: SceneId(3),
            kind: SceneKind::BigWorld,
            owner_uid: HOST,
            enter_type: EnterType::ENTER_SELF,
        };
        emit(&mut world, entered);
        testing::emitted::<EnteredScene>(&mut world, &registry);

        assert_eq!(world.resource::<SeenScene>().0, SceneId::default());
        assert_eq!(WorldFacts::of(&world, host).scene_id, SceneId(3));
    }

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
            #[cfg(feature = "world-play")]
            "world-play",
            #[cfg(feature = "world-home")]
            "world-home",
            "script",
            #[cfg(feature = "script-world-ability")]
            "script-world-ability",
            #[cfg(feature = "script-world-gadget")]
            "script-world-gadget",
            #[cfg(feature = "script-world-dungeon")]
            "script-world-dungeon",
            #[cfg(feature = "script-world-play")]
            "script-world-play",
            #[cfg(feature = "script-world-home")]
            "script-world-home",
            "player-quest",
            #[cfg(feature = "script-player-quest")]
            "script-player-quest",
            "player-watcher",
            #[cfg(feature = "feature-achievement")]
            "feature-achievement",
            #[cfg(feature = "feature-activity")]
            "feature-activity",
            #[cfg(feature = "script-feature-activity")]
            "script-feature-activity",
            #[cfg(feature = "feature-craft")]
            "feature-craft",
            #[cfg(feature = "feature-exploration")]
            "feature-exploration",
            #[cfg(feature = "script-feature-exploration")]
            "script-feature-exploration",
            #[cfg(feature = "feature-gacha")]
            "feature-gacha",
            #[cfg(feature = "feature-gcg")]
            "feature-gcg",
            #[cfg(feature = "feature-home")]
            "feature-home",
            #[cfg(feature = "feature-mail")]
            "feature-mail",
            #[cfg(feature = "feature-match")]
            "feature-match",
            #[cfg(feature = "feature-reunion")]
            "feature-reunion",
            #[cfg(feature = "feature-role-combat")]
            "feature-role-combat",
            #[cfg(feature = "feature-shop")]
            "feature-shop",
            #[cfg(feature = "feature-social")]
            "feature-social",
            #[cfg(feature = "feature-tower")]
            "feature-tower",
            #[cfg(feature = "feature-ugc")]
            "feature-ugc",
            #[cfg(feature = "script-feature-ugc")]
            "script-feature-ugc",
            #[cfg(feature = "feature-widget")]
            "feature-widget",
            #[cfg(feature = "script-feature-widget")]
            "script-feature-widget",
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
