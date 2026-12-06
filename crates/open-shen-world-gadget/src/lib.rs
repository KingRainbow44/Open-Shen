//! Gadgets: the entity kind, its state machine, interactions, chests, gather points, worktops.

pub mod ability;
pub mod amber_wind;
pub mod blossom_chest;
pub mod boss_chest;
pub mod chest;
pub mod client;
pub mod consts;
pub mod custom_gadget;
pub mod custom_tree;
pub mod death;
pub mod echo_shell;
mod elem_ball;
pub mod env_animal;
pub mod env_zones;
pub mod equip_parts;
pub mod error;
pub mod fish_pool;
pub mod gadget;
pub mod gather;
pub mod gear;
mod guest_ban;
pub mod interact;
mod item_limit;
mod kill_self;
pub mod monster;
pub mod npc;
pub mod operate;
pub mod persist;
mod phlogiston_ball;
pub mod platform;
pub mod play;
pub mod projector;
pub mod proto;
pub mod reward;
pub mod reward_point;
mod riders;
pub mod roguelike;
mod rotation;
mod route;
mod scene_env_animal;
pub mod snezhnaya_train;
pub mod state;
pub mod subfield;
mod system_value;
pub mod trifle;
pub mod ui_interact;
pub mod vehicle;
pub mod vehicle_save;
pub mod view;
pub mod wave;
pub mod weapon;
pub mod worktop;
pub mod world_spawns;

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
use open_shen_world_group::load::GroupLoadHooks;
use open_shen_world_group::spawn::{
    MemberBuilders, RemoveMode, SpawnError as GroupSpawnError, SpawnSource, SpawnSpec,
};
use open_shen_world_scene::aoi::ViewHooks;
use open_shen_world_scene::info::{EntityInfoFn, InfoHooks};
use open_shen_world_scene::invoke::CombatInvokeRoutes;
use tracing::debug;

pub use ability::{AbilityGadget, SubCreature, spawn_at_avatar};
pub use client::{ClientGadget, ClientGadgetLife};
pub use consts::{GADGET_STATE, GadgetState, GadgetType, SANDBOX_TABLES};
pub use death::{DieDrop, GadgetDieHooks, GadgetDied, die_by_script};
pub use equip_parts::EquipPart;
pub use error::{
    BlossomChestError, GadgetError, NoEnvAnimalRefresh, PlayError, SpawnError, SubfieldError,
    VehicleError,
};
pub use gadget::{
    Gadget, GadgetSpawn, GadgetStateComp, Interactable, StateBeginTime, StatueClaims, TalkState,
    leave_dead_as, spawn_gadget,
};
pub use gear::{Gear, GearSet, GearTicked, GearValue, gear_value, set_gear_value};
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
pub use platform::{
    Platform, PlatformKind, PlatformRun, PlatformStarted, PointArraySetup, RecordMode, RouteType,
    platform_point_array, point_array_point, set_point_array, set_route, set_route_index_to_next,
    start as start_platform, stop as stop_platform,
};
pub use reward::{GeneralReward, RewardDrop};
pub use rotation::child_pose;
pub use scene_env_animal::{on_weather_change, switch_scene_env_animals};
pub use state::{
    GadgetStateChanged, InteractEnabled, gadget_state, reset_state, revert_to_script,
    set_interactable, set_state, set_talk_state, state_begin_time,
};
pub use subfield::{SubfieldDropCount, SubfieldDropped, drop_subfield};
pub use vehicle::{Vehicle, VehicleSpawn, create_player_vehicle};
pub use view::{SceneryViewed, View};
pub use weapon::WeaponGadget;
pub use worktop::{del_option, set_options};

pub const PLUGIN: Plugin = Plugin {
    name: "world-gadget",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_world_ability::PLUGIN);
    r.add(open_shen_world_combat::PLUGIN);
    r.add(open_shen_world_group::PLUGIN);
    r.init_world(init);
    r.react(|schedule| {
        schedule.add_systems(
            weapon::sync_field_weapons
                .in_set(Phase::World)
                .before(CombatSet::Recalc),
        );
        schedule.add_systems(death::finish_stranded.in_set(Phase::World));
    });
    r.on_request(projector::on_projector_option);
    r.on_request(worktop::select_option);
    r.on_notify(client::on_create);
    r.on_notify(client::on_destroy);
    r.on_notify(client::on_destroy_server);
    r.on_notify(monster::alert::on_alert_change);
    r.on_notify(vehicle::on_interact);
    r.on_notify(snezhnaya_train::on_call);
    r.on_player(PlayerPhase::Leaving, interact::flush_logs);
    r.on_player(PlayerPhase::Leaving, play::on_player_leaving);
    r.on_player(PlayerPhase::Spawned, play::on_player_spawned);
    r.on_event(blossom_chest::on_clock_rewound);
    r.on_event(boss_chest::on_clock_rewound);
    r.on_event(gather::on_clock_rewound);
    r.on_event(monster::alert::on_ai_sync_alerts);
    r.on_event(monster::alert::on_left_scene);
    r.on_event(monster::alert::on_scene_init_finished);
    r.on_event(ability::on_creature_died);
    r.on_event(vehicle::on_creature_died);
    r.on_event(monster::death::on_creature_died);
    r.on_event(monster::death::on_monster_dying);
    r.on_event(death::on_creature_died);
    r.on_event(death::on_gadget_dying);
    r.on_event(snezhnaya_train::on_train_called);
    r.on_event(client::on_owner_died);
    r.on_event(client::on_left_scene);
    r.on_event(snezhnaya_train::on_left_scene);
    r.on_event(monster::hp_drop::on_hp_ratio_changed);
    r.on_event(monster::hp_drop::on_hp_percent_changed);
    r.on_event(kill_self::on_leave);
    r.on_event(vehicle::on_left_scene);
    r.on_event(vehicle::on_phlogiston_changed);
    r.on_event(fish_pool::on_creature_hurt);
    r.on_event(scene_env_animal::on_weather_changed);
    r.persist(persist::GADGET_PARTS);
    r.persist(persist::MONSTER_PARTS);
    r.persist(env_zones::ENV_ANIMAL_ZONES);
    r.persist(vehicle_save::OWNER_VEHICLES);
}

