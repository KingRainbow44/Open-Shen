//! Where world and player crates meet: event routes, intent executors and info hooks.

#[cfg(feature = "feature-achievement")]
mod achievement;
#[cfg(feature = "feature-activity")]
pub(crate) mod activity;
pub mod audit;
mod avatar;
#[cfg(feature = "world-play")]
mod char_amusement;
#[cfg(feature = "feature-craft")]
mod craft;
mod dive;
mod dungeon;
#[cfg(feature = "feature-exploration")]
pub(crate) mod exploration;
pub(crate) mod facts;
#[cfg(feature = "feature-gacha")]
pub(crate) mod gacha;
mod gcg;
#[cfg(all(feature = "world-home", feature = "feature-home"))]
pub(crate) mod home;
mod intents;
mod interact;
mod legend;
mod monster_drop;
mod phlogiston;
pub(crate) mod play;
mod quest;
#[cfg(feature = "feature-reunion")]
mod reunion;
mod reunion_brief;
#[cfg(feature = "feature-role-combat")]
pub(crate) mod role_combat;
mod routes;
mod scene;
#[cfg(feature = "feature-shop")]
mod shop;
mod spring;
mod tree;
// Dead code unless the home glue is built; it is the only caller.
#[cfg_attr(
    not(any(test, all(feature = "world-home", feature = "feature-home"))),
    expect(dead_code)
)]
mod txn;
mod watcher;
#[cfg(feature = "feature-widget")]
mod widget;

use open_shen_ecs::prelude::{Plugin, Registrar};

pub(crate) use avatar::team::set_up_current_team;
#[cfg(feature = "feature-activity")]
pub(crate) use dungeon::enter_activity_dungeon;
pub(crate) use dungeon::enter_by_gm;
pub(crate) use facts::refresh as refresh_facts;
pub(crate) use quest::entity::destroy_created;
pub(crate) use quest::rand_task::create_by_gm as create_rand_task_by_gm;
#[cfg(feature = "feature-widget")]
pub(crate) use widget::{capture_by_console, settle_avatar_catch};

