//! Per-player quest state: sub and parent quests, chapters, quest and global vars.

mod abyss_war;
pub mod accept_text;
mod anecdote;
pub mod api;
pub mod bargain;
pub mod chain;
mod chapter;
mod check;
pub mod cond;
mod cond_meet;
mod config;
mod config_time;
pub mod content;
pub mod coop;
pub mod daily;
pub mod error;
pub mod event;
pub mod exec;
pub mod exec_state;
pub mod gate;
pub mod giving;
mod handler;
mod handlers;
pub mod inference;
pub mod intent;
mod lifecycle;
pub mod notify;
pub mod occupancy;
mod ops;
mod persist;
mod persist_tasks;
pub mod personal_line;
pub mod proto;
pub mod rand_task;
pub mod random;
pub mod reads;
mod rename;
pub mod report;
mod reward;
mod rewind;
pub mod scripts;
pub mod shape;
pub mod state;
pub mod talk;
#[cfg(test)]
mod testing;
mod time_var;
mod tribal;
pub mod trigger;
pub mod vars;

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::basic::cond::{CondKind, register_cond};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_resources::ResourcePack;

pub use api::{
    accept, cancel_parent, check_state, clear_parent, force_accept, force_fail, force_finish,
    force_finish_parent, is_quest_finished, parent_state, rollback_parent, rollback_refuses,
    rollback_removes, state,
};
pub use config::QuestConfig;
pub use error::QuestError;
pub use exec::QuestExecFailures;
pub use exec_state::EXEC_STATE;
pub use gate::{BlockReason, BlockReasonKind, Gate, HandlerKind, Startability, startability};
pub use handler::{Needs, Provenance};
pub use ops::AcceptSource;
pub use persist::QUEST_BOOK;
pub use persist_tasks::{COOP, DAILY_TASKS, GIVINGS, PERSONAL_LINES, RAND_TASKS, TALKS};
pub use reads::WorldReads;
pub use rewind::{PendingRewindMove, take_rewind_move};
pub use scripts::QuestScripts;
pub use trigger::{Entered, IrodoriKind, QuestTrigger, lua_notify, trigger};
pub use vars::{quest_global_var, quest_var, set_global_var};

pub const PLUGIN: Plugin = Plugin { name: "player-quest", api: 1, build };

/// The burst rank quests run at, the game's `RANK_QUEST`.
///
/// A test pins it to the game's burst table.
const BURST_RANK: LoginRank = LoginRank(700);
/// The game's `RANK_TALK` and `RANK_GIVING`.
///
/// The same test pins them.
const TALK_RANK: LoginRank = LoginRank(800);
const GIVING_RANK: LoginRank = LoginRank(2000);
/// The game's `RANK_DAILY_TASK`, pinned by the same test.
const DAILY_TASK_RANK: LoginRank = LoginRank(1700);
const COOP_RANK: LoginRank = LoginRank(4100);

fn build(registrar: &mut Registrar) {
    registrar.add(open_shen_player_core::PLUGIN);
    registrar.init_world(init_world);
    registrar.persist(QUEST_BOOK);
    registrar.persist(TALKS);
    registrar.persist(GIVINGS);
    registrar.persist(DAILY_TASKS);
    registrar.persist(PERSONAL_LINES);
    registrar.persist(RAND_TASKS);
    registrar.persist(COOP);
    registrar.persist(EXEC_STATE);
    registrar.on_player(PlayerPhase::Login, exec::clear_ended_trials_on_login);
    registrar.on_player(PlayerPhase::Login, lifecycle::refresh_on_login);
    registrar.on_player(PlayerPhase::Login, time_var::on_login);
    registrar.on_player(PlayerPhase::Login, lifecycle::unlock_finished_pictures);
    registrar.on_player(PlayerPhase::Login, daily::on_login);
    registrar.on_player(PlayerPhase::Login, personal_line::on_login);
    registrar.on_player(PlayerPhase::Login, coop::on_login);
    registrar.on_player(PlayerPhase::Leaving, daily::on_leaving);
    registrar.login_notify(BURST_RANK, notify::notify_all);
    registrar.login_notify(TALK_RANK, talk::notify_all);
    registrar.login_notify(DAILY_TASK_RANK, daily::notify_all);
    registrar.login_notify(GIVING_RANK, giving::notify_all);
    registrar.login_notify(COOP_RANK, coop::notify_all);
    registrar.on_event::<event::TalkFinished>(daily::on_talk_finished);
    registrar.on_event::<event::QuestStateChanged>(on_quest_state_changed);
    registrar.on_event::<event::DailyTaskFinished>(personal_line::on_daily_task_finished);
    registrar.on_event::<event::ParentQuestStateChanged>(daily::on_parent_quest_changed);
    registrar.on_event::<event::ParentQuestStateChanged>(anecdote::on_parent_quest_changed);
    registrar.on_event::<PlayerEvent>(on_player_event);
    registrar.on_event::<WallClockRewound>(time_var::on_clock_rewound);
    registrar.on_request(vars::on_update_quest_var);
    registrar.on_request(handlers::on_add_content_progress);
    registrar.on_request(handlers::on_get_video_key);
    registrar.on_request(handlers::on_get_game_time_locked_quest_list);
    registrar.on_request(occupancy::on_get_lacking_resource);
    registrar.on_notify(abyss_war::on_start_level);
    registrar.on_notify(abyss_war::on_set_limit_region);
    registrar.on_request(abyss_war::on_account);
    registrar.on_request(anecdote::on_get_data);
    registrar.on_request(anecdote::on_finish);
    registrar.on_request(rename::on_rename_avatar);
    registrar.on_request(rename::on_rename_misc);
    registrar.on_request(check::on_check);
    registrar.on_request(daily::on_filter_city);
    registrar.on_request(daily::on_take_attendance_reward);
    registrar.on_request(daily::on_take_score_reward);
    registrar.on_request(inference::on_interpret);
    registrar.on_request(inference::on_associate);
    registrar.on_request(inference::on_submit);
    registrar.on_request(talk::on_npc_talk);
    registrar.on_request(talk::on_meet_npc);
    registrar.on_request(giving::on_item_giving);
    registrar.on_request(giving::on_take_back);
    registrar.on_request(bargain::on_offer_price);
    registrar.on_request(bargain::on_get_data);
    registrar.on_request(bargain::on_get_all_activated);
    registrar.on_request(personal_line::on_unlock);
    registrar.on_request(personal_line::on_redeem);
    registrar.on_request(personal_line::on_all_data);
    registrar.on_request(coop::on_unlock_chapter);
    registrar.on_request(coop::on_start_point);
    registrar.on_request(coop::on_save_main_coop);
    registrar.on_request(coop::on_finish_main_coop);
    registrar.on_request(coop::on_cancel_task);
    registrar.on_request(coop::on_take_reward);
    registrar.on_request(coop::on_save_dialog);
    registrar.on_request(coop::on_set_viewed);
}

