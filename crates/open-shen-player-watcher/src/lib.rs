//! Per-player watchers: the progress engine behind every "do X, N times" goal, and push tips.

pub mod api;
mod client;
pub mod event;
pub mod global;
pub mod input;
mod persist;
pub mod proto;
pub mod report;
pub mod state;
pub mod table;
#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::PlayerEvent;

pub use api::{
    Step, add, add_all, add_from, add_raw, delete, delete_kind, finish, progress, remove, report,
    report_with, report_with_cx, saved_progress, set_leaf_refresh,
};
pub use event::{PushTipsChanged, WatcherProgressed};
pub use global::legend::LEGENDS;
pub use global::{on_current_avatar_changed, on_gcg_level_up};
pub use input::{ChallengeSuccess, SceneClass, WatcherEvent, WeeklyBoss, feed};
pub use persist::WATCHERS;
pub use state::{WatcherConfig, WatcherId, WatcherKind, WatcherProgress, WatcherStatus, Watchers};

pub const PLUGIN: Plugin = Plugin { name: "player-watcher", api: 1, build };

/// The game's `RANK_WATCHER`, which a test pins to the game's burst table.
const BURST_RANK: LoginRank = LoginRank(2400);

fn build(registrar: &mut Registrar) {
    registrar.add(open_shen_player_core::PLUGIN);
    registrar.persist(WATCHERS);
    registrar.persist(LEGENDS);
    registrar.on_player(PlayerPhase::Spawned, global::world_watcher::on_spawned);
    registrar.on_player(PlayerPhase::Login, input::stats::start_interval);
    registrar.login_notify(BURST_RANK, login_burst);
    registrar.on_event::<PlayerEvent>(input::on_player_event);
    registrar.on_event::<PlayerEvent>(client::on_player_event);
    registrar.on_notify(client::on_event_notify);
    registrar.on_notify(client::on_event_type_notify);
    registrar.on_notify(client::stage::on_event_stage_notify);
    registrar.on_request(global::push_tips::on_get_reward);
    registrar.on_request(global::push_tips::on_read_finish);
    registrar.on_event::<WatcherProgressed>(global::world_watcher::on_progressed);
    registrar.on_request(global::world_watcher::on_take);
    registrar.on_request(global::world_watcher::on_take_batch);
    registrar.on_request(global::legend::on_see);
    registrar.on_request(global::legend::on_take_reward);
    registrar.on_request(global::legend::on_view);
}

/// After every owner's `Login` hook re-added its watchers, so the lists are complete.
fn login_burst(world: &mut World, player: Entity) {
    global::login_pass(world, player);
    world
        .entity_mut(player)
        .entry::<Watchers>()
        .or_default()
        .into_mut()
        .announced = state::Announced::Yes;

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let watchers = client::all_data(world, player);
    let tips = global::push_tips::all_data(world, player);
    let catalogs = global::catalog_all_data(world, player);
    let world_watchers = global::world_watcher::all_data(world, player);
    send(world, Recipient::Player(uid), watchers);
    send(world, Recipient::Player(uid), tips);
    send(world, Recipient::Player(uid), catalogs);
    send(world, Recipient::Player(uid), world_watchers);
    global::legend::notify(world, player);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_rank_matches_the_game_s_watcher_rank() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");
        assert!(burst.contains("pub const RANK_WATCHER: LoginRank = LoginRank(2400);"));
        assert_eq!(BURST_RANK, LoginRank(2400));
    }
}