/// Registered last, so its subscribers run after every same-side subscriber.
pub const PLUGIN: Plugin = Plugin { name: "game-seam", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_world_scene::PLUGIN);
    r.add(open_shen_player_core::PLUGIN);
    facts::register(r);
    routes::register(r);
    scene::game_time_lock::register(r);
    intents::register(r);
    crate::login::nickname::register(r);
    crate::multi::mail::register(r);
    avatar::register(r);
    avatar::equip::register(r);
    avatar::guns::register(r);
    scene::register(r);
    scene::pathfinding::register(r);
    avatar::team::register(r);
    avatar::moon_phase::register(r);
    avatar::revive::register(r);
    spring::register(r);
    avatar::item::register(r);
    reunion_brief::register(r);
    scene::weather_lock::register(r);
    phlogiston::register(r);
    r.command(crate::commands::leveltag());
    if r.has(open_shen_world_combat::PLUGIN.name) {
        r.command(crate::commands::energy());
        r.command(crate::commands::hp());
        r.command(crate::commands::serverbuff());
        scene::climate::register(r);
        dive::register(r);
        if r.has(open_shen_player_quest::PLUGIN.name) {
            scene::climate::register_quest(r);
        }
    }
    if r.has(open_shen_feature_match::PLUGIN.name) {
        crate::multi::matching::register(r);
        play::draft::register(r);
        play::matched::register(r);
    }
    if r.has(open_shen_world_group::PLUGIN.name) {
        r.command(crate::commands::dynamicgroup());
        r.command(crate::commands::group());
        r.command(crate::commands::suite());
    }
    if r.has(open_shen_world_dungeon::PLUGIN.name) {
        r.command(crate::commands::dungeon());
        r.command(crate::commands::dungeonteam());
        dungeon::register(r);
        dungeon::entry::register(r);
        dungeon::quick::register(r);
        if r.has(open_shen_player_quest::PLUGIN.name) {
            dungeon::register_quest(r);
        }
    }
    if r.has(open_shen_world_gadget::PLUGIN.name) {
        r.command(crate::commands::kill());
        r.command(crate::commands::killall());
        r.command(crate::commands::worktop());
        interact::register(r);
        monster_drop::register(r);
        tree::register(r);
        routes::register_gadget(r);
        scene::register_vehicle(r);
    }
    if r.has(open_shen_player_quest::PLUGIN.name) {
        quest::register(r);
        quest::exec::register(r);
        if r.has(open_shen_world_group::PLUGIN.name) {
            quest::exec::register_groups(r);
            quest::transmit::register(r);
            r.command(crate::commands::randtask());
            quest::rand_task::register(r);
            if r.has(open_shen_world_gadget::PLUGIN.name) {
                quest::entity::register(r);
            }
        }
        if r.has(open_shen_world_gadget::PLUGIN.name) {
            quest::register_gadget(r);
            quest::vehicle::register(r);
        }
    }
    if r.has(open_shen_player_watcher::PLUGIN.name) {
        if r.has(open_shen_player_quest::PLUGIN.name) {
            watcher::register_quest(r);
        }
        if r.has(open_shen_world_gadget::PLUGIN.name) {
            watcher::register_world(r);
            legend::register(r);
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
        r.command(crate::commands::act_dungeon());
        activity::register(r);
        activity::echo_shell::register(r);
        activity::graven_innocence::register(r);
        activity::trial_avatar::register_reward(r);
        if r.has(open_shen_world_gadget::PLUGIN.name) {
            activity::drop::register(r);
        }
        if r.has(open_shen_world_dungeon::PLUGIN.name) {
            activity::dungeon::register(r);
            activity::ley_line::register(r);
            activity::rogue_diary::register(r);
            activity::roguelike::register(r);
            activity::trial_avatar::register(r);
        }
        if r.has(open_shen_player_quest::PLUGIN.name) {
            activity::register_quest(r);
            if r.has(open_shen_world_dungeon::PLUGIN.name) {
                activity::roguelike::register_quest(r);
            }
        }
    }
    #[cfg(all(feature = "world-play", feature = "feature-activity"))]
    if r.has(open_shen_world_play::PLUGIN.name) && r.has(open_shen_feature_activity::PLUGIN.name) {
        for command in crate::commands::activity_play_commands() {
            r.command(command);
        }
        activity::arena_challenge::register(r);
        activity::aster::register(r);
        activity::bounce_conjuring::register(r);
        activity::buoyant_combat::register(r);
        if r.has(open_shen_world_dungeon::PLUGIN.name) {
            activity::ley_line::register_battles(r);
        }
        char_amusement::register_activity(r);
        activity::chess::register(r);
        activity::coin_collect::register(r);
        activity::crystal_link::register(r);
        activity::effigy_v2::register(r);
        activity::electrohercules::register(r);
        activity::fleur_fair::register(r);
        activity::fungus_fighter::register(r);
        activity::fungus_training::register(r);
        activity::hide_and_seek::register(r);
        activity::instable_spray::register(r);
        activity::irodori_chess::register(r);
        activity::irodori_master::register(r);
        activity::luminance::register(r);
        play::matched::register_activity(r);
        activity::mechanicus::register(r);
        activity::mist_trial::register(r);
        activity::ranked_match::register(r);
        activity::vintage::register(r);
    }
    #[cfg(feature = "world-play")]
    if r.has(open_shen_world_play::PLUGIN.name) {
        char_amusement::register(r);
        if r.has(open_shen_feature_match::PLUGIN.name) && r.has(open_shen_world_group::PLUGIN.name)
        {
            r.command(crate::commands::sceneplay());
            r.command(crate::commands::mpplay());
            play::scene::register(r);
            play::mp::register(r);
            play::mp_battle::register(r);
            #[cfg(feature = "feature-activity")]
            if r.has(open_shen_feature_activity::PLUGIN.name) {
                play::mp::register_activity(r);
                play::scene::register_activity(r);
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
        r.command(crate::commands::fishing());
        exploration::register(r);
        exploration::fishing::register(r);
        exploration::hunting::register(r);
        exploration::magnet::register(r);
        exploration::snezhnaya::register(r);
        exploration::material_hint::register(r);
        exploration::pari::register(r);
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
        activity::gacha_activity::register(r);
    }
    #[cfg(feature = "feature-gcg")]
    if r.has(open_shen_feature_gcg::PLUGIN.name) {
        r.command(crate::commands::gcg());
        crate::multi::gcg::register(r);
        if r.has(open_shen_player_quest::PLUGIN.name) {
            quest::register_gcg(r);
        }
        if r.has(open_shen_player_watcher::PLUGIN.name) {
            watcher::register_gcg(r);
        }
        if r.has(open_shen_world_group::PLUGIN.name) && r.has(open_shen_world_dungeon::PLUGIN.name)
        {
            gcg::tavern::register(r);
        }
    }
    #[cfg(all(feature = "feature-activity", feature = "feature-gcg"))]
    if r.has(open_shen_feature_activity::PLUGIN.name) && r.has(open_shen_feature_gcg::PLUGIN.name) {
        gcg::festival::register(r);
        gcg::pve::register(r);
    }
    #[cfg(all(feature = "world-home", feature = "feature-home"))]
    if r.has(open_shen_world_home::PLUGIN.name) && r.has(open_shen_feature_home::PLUGIN.name) {
        r.command(crate::commands::home());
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
        r.command(crate::commands::role_combat());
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
        dungeon::tower::register(r);
    }
    #[cfg(feature = "feature-widget")]
    if r.has(open_shen_feature_widget::PLUGIN.name) && r.has(open_shen_world_gadget::PLUGIN.name) {
        r.command(crate::commands::widget());
        widget::register(r);
        if r.has(open_shen_player_quest::PLUGIN.name) {
            widget::register_quest(r);
        }
    }
    #[cfg(feature = "feature-social")]
    if r.has(open_shen_feature_social::PLUGIN.name) {
        r.on_intent(crate::frontend::chat::on_contact_message);
        let login = open_shen_ecs::prelude::PlayerPhase::Login;
        r.on_player(login, crate::frontend::chat::on_login);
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