fn init_world(world: &mut World, _: &WorldInit) {
    register_cond(world, CondKind::QuestFinished, api::quest_finished_cond);
    register_cond(
        world,
        CondKind::MainQuestFinished,
        api::main_quest_finished_cond,
    );
}

fn on_player_event(world: &mut World, event: &PlayerEvent) {
    match event.kind {
        PlayerEventKind::DailyRefresh { .. } => {
            refresh_today_finish_count(world, event.player);
            daily::try_refresh(world, event.player, daily::Tell::Client);
            daily::on_daily_reset(world, event.player);
        }
        PlayerEventKind::ItemsLost { .. } => {
            trigger::on_player_event(world, event);
            daily::on_items_lost(world, event);
        }
        PlayerEventKind::LevelUp { .. } => {
            trigger::on_player_event(world, event);
            personal_line::refresh(world, event.player);
            coop::refresh(world, event.player);
        }
        _ => trigger::on_player_event(world, event),
    }
}

fn on_quest_state_changed(world: &mut World, event: &event::QuestStateChanged) {
    if event.state != state::QuestState::Finished {
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    daily::on_quest_finished(world, player, event.quest_id);
    personal_line::on_quest_finished(world, player, event.quest_id);
    coop::on_quest_finished(world, player, event.quest_id);
    coop::refresh(world, player);
}

/// Refreshes a parent quest's today finish count at the daily reset.
fn refresh_today_finish_count(world: &mut World, player: Entity) {
    if let Some(mut book) = world.get_mut::<state::QuestBook>(player) {
        for parent in book.parents.values_mut() {
            parent.today_finish_count = 0;
        }
    }
}

pub(crate) fn tables(world: &World) -> Arc<ResourcePack> {
    world.resource::<GameData>().0.clone()
}

/// The registry's plugin names, empty in a world built without one.
pub(crate) fn plugins(world: &World) -> Vec<&'static str> {
    world
        .get_resource::<RegistryRef>()
        .map(|registry| registry.0.plugins().to_vec())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_rank_matches_the_game_s_quest_rank() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");
        assert!(burst.contains("pub const RANK_QUEST: LoginRank = LoginRank(700);"));
        assert_eq!(BURST_RANK, LoginRank(700));
        assert!(burst.contains("pub const RANK_TALK: LoginRank = LoginRank(800);"));
        assert!(burst.contains("pub const RANK_GIVING: LoginRank = LoginRank(2000);"));
        assert_eq!((TALK_RANK, GIVING_RANK), (LoginRank(800), LoginRank(2000)));
        assert!(burst.contains("pub const RANK_DAILY_TASK: LoginRank = LoginRank(1700);"));
        assert_eq!(DAILY_TASK_RANK, LoginRank(1700));
        assert!(burst.contains("pub const RANK_COOP: LoginRank = LoginRank(4100);"));
        assert_eq!(COOP_RANK, LoginRank(4100));
    }
}
