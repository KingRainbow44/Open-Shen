//! Achievements and the Archive (codex): watchers per achievement, rewards, codex unlocks.

pub mod achievement {
    pub(crate) mod claim;
    pub mod state;
    pub(crate) mod watch;
}
pub mod codex {
    pub(crate) mod handlers;
    pub mod index;
    pub mod record;
    pub mod state;
    pub mod types;
}
pub mod proto;
mod save;
#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::PlayerEvent;
use open_shen_proto::Command;

pub use achievement::watch::{AchievementMoved, status_code};
pub use codex::record::record;
pub use codex::types::{CodexInput, CodexType};
pub use save::{ACHIEVEMENTS, CODEX};

pub const PLUGIN: Plugin = Plugin {
    name: "feature-achievement",
    api: 1,
    build,
};

/// The game's burst ranks; a test pins them to its table.
const RANK_ACHIEVEMENT: LoginRank = LoginRank(3400);
const RANK_CODEX: LoginRank = LoginRank(3500);

fn build(r: &mut Registrar) {
    r.add(open_shen_player_watcher::PLUGIN);
    r.persist(ACHIEVEMENTS);
    r.persist(CODEX);
    r.init_world(achievement::watch::init);
    r.init_world(codex::index::init);
    r.init_world(codex::record::claim_book_op);
    r.on_player(PlayerPhase::Spawned, achievement::watch::on_spawned);
    r.on_player(PlayerPhase::Spawned, codex::record::backfill);
    r.on_player(PlayerPhase::Spawned, codex::record::fix_data);
    r.on_event(achievement::watch::on_progressed);
    r.on_event::<PlayerEvent>(codex::record::on_player_event);
    r.on_event(codex::record::on_parent_quest);
    r.on_event(codex::record::on_push_tips);
    r.on_request(achievement::claim::on_take_reward);
    r.on_request(achievement::claim::on_take_goal_reward);
    r.on_request(codex::handlers::on_query_kills);
    r.on_request(codex::handlers::on_view);
    r.on_request(codex::handlers::on_set_read);
    r.login_notify(RANK_ACHIEVEMENT, achievement::watch::notify_all);
    r.login_notify(RANK_CODEX, codex::handlers::notify_all);
}

pub(crate) fn send_to<M: Command>(world: &mut World, player: Entity, message: M) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    send(world, Recipient::Player(uid), message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_ranks_match_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");

        for (name, rank) in [
            ("RANK_ACHIEVEMENT", RANK_ACHIEVEMENT),
            ("RANK_CODEX", RANK_CODEX),
        ] {
            let line = format!("pub const {name}: LoginRank = LoginRank({});", rank.0);
            assert!(burst.contains(&line), "{line}");
        }
    }
}
