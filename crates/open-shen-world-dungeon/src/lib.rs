//! The world side of dungeons: instances, pass rules, entering and quitting, revives, settle.

pub mod combat_end;
pub mod config;
pub mod def;
mod difficulty;
pub mod enter;
pub mod error;
pub mod events;
mod handlers;
pub mod instance;
mod pinball;
pub mod proto;
pub mod revive;
pub mod settle;
pub mod tower;

#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_world_scene::aoi::ViewHooks;
use open_shen_world_scene::info::InfoHooks;

pub use config::DungeonConfig;
pub use def::DungeonDef;
pub use enter::candidate::{
    CandidateChecks, CandidateTeam, CandidateTeamChanged, CandidateTeamStarted,
};
pub use enter::fresh::enter_again;
pub use enter::{
    EnterPlan, EntryLead, Jump, QuitReason, RestartReason, ReturnPoint, check_enter,
    check_enter_led, enter, enter_from, enter_led, enter_onward, in_lone_run, is_on_the_way_out,
    leave_to, quit, replace_rule, restart, set_exit_point, way_back_into,
};
pub use error::DungeonError;
pub use events::{DungeonLeft, DungeonStarted, DungeonStatueClaimed};
pub use instance::data::relax_time;
pub use instance::pass::{PassCond, PassInput, PassLogic, PassRule, PassState, PassTracker};
pub use instance::persistent::{PERSISTENT_ENTRY, PersistentDungeons, PersistentState};
pub use instance::{
    ChallengeLeftTimes, DungeonPhase, DungeonScene, StoryArrivalHook, TowerTime, apply_input,
    dungeon_of, pass_input,
};
pub use pinball::play_again;
pub use revive::points::{StepReviveHook, StoryRevive, activate_check_point, set_story_revive};
pub use revive::{
    DieOption, DungeonDeath, Killer, ReviveState, die_option, on_all_dead, revive_by_slip,
    revives_left, revives_used,
};
pub use settle::statue::StatuePlan;
pub use settle::{
    DungeonOutcome, DungeonSettled, FailReason, PlayerSettle, PlayerStats, SettleResult, settle,
};
pub use tower::{
    Moment, StarCond, TowerEnterFailed, TowerLevelPlan, TowerOutcome, TowerRun, TowerTeamSetUp,
    add_buff, count_time, enter_level, outcome, set_up_team, star_met, surrender,
};

pub const PLUGIN: Plugin = Plugin { name: "world-dungeon", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_world_gadget::PLUGIN);
    r.init_world(init);
    r.persist(PERSISTENT_ENTRY);
    r.persist(difficulty::LOWERED_ENTRY);
    r.on_event(instance::data::on_scene_init_finished);
    r.on_event(instance::on_challenge_finished);
    r.on_event(instance::on_entry_dropped);
    r.on_event(instance::on_group_monsters_cleared);
    r.on_event(instance::on_left_scene);
    r.on_event(instance::on_monster_died);
    r.on_event(instance::on_transfer_finished);
    r.on_event(enter::restart_invite::on_left_scene);
    r.on_event(tower::on_avatar_beaten);
    r.on_event(tower::on_challenge_finished);
    r.on_event(tower::on_challenge_started);
    r.on_event(tower::on_creature_hurt);
    r.on_event(tower::on_settled);
    r.on_event(tower::on_team_changed);
    r.on_event(tower::on_transfer_finished);
    r.on_event(enter::candidate::on_avatar_died);
    r.on_event(enter::candidate::on_invite_accept_move);
    r.on_event(enter::candidate::on_left_scene);
    r.on_event(enter::candidate::on_member_left);
    r.on_event(combat_end::on_transfer_finished);
    r.on_event(pinball::on_transfer_finished);
    r.on_player(PlayerPhase::Leaving, enter::candidate::on_leaving_world);
    r.on_notify(combat_end::on_client_removed);
    r.on_request(enter::candidate::on_change_avatar);
    r.on_request(enter::candidate::on_create);
    r.on_request(enter::candidate::on_invite);
    r.on_request(enter::candidate::on_kick);
    r.on_request(enter::candidate::on_leave);
    r.on_request(enter::candidate::on_reply_invite);
    r.on_request(enter::candidate::on_set_changing_avatar);
    r.on_request(enter::candidate::on_set_ready);
    r.on_request(handlers::on_die_option);
    r.on_request(difficulty::on_get);
    r.on_request(difficulty::on_lower);
    r.on_request(handlers::on_player_die);
    r.on_request(handlers::on_quit);
    r.on_request(handlers::on_restart);
    r.on_request(handlers::on_restart_invite_reply);
    r.on_request(pinball::on_settle);
    r.on_request(revive::points::on_slip_revive_point_activate);
    r.on_request(revive::points::on_way_point_activate);
}

fn init(world: &mut World, _: &WorldInit) {
    world.init_resource::<CandidateChecks>();
    world.init_resource::<CandidateTeam>();
    world.init_resource::<DungeonConfig>();
    world.init_resource::<tower::DespawnedLevels>();
    let mut hooks = world.resource_mut::<InfoHooks>();
    hooks.dungeon_id.push(instance::scene_dungeon_id);
    hooks.enter_notify.push(difficulty::on_enter_notify);
    hooks.joined.push(difficulty::on_joined);
    hooks.joining.push(enter::fresh::on_joining);
    // Ahead of world-group's hook, which drops a dungeon's groups unsaved.
    hooks
        .despawning
        .insert(0, instance::persistent::on_scene_despawning);
    // Ahead of the save too, so it keeps what the groups did on hearing the settle.
    hooks.despawning.insert(0, instance::on_scene_despawning);
    let mut views = world.resource_mut::<ViewHooks>();
    views.entered.push(difficulty::on_in_view);
}