fn init(world: &mut World, _: &WorldInit) {
    world.insert_resource(MemberBuilders {
        spawn: build_member,
        revert: state::revert_to_script,
        remove: remove_member,
        alive: is_alive,
        state: state::gadget_state,
        set_state: set_member_state,
        arrival_point: monster::route::arrival_point,
    });
    world
        .resource_mut::<VmInstallers>()
        .0
        .push(consts::install_tables);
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
        .extend([persist::forget_parts, boss_chest::forget_deaths]);
    let mut info_hooks = world.resource_mut::<InfoHooks>();
    info_hooks.entity.extend([
        gadget::scene_gadget_info as EntityInfoFn,
        ability::ability_gadget_info,
        blossom_chest::blossom_chest_info,
        boss_chest::boss_chest_info,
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
    info_hooks.player_leaving.push(operate::on_leaving);
    info_hooks.player_leaving.push(fish_pool::on_player_leaving);
    info_hooks.leaving.push(vehicle::exit_all);
    info_hooks.leaving.push(fish_pool::on_leaving);
    info_hooks.leaving.push(play::on_leaving);
    info_hooks.leaving_with.push(ability::leaving_with_owner);
    info_hooks.leaving_with.push(monster::summons_alive_by);
    info_hooks.despawning.push(vehicle::on_scene_despawning);
    info_hooks.movable.push(gadget::movable);
    info_hooks.scene_locations.push(vehicle::vehicle_locations);
    info_hooks.spawned.push(vehicle_save::restore_on_spawned);
    let mut view_hooks = world.resource_mut::<ViewHooks>();
    view_hooks.entered.push(platform::on_entered_view);
    view_hooks.exited.push(platform::on_exited_view);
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
    routes.add(CombatTypeArgument::ENTITY_MOVE, riders::carry_riders);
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
    match env_animal::EnvAnimalRules::from_const_values(&data.item().const_values) {
        Ok(rules) => {
            world.insert_resource(rules);
        }
        Err(error) => debug!("{error}; a test world, since the game refuses such a pack at load"),
    }
    world.init_resource::<interact::InteractLogLimit>();
    world.init_resource::<blossom_chest::PendingBlossomChests>();
    world.init_resource::<reward_point::RewardPoints>();
    world.init_resource::<gather::GatherConfig>();
    world.init_resource::<projector::ProjectorRules>();
    world.init_resource::<snezhnaya_train::SnezhnayaTrainRules>();
    world.init_resource::<trifle::DropConfig>();
    world.init_resource::<death::GadgetDieHooks>();
    world.init_resource::<monster::death::MonsterDieHooks>();
    world.init_resource::<vehicle::VehicleExitHooks>();
    gather::schedule_respawns(world);
    scene_env_animal::start(world);
    let mut executors = world.resource_mut::<Executors>();
    executors
        .action(ActionKind::ChangeGadgetState, state::change_gadget_state)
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
        .action(ActionKind::Summon, monster::summon::summon)
        .expect("one executor per ability action kind");
    executors
        .action(ActionKind::GenerateElemBall, elem_ball::generate_elem_ball)
        .expect("one executor per ability action kind");
    executors
        .action(ActionKind::KillSelf, kill_self::kill_self)
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::SetSystemValueToOverrideMap,
            system_value::set_system_value_to_override_map,
        )
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::SetCrystalShieldHpToOverrideMap,
            system_value::set_crystal_shield_hp_to_override_map,
        )
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::SetOvergrowDamgeToGlobalValue,
            system_value::set_overgrow_damage_to_global_value,
        )
        .expect("one executor per ability action kind");
    executors
        .action(ActionKind::DropSubfield, subfield::drop_subfield_action)
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::TriggerDropEquipParts,
            equip_parts::drop_equip_parts,
        )
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::TriggerThrowEquipPart,
            equip_parts::throw_equip_part,
        )
        .expect("one executor per ability action kind");
    executors
        .action(
            ActionKind::TriggerCreateGadgetToEquipPart,
            equip_parts::create_gadget_to_equip_part,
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
        on_invoke: Some(phlogiston_ball::pick_ball),
        ..MixinHooks::default()
    };
    executors
        .mixin(MixinKind::HumanDragonCollabPickPhlogistonBall, ball_pick)
        .expect("one executor per ability mixin kind");
    executors
        .mixin(MixinKind::OperateEntity, operate::HOOKS)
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
    if let Err(error) = state::set_state(world, gadget, state) {
        debug!("flow suite state of {gadget}: {error}");
    }
}

fn remove_member(world: &mut World, entity: Entity, mode: RemoveMode) {
    // A despawn here would drop its queued `OnDie`, `VISION_DIE` and records.
    if world.get::<death::Dying>(entity).is_some() {
        return;
    }
    if world.get::<Monster>(entity).is_some() {
        monster::remove_member(world, entity, mode);
    } else {
        gadget::remove_member(world, entity, mode);
    }
}

/// `MemberBuilders::alive`: a monster lives until killed, a gadget while its HP keeps it alive.
pub(crate) fn is_alive(world: &World, entity: Entity) -> bool {
    world.get::<Monster>(entity).is_some()
        || world
            .get::<Life>(entity)
            .is_some_and(|life| life.state == LifeState::Alive)
}
