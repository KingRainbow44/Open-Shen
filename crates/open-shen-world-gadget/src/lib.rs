//! Gadgets: the entity kind, its state machine, interactions, chests, gather points, worktops.

pub mod ability;
mod arc_light;
mod cannon;
pub mod chest;
pub mod client;
pub mod commands;
pub mod custom_gadget;
pub mod env_animal;
pub mod error;
pub mod fish_pool;
pub mod gadget;
pub mod gather;
pub mod gear;
pub mod interact;
pub mod loot;
mod maglev;
pub mod monster;
pub mod npc;
pub mod persist;
pub mod platform;
pub mod play;
pub mod proto;
pub mod roguelike;
pub mod snezhnaya_train;
pub mod spawn;
pub mod vehicle;
pub mod weapon;

#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::CombatTypeArgument;
use open_shen_resources::{ActionKind, MixinKind};
use open_shen_types::LifeState;
use open_shen_world_ability::exec::lua::LuaCallHooks;
use open_shen_world_ability::{Executors, MixinHooks};
use open_shen_world_combat::{CombatSet, KillHooks, Life, StaminaHooks, VehicleStaminaHooks};
use open_shen_world_group::VmInstallers;
use open_shen_world_group::load::{GroupLoadHooks, load_around_anchors};
use open_shen_world_group::spawn::{
    MemberBuilders, RemoveMode, SpawnError as GroupSpawnError, SpawnSource, SpawnSpec,
};
use open_shen_world_scene::aoi::ViewHooks;
use open_shen_world_scene::info::{EntityInfoFn, InfoHooks};
use open_shen_world_scene::invoke::CombatInvokeRoutes;
use tracing::debug;

pub use ability::equip_parts::EquipPart;
pub use ability::{AbilityGadget, SubCreature, spawn_at_avatar};
pub use client::{ClientGadget, ClientGadgetLife};
pub use env_animal::{on_weather_change, switch_scene_env_animals};
pub use error::{
    BlossomChestError, GadgetError, NoEnvAnimalRefresh, PlayError, SpawnError, SubfieldError,
    VehicleError,
};
pub use gadget::consts::{GADGET_STATE, GadgetState, GadgetType, SANDBOX_TABLES};
pub use gadget::death::{DieDrop, GadgetDieHooks, GadgetDied, die_by_script};
pub use gadget::state::{
    GadgetStateChanged, InteractEnabled, gadget_state, reset_state, revert_to_script,
    set_interactable, set_state, set_talk_state, state_begin_time,
};
pub use gadget::{
    Gadget, GadgetSpawn, GadgetStateComp, Interactable, StateBeginTime, StatueClaims, TalkState,
    leave_dead_as, spawn_gadget,
};
pub use gear::{Gear, GearSet, GearTicked, GearValue, gear_value, set_gear_value};
pub use interact::true_ice::{BuiltIceMelted, PlayerBuilt, TrueIceRefunded, TrueIceSkill};
pub use interact::view::{SceneryViewed, View};
pub use interact::worktop::{del_option, set_options};
pub use loot::reward::{GeneralReward, RewardDrop};
pub use loot::subfield::{SubfieldDropCount, SubfieldDropped, drop_subfield};
pub use monster::alert::MonsterAlert;
pub use monster::death::{BossKilledByHate, MonsterDieHooks, MonsterDied, kill_monster};
pub use monster::hate::engaged_players;
pub use monster::hp_drop::{DroppedHpPercent, MonsterHpDropped};
pub use monster::level::{DungeonWorldLevel, SceneReviseLevel, rescale_monsters};
pub use monster::route::{MonsterRoute, set_monster_route};
pub use monster::watcher::WatcherProgressAdded;
pub use monster::{
    Monster, MonsterKind, MonsterSpawn, MonsterWeapon, Summoned, force_alert, spawn_monster,
};
pub use npc::{Npc, NpcSpawn, spawn_npc};
pub use platform::rotation::child_pose;
pub use platform::{
    Platform, PlatformKind, PlatformRun, PlatformStarted, PointArraySetup, RecordMode, RouteType,
    platform_point_array, point_array_point, set_point_array, set_route, set_route_index_to_next,
    start as start_platform, stop as stop_platform,
};
pub use snezhnaya_train::curve::send_along_curve;
pub use snezhnaya_train::{place_player_train, set_player_train_state};
pub use vehicle::{Vehicle, VehicleSpawn, create_player_vehicle};
pub use weapon::WeaponGadget;

