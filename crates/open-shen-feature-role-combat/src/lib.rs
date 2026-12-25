//! The Imaginarium Theater ("role combat" in the client), player side: seasons, casts, the run.

mod echo;
mod event;
mod fight;
mod handlers;
mod persist;
pub mod proto;
mod record;
mod run;
mod schedule;
#[cfg(test)]
mod testing;
mod watchers;
mod wire;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::open_state::OpenStateId;

pub use echo::EchoLevelId;
pub use echo::trial::{
    EchoEntry, EchoTeam, arrive_in_echo, begin_echo, check_echo, clear_echo_phase, echo_team,
    echo_waves, leave_echo, next_echo_phase, on_echo_won, restart_echo,
};
pub use event::blessing::ActBlessings;
pub use fight::settle::{ActOutcome, ActReport, on_act_settled};
pub use fight::target::{ReactionKind, count_kill, count_reaction};
pub use fight::wave::{ActFight, ActMonster, ActRule, ActWaves, act_fight};
pub use fight::{
    act_blessings, act_dungeon, act_team, act_under_way, arrive_in_act, begin_act, has_run,
    leave_act, season_over,
};
pub use handlers::{clear_finished_run, reset_run, surrender};
pub use run::cast::CastSource;
pub use run::guest::lend_guests;

/// 7.2 `OPEN_STATE_ROLE_COMBAT`, opened by quest 7067602.
pub const OPEN_STATE: OpenStateId = OpenStateId(4700);

/// No 3.4 component, and a test pins it to the game's table.
const RANK_ROLE_COMBAT: LoginRank = LoginRank(7000);
/// Behind the Theater, pinned like it.
const RANK_CHAR_MASTER: LoginRank = LoginRank(7100);

/// A season: its row, and how often that ran before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScheduleId {
    pub id: u32,
    pub repeat: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DifficultyId(pub u32);

/// A `TrialAvatarExcelConfigData` id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TrialAvatarId(pub u32);

pub const PLUGIN: Plugin = Plugin { name: "feature-role-combat", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.add(open_shen_player_watcher::PLUGIN);
    r.persist(persist::RUN);
    r.persist(persist::RECORD);
    r.persist(echo::persist::ECHO);
    r.on_player(PlayerPhase::Login, handlers::on_login);
    r.on_request(handlers::on_open_page);
    r.on_request(handlers::on_trial_avatar_preview);
    r.on_request(handlers::on_get_rent_count);
    r.on_request(handlers::on_select_avatar);
    r.on_request(handlers::on_set_fight_team);
    r.on_request(event::handlers::on_select_reward_avatar);
    r.on_request(event::handlers::on_refresh_reward_avatar);
    r.on_request(event::handlers::on_select_event);
    r.on_request(event::handlers::on_event_detail);
    r.on_request(event::handlers::on_select_card);
    r.on_request(event::handlers::on_redraw_card);
    r.on_request(event::handlers::on_skip_card);
    r.on_request(record::claim::on_take_star_reward);
    r.on_request(record::claim::on_take_reward);
    r.on_request(record::claim::on_take_one_off_reward);
    r.on_request(echo::handlers::on_take_key);
    r.on_request(echo::handlers::on_unlock_level);
    r.on_request(echo::handlers::on_view_level);
    r.on_request(echo::handlers::on_view_mark);
    r.on_request(echo::handlers::on_preview);
    r.on_request_fallback(handlers::on_start_fight);
    r.on_request_fallback(handlers::on_quit_stage);
    r.login_notify(RANK_ROLE_COMBAT, handlers::notify_login);
    r.login_notify(RANK_CHAR_MASTER, echo::handlers::notify_data);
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
