//! The Imaginarium Theater ("role combat" in the client), player side: seasons, casts, the run.

mod between;
mod cast;
mod claim;
mod fight;
mod handlers;
mod persist;
pub mod proto;
mod run;
mod schedule;
mod settle;
mod target;
#[cfg(test)]
mod testing;
mod wave;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::open_state::OpenStateId;

pub use cast::CastSource;
pub use fight::{
    act_dungeon, act_team, act_under_way, arrive_in_act, begin_act, has_run, leave_act, season_over,
};
pub use handlers::{clear_finished_run, reset_run, surrender};
pub use settle::{ActOutcome, on_act_settled};
pub use target::{ReactionKind, count_reaction};
pub use wave::{ActWaves, NextWave, act_waves};

/// 7.2 `OPEN_STATE_ROLE_COMBAT`, opened by quest 7067602.
pub const OPEN_STATE: OpenStateId = OpenStateId(4700);

/// No 3.4 component; a test pins it to the game's table.
const RANK_ROLE_COMBAT: LoginRank = LoginRank(7000);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScheduleId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DifficultyId(pub u32);

/// A `TrialAvatarExcelConfigData` id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TrialAvatarId(pub u32);

pub const PLUGIN: Plugin = Plugin {
    name: "feature-role-combat",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.persist(persist::RUN);
    r.on_player(PlayerPhase::Login, handlers::on_login);
    r.on_request(handlers::on_open_page);
    r.on_request(handlers::on_trial_avatar_preview);
    r.on_request(handlers::on_get_rent_count);
    r.on_request(handlers::on_select_avatar);
    r.on_request(handlers::on_set_fight_team);
    r.on_request(between::on_select_reward_avatar);
    r.on_request(between::on_refresh_reward_avatar);
    r.on_request(between::on_select_event);
    r.on_request(between::on_event_detail);
    r.on_request(between::on_select_card);
    r.on_request(between::on_redraw_card);
    r.on_request(between::on_skip_card);
    r.on_request(claim::on_take_star_reward);
    r.on_request(claim::on_take_reward);
    r.on_request(claim::on_take_one_off_reward);
    r.on_request_fallback(handlers::on_start_fight);
    r.on_request_fallback(handlers::on_quit_stage);
    r.login_notify(RANK_ROLE_COMBAT, handlers::notify_login);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_rank_matches_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");

        let line = format!(
            "pub const RANK_ROLE_COMBAT: LoginRank = LoginRank({});",
            RANK_ROLE_COMBAT.0
        );
        assert!(burst.contains(&line), "{line}");
    }
}