pub const PLUGIN: Plugin = Plugin { name: "world-gadget", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_world_ability::PLUGIN);
    r.add(open_shen_world_combat::PLUGIN);
    r.add(open_shen_world_group::PLUGIN);
    r.init_world(init);
    r.tick(|schedule| {
        // A group just loaded makes some gadgets in its GROUP_LOAD, which runs after the tick.
        schedule.add_systems(
            arc_light::shut_gone
                .in_set(Phase::World)
                .before(load_around_anchors),
        );
    });

    r.react(|schedule| {
        schedule.add_systems(
            weapon::sync_field_weapons
                .in_set(Phase::World)
                .before(CombatSet::Recalc),
        );
        schedule.add_systems(gadget::death::finish_stranded.in_set(Phase::World));
        schedule.add_systems(snezhnaya_train::station::follow_rides.in_set(Phase::World));
        schedule.add_systems(snezhnaya_train::curve::follow_curves.in_set(Phase::World));
    });

    r.on_request(gadget::paint::on_load);
    r.on_request(gadget::paint::on_save);
    r.on_request(interact::projector::on_projector_option);
    r.on_request(interact::worktop::select_option);
    r.on_notify(client::on_create);
    r.on_notify(client::on_destroy);
    r.on_notify(client::on_destroy_server);
    r.on_notify(platform::on_ability_platform);
    r.on_notify(monster::alert::on_alert_change);
    r.on_notify(vehicle::on_interact);
    r.on_request(snezhnaya_train::on_call);
    r.on_request(snezhnaya_train::travel::on_set_destination);
    r.on_notify(interact::true_ice::on_destroy);
    r.on_player(PlayerPhase::Leaving, interact::flush_logs);
    r.on_player(PlayerPhase::Leaving, play::on_player_leaving);
    r.on_player(PlayerPhase::Spawned, play::on_player_spawned);
    r.on_event(interact::true_ice::on_chest_opened);
    r.on_event(chest::blossom::on_clock_rewound);
    r.on_event(chest::boss::on_clock_rewound);
    r.on_event(gather::on_clock_rewound);
    r.on_event(monster::alert::on_ai_sync_alerts);
    r.on_event(monster::alert::on_left_scene);
    r.on_event(monster::alert::on_scene_init_finished);
    r.on_event(maglev::on_scene_enter_done);
    r.on_event(arc_light::on_scene_enter_done);
    r.on_event(ability::on_creature_died);
    r.on_event(vehicle::on_creature_died);
    r.on_event(monster::death::on_creature_died);
    r.on_event(monster::death::on_monster_dying);
    r.on_event(gadget::death::on_creature_died);
    r.on_event(gadget::death::on_gadget_dying);
    r.on_event(snezhnaya_train::on_train_called);
    r.on_event(snezhnaya_train::ride::on_value_updated);
    r.on_event(client::on_owner_died);
    r.on_event(client::on_left_scene);
    r.on_event(snezhnaya_train::on_left_scene);
    r.on_event(monster::hp_drop::on_hp_ratio_changed);
    r.on_event(monster::hp_drop::on_hp_percent_changed);
    r.on_event(ability::kill_self::on_leave);
    r.on_event(ability::reborn::on_asked);
    r.on_event(vehicle::on_left_scene);
    r.on_event(vehicle::on_left_unridden);
    r.on_event(vehicle::on_phlogiston_changed);
    r.on_event(cannon::on_unscripted_call);
    r.on_event(vehicle::transfer::on_unscripted_call);
    r.on_event(vehicle::transfer::on_monster_died);
    r.on_event(fish_pool::on_creature_hurt);
    r.on_event(env_animal::on_weather_changed);
    r.on_event(interact::deshret_obelisk::on_scene_init_finished);
    r.on_event(loot::cycle::on_scene_init_finished);
    r.on_event(snezhnaya_train::station::on_scene_init_finished);
    r.on_event(snezhnaya_train::on_scene_init_finished);
    r.persist(persist::GADGET_PARTS);
    r.persist(persist::MONSTER_PARTS);
    r.persist(env_animal::zones::ENV_ANIMAL_ZONES);
    r.persist(vehicle::save::OWNER_VEHICLES);
    r.persist(interact::deshret_obelisk::MARKED_OBELISK);
    r.persist(loot::cycle::REFRESH_CYCLES);
    commands::register(r);
}

