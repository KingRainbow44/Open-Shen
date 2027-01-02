//! Groups: block save units, suites, triggers, variables, timers, tides, regions and saves.

pub mod api;
pub mod challenge;
pub mod consts;
pub mod error;
pub mod event;
pub mod group;
pub mod load;
pub mod persist;
pub mod proto;
pub mod records;
pub mod region;
pub mod region_ability;
pub mod scripts;
pub mod spawn;
pub mod suite;
pub mod tide;
pub mod world_boss;

#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ClientScriptEventNotify;
use open_shen_world_ability::exec::lua::LuaCallHooks;
use open_shen_world_combat::DamageHooks;
use open_shen_world_scene::aoi::{ViewHooks, refilter_vision_types, update_sight};
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::weather::WeatherCells;
use open_shen_world_scene::world::WorldState;
use tracing::warn;

pub use api::{
    find_active_group, find_group, find_or_load_group, is_group_dead, is_group_registered,
    loads_again, member, notify_lua, recover_dead_group, remove_by_config, set_group_dead,
    spawn_by_config,
};
pub use error::GroupError;
pub use event::ability::{CurPlayGroups, cur_play_groups, level_bank_groups};
pub use event::trigger::add_default_trigger;
pub use group::dynamic::{
    PatternPlace, PatternScript, PatternScripts, Unload, clear_unregistered_dynamic_saves,
    create_pattern_group, find_pattern_group, load_pattern_scripts, register_daily_task_groups,
    register_dynamic_group, remove_pattern_group, unregister_daily_task_groups,
    unregister_dynamic_group,
};
pub use group::home::{GroupOverride, HomeGroups, is_piece_group, reload_home_groups};
pub use group::variable::{
    change_temp_value, change_variable, create_variable, is_logic_state, set_temp_value,
    set_variable, temp_value, variable,
};
pub use persist::{GroupSeeds, load_instance_groups, reset_instance_groups, snapshot_groups};
pub use records::group_cleared;
pub use scripts::timer::{
    cancel_timer, continue_time_axis, create_timer, end_all_time_axes, end_time_axis,
    init_time_axis, pause_time_axis,
};
pub use scripts::vm::{CurrentCall, ScriptInputs, VmInstallers, run_lua_call};
pub use suite::{
    add_extra_flow_suite, add_extra_suite, go_back_suite, go_to_flow_suite, go_to_suite,
    kill_extra_flow_suite, kill_extra_suite, refresh, refresh_world_quest_flow_suite,
    remove_extra_flow_suite, remove_extra_suite, set_flow_suite, set_suite,
};
pub use tide::{finish_tide, kill_tide, pause_tide, resume_tide, start_tide};

pub const PLUGIN: Plugin = Plugin { name: "world-group", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_world_ability::PLUGIN);
    r.add(open_shen_world_scene::PLUGIN);
    r.init_world(init);
    r.tick(|schedule| {
        schedule.add_systems(
            (load::load_around_anchors, region::update_regions)
                .chain()
                .after(update_sight)
                .before(refilter_vision_types)
                .in_set(Phase::World),
        );
    });

    r.react(|schedule| {
        schedule.add_systems(event::end_loops.in_set(Phase::World));
        schedule.add_systems(group::finish_dropped_exits.in_set(Phase::World));
    });

    r.on_event(challenge::on_ability_state_changed);
    r.on_event(challenge::on_creature_damaged);
    r.on_event(challenge::on_element_reaction);
    r.on_event(challenge::on_hp_ratio_changed);
    r.on_event(challenge::on_life_state_changed);
    r.on_event(challenge::on_shield_absorbed);
    r.on_event(event::on_dispatch);
    r.on_event(group::on_last_sight_gone);
    r.on_event(load::on_finish_unload);
    r.on_event(load::on_load_chunk);
    r.on_event(load::on_reload_scene);
    r.on_event(load::on_scene_enter_done);
    r.on_player(PlayerPhase::Leaving, group::dynamic::drop_registrations);
    r.on_request(challenge::interrupt::on_interrupt);
    r.on_request(event::packet::on_execute_group_trigger);
    r.on_notify::<ClientScriptEventNotify>(event::packet::on_client_script_event);
    r.on_notify(event::packet::on_client_group_event);
    r.on_notify(event::packet::on_death_zone_observe);
    r.persist(challenge::record::CHALLENGE_RECORDS);
    r.persist(persist::GROUP_STATE);
    r.persist(persist::SCENE_GROUPS);
}

fn init(world: &mut World, _: &WorldInit) {
    world.init_resource::<event::GroupEventHooks>();
    world.init_resource::<event::LoopCounts>();
    world.init_resource::<event::TriggerLoops>();
    world.init_resource::<group::GroupIndex>();
    world.init_resource::<group::PatternGroupIndex>();
    world.init_resource::<load::GroupReload>();
    world.init_resource::<region::ReleasedControls>();
    world.init_resource::<load::GroupLoadConfig>();
    world.init_resource::<load::GroupLoadHooks>();
    world.init_resource::<scripts::SceneScripts>();
    world.init_resource::<tide::pool::MonsterPools>();
    world.init_resource::<persist::BlockStore>();
    world.init_resource::<group::dynamic::DynamicGroups>();
    world.init_resource::<scripts::timer::ScriptTimers>();
    world.init_resource::<scripts::vm::VmInstallers>();
    world.init_resource::<scripts::vm::ErrorThrottle>();
    world.insert_resource(WeatherCells(Some(load::weather_cell)));
    world.init_resource::<LuaCallHooks>();
    world.resource_mut::<LuaCallHooks>().group_member = Some(group::lua_member);
    world.get_resource_or_init::<DamageHooks>().counts_absorbs = Some(challenge::counts_absorbs);
    event::ability::install(world);
    if !world.contains_resource::<ScriptInputs>() {
        warn!("no ScriptInputs were preset, group scripts never run in this world");
    }

    let mut hooks = world.resource_mut::<ViewHooks>();
    hooks.entered.push(group::on_members_entered_view);
    hooks.exited.push(group::on_members_left_view);
    let mut info_hooks = world.resource_mut::<InfoHooks>();
    info_hooks.despawning.push(load::on_scene_despawning);
    info_hooks.joined.push(load::on_joined);
    info_hooks.leaving.push(group::on_member_leaving);
    info_hooks.avatar_hidden.push(region::leave_on_disappear);
    info_hooks.avatar_left.push(region::leave_on_disappear);
    let every = world.resource::<load::GroupLoadConfig>().pass_every;
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: every,
        repeat: Repeat::Every(every),
        owner: world.resource::<WorldState>().root,
        callback: load::update_group_loading,
        payload: 0,
    };

    if let Err(error) = schedule(world, spec) {
        warn!("group unload pass not scheduled, groups never unload: {error}");
    }
}
