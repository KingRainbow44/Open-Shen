//! Stellar Reunion, player side: eligibility, sign-in, mission watchers and the privilege.

mod config;
mod handlers;
mod persist;
pub mod proto;
mod record;

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::PlayerEvent;
use open_shen_player_watcher::WatcherProgressed;

pub use config::PrivilegeKind;
pub use record::Reunion;

/// Official `PlayerReunionComp`'s index; a test pins it to the game's table.
const RANK_REUNION: LoginRank = LoginRank(4500);

/// The world's answers; until the seam installs them every login is a fresh one.
#[derive(Resource, Clone, Copy)]
pub struct ReunionReads {
    /// Official `Player::isRelogin`: a held player taken back.
    pub is_relogin: fn(&World, Entity) -> bool,
}

impl Default for ReunionReads {
    fn default() -> Self {
        Self {
            is_relogin: |_, _| false,
        }
    }
}

pub const PLUGIN: Plugin = Plugin {
    name: "feature-reunion",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.add(open_shen_player_watcher::PLUGIN);
    r.persist(persist::REUNION);
    r.on_player(PlayerPhase::Login, handlers::on_login);
    r.login_notify(RANK_REUNION, handlers::notify_login);
    r.on_event::<PlayerEvent>(handlers::on_player_event);
    r.on_event::<WatcherProgressed>(handlers::on_watcher_progressed);
    r.on_event::<WatcherProgressed>(handlers::on_v2_watcher_progressed);
    r.on_event::<WatcherProgressed>(handlers::on_gift_watcher_progressed);
    r.on_request(handlers::on_brief_info);
    r.on_request(handlers::on_sign_in_info);
    r.on_request(handlers::on_take_sign_in);
    r.on_request(handlers::on_mission_info);
    r.on_request(handlers::on_take_watcher);
    r.on_request(handlers::on_take_mission);
    r.on_request(handlers::on_take_all_sign_in);
    r.on_request(handlers::on_take_gift_task);
    r.on_request(handlers::on_take_gift_rewards);
}

/// Official `isReunionPrivilegeValid`: a running reunion with a use left today that covers it.
pub fn privilege_valid(world: &World, player: Entity, kind: PrivilegeKind, sub_type: &str) -> bool {
    let Some(active) = world
        .get::<Reunion>(player)
        .and_then(|record| record.active.as_ref())
    else {
        return false;
    };
    let now = world.resource::<WallClock>().now();
    let pack = world.resource::<GameData>().0.clone();
    let tables = &pack.activity().reunion;

    !active.is_finished(now)
        && active.remaining_privilege(tables) > 0
        && active.privilege_matches(tables, kind, sub_type)
}

/// Official `addPrivilegeCount` after a doubled claim; false while no reunion runs.
pub fn use_privilege(world: &mut World, player: Entity) -> bool {
    handlers::use_privilege(world, player)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_rank_matches_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");

        let line = format!(
            "pub const RANK_REUNION: LoginRank = LoginRank({});",
            RANK_REUNION.0
        );
        assert!(burst.contains(&line), "{line}");
    }
}