fn init(world: &mut World, _: &WorldInit) {
    world.insert_resource(MemberBuilders {
        spawn: build_member,
        revert: gadget::state::revert_to_script,
        remove: remove_member,
        killable: is_killable,
        state: gadget::state::gadget_state,
        set_state: set_member_state,
        arrival_point: monster::route::arrival_point,
    });

    world
        .resource_mut::<VmInstallers>()
        .0
        .push(gadget::consts::install_tables);
    world
        .resource_mut::<GroupLoadHooks>()
        .restored
        .push(gather::refresh_at_load);
    world
        .resource_mut::<GroupLoadHooks>()
        .created
        .push(persist::spawn_saved_outside_suites);
    world
        .resource_mut::<GroupLoadHooks>()
        .cleaned
        .extend([persist::forget_parts, chest::boss::forget_deaths]);
    let mut info_hooks = world.resource_mut::<InfoHooks>();
    info_hooks.entity.extend([
        gadget::scene_gadget_info as EntityInfoFn,
        ability::ability_gadget_info,
        chest::blossom::blossom_chest_info,
        chest::boss::boss_chest_info,
        play::play_info,
        monster::scene_monster_info,
        monster::summon::summon_info,
        npc::scene_npc_info,
        vehicle::avatar_vehicle_info,
        fish_pool::fish_pool_info,
        fish_pool::fish_info,
    ]);
    info_hooks.avatar_left.push(client::on_avatar_left);
    info_hooks.avatar_hidden.push(client::on_avatar_hidden);
    info_hooks.avatar_hidden.push(vehicle::exit_on_far_transfer);
    info_hooks.player_leaving.push(vehicle::on_leaving);
    info_hooks.player_leaving.push(vehicle::operate::on_leaving);
    info_hooks.player_leaving.push(fish_pool::on_player_leaving);
    info_hooks.leaving.push(vehicle::exit_all);
    info_hooks.leaving.push(fish_pool::on_leaving);
    info_hooks.leaving.push(play::on_leaving);
    info_hooks.leaving_with.push(ability::leaving_with_owner);
    info_hooks.leaving_with.push(monster::summons_alive_by);
    info_hooks.despawning.push(vehicle::on_scene_despawning);
    info_hooks.movable.push(gadget::movable);
    info_hooks.scene_locations.push(vehicle::vehicle_locations);
    info_hooks.spawned.push(vehicle::save::restore_on_spawned);
    let mut view_hooks = world.resource_mut::<ViewHooks>();
    view_hooks.entered.push(platform::on_entered_view);
    view_hooks.exited.push(platform::on_exited_view);
    view_hooks.exited.push(vehicle::on_exited_view);
    let mut kill_hooks = world.resource_mut::<KillHooks>();
    kill_hooks.gadget_owner = Some(gadget::owner);
    kill_hooks.gadget_type = Some(gadget::gadget_type);
    world.resource_mut::<LuaCallHooks>().gadget_id = Some(gadget::lua_gadget_id);
    let mut stamina_hooks = world.resource_mut::<StaminaHooks>();
    stamina_hooks.in_monster_alert = Some(monster::alert::player_in_alert);
    stamina_hooks.vehicles = Some(VehicleStaminaHooks {
        tick: vehicle::tick_driven,
        max: vehicle::max_stamina,
        change: vehicle::change_vehicle_stamina,
    });

    let mut routes = world.resource_mut::<CombatInvokeRoutes>();
    routes.add(CombatTypeArgument::ENTITY_MOVE, vehicle::on_vehicle_move);
    routes.add(
        CombatTypeArgument::ENTITY_MOVE,
        vehicle::riders::carry_riders,
    );
    routes.add(
        CombatTypeArgument::ENTITY_MOVE,
        vehicle::check_ride_distance,
    );
    let data = world.resource::<GameData>().0.clone();
    let distance = interact::InteractDistance::from_const_values(&data.item().const_values);
    world.insert_resource(distance);
    let vehicles = vehicle::VehicleLimits::from_const_values(&data.item().const_values);
    world.insert_resource(vehicles);
    world.insert_resource(vehicle::PhlogistonVehicles::from_pack(&data));
    let fishing = fish_pool::FishingRules::from_const_values(&data.item().const_values)
        .unwrap_or_else(|| {
            debug!("no CONST_VALUE_FISHING; a test world, so fish pools take the 7.2 row");
            fish_pool::FishingRules::default()
        });
    world.insert_resource(fishing);
    let crucible = play::CrucibleScoring::from_const_values(&data.item().const_values);
    world.insert_resource(crucible);
    match env_animal::gadget::EnvAnimalRules::from_const_values(&data.item().const_values) {
        Ok(rules) => {
            world.insert_resource(rules);
        }
        Err(error) => debug!("{error}; a test world, since the game refuses such a pack at load"),
    }

    world.init_resource::<interact::InteractLogLimit>();
    world.init_resource::<TrueIceSkill>();
    world.init_resource::<chest::blossom::PendingBlossomChests>();
    world.init_resource::<chest::reward_point::RewardPoints>();
    world.init_resource::<gather::GatherConfig>();
    world.init_resource::<interact::projector::ProjectorRules>();
    world.init_resource::<snezhnaya_train::SnezhnayaTrainRules>();
    world.init_resource::<snezhnaya_train::figures::TrainFigures>();
    world.init_resource::<loot::trifle::DropConfig>();
    world.init_resource::<gadget::death::GadgetDieHooks>();
    world.init_resource::<monster::death::MonsterDieHooks>();
    world.init_resource::<vehicle::VehicleExitHooks>();
    gather::schedule_respawns(world);
    env_animal::start(world);
    let mut executors = world.resource_mut::<Executors>();
    executors
        .action(
            ActionKind::ChangeGadgetState,
            gadget::state::change_gadget_state,
        )
        .expect("one executor per ability action kind");
    executors
        .action(ActionKind::CreateGadget, ability::create_gadget)
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::CreateMovingPlatform,
            ability::create_moving_platform,
        )
        .expect("one executor per ability action kind");
    executors
        .action(ActionKind::KillServerGadget, ability::kill_server_gadget)
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::SpectacleBuildRecreateGadget,
            ability::set_down::set_down,
        )
        .expect("one executor per ability action kind");
    executors
        .action(ActionKind::Summon, monster::summon::summon)
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::GenerateElemBall,
            ability::elem_ball::generate_elem_ball,
        )
        .expect("one executor per ability action kind");
    executors
        .action(ActionKind::GadgetReborn, ability::reborn::gadget_reborn)
        .expect("one executor per ability action kind");
    executors
        .action(ActionKind::KillSelf, ability::kill_self::kill_self)
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::KillTrueIceGadget,
            interact::true_ice::kill_true_ice,
        )
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::SetSystemValueToOverrideMap,
            ability::system_value::set_system_value_to_override_map,
        )
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::SetCrystalShieldHpToOverrideMap,
            ability::system_value::set_crystal_shield_hp_to_override_map,
        )
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::SetOvergrowDamgeToGlobalValue,
            ability::system_value::set_overgrow_damage_to_global_value,
        )
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::DropSubfield,
            loot::subfield::drop_subfield_action,
        )
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::RefreshCycleDropSubfield,
            loot::cycle::refresh_cycle_drop_action,
        )
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::TriggerDropEquipParts,
            ability::equip_parts::drop_equip_parts,
        )
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::TriggerThrowEquipPart,
            ability::equip_parts::throw_equip_part,
        )
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::TriggerCreateGadgetToEquipPart,
            ability::equip_parts::create_gadget_to_equip_part,
        )
        .expect("one executor per ability action kind");
    let on_kill = MixinHooks {
        on_owner_killed: Some(ability::create_on_kill),
        ..MixinHooks::default()
    };

    executors
        .mixin(MixinKind::ServerCreateGadgetOnKill, on_kill)
        .expect("one executor per ability mixin kind");
    let finish_watcher = MixinHooks {
        on_owner_killed: Some(monster::watcher::finish_watcher_on_kill),
        ..MixinHooks::default()
    };

    executors
        .mixin(MixinKind::ServerFinishWatcher, finish_watcher)
        .expect("one executor per ability mixin kind");
    let ball_pick = MixinHooks {
        on_invoke: Some(vehicle::phlogiston_ball::pick_ball),
        ..MixinHooks::default()
    };

    executors
        .mixin(MixinKind::HumanDragonCollabPickPhlogistonBall, ball_pick)
        .expect("one executor per ability mixin kind");
    executors
        .mixin(MixinKind::OperateEntity, vehicle::operate::HOOKS)
        .expect("one executor per ability mixin kind");
}

fn build_member(world: &mut World, spec: &SpawnSpec) -> Result<Entity, GroupSpawnError> {
    match spec.source {
        SpawnSource::Gadget(script) => gadget::build_member(world, spec, script),
        SpawnSource::Monster(script)
        | SpawnSource::ScriptMonster { script, .. }
        | SpawnSource::TideMonster { script, .. }
        | SpawnSource::PoolMonster(script) => monster::build_member(world, spec, script),
        SpawnSource::Npc(script) => npc::build_member(world, spec, script),
        SpawnSource::Region(_) => Err(GroupSpawnError::NoBuilders),
    }
}

fn set_member_state(world: &mut World, gadget: Entity, state: u32) {
    if let Err(error) = gadget::state::set_state(world, gadget, state) {
        debug!("flow suite state of {gadget}: {error}");
    }
}

fn remove_member(world: &mut World, entity: Entity, mode: RemoveMode) {
    // A despawn here would drop its queued `OnDie`, `VISION_DIE` and records.
    if world.get::<gadget::death::Dying>(entity).is_some() {
        return;
    }

    if world.get::<Monster>(entity).is_some() {
        monster::remove_member(world, entity, mode);
    } else {
        gadget::remove_member(world, entity, mode);
    }
}

/// `MemberBuilders::killable`: a gadget without HP dies to a script's kill too.
fn is_killable(world: &World, entity: Entity) -> bool {
    let without_hp = world.get::<Gadget>(entity).is_some() && world.get::<Life>(entity).is_none();

    without_hp || is_alive(world, entity)
}

/// A monster lives until killed, a gadget while its HP keeps it alive.
pub(crate) fn is_alive(world: &World, entity: Entity) -> bool {
    world.get::<Monster>(entity).is_some()
        || world
            .get::<Life>(entity)
            .is_some_and(|life| life.state == LifeState::Alive)
}
