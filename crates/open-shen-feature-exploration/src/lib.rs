//! Open-world exploration, player side: area exploration, city reputation, the handbook.

mod conds;
mod daily;
pub mod explore;
pub mod investigation;
mod open_state;
mod persist;
pub mod proto;
pub mod reputation;
mod reward;
#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::PlayerEvent;
use open_shen_player_watcher::WatcherProgressed;
use open_shen_proto::Command;

/// The game's burst ranks; a test pins them to its table.
const RANK_INVESTIGATION: LoginRank = LoginRank(2200);
const RANK_REPUTATION: LoginRank = LoginRank(3900);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CityId(pub u32);

pub const PLUGIN: Plugin = Plugin {
    name: "feature-exploration",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.add(open_shen_player_watcher::PLUGIN);
    r.persist(persist::EXPLORE);
    r.persist(persist::REPUTATION);
    r.persist(persist::INVESTIGATION);
    r.init_world(|world, _| conds::register(world));
    r.on_player(PlayerPhase::Login, reputation::on_login);
    r.on_player(PlayerPhase::Login, investigation::on_login);
    r.on_event::<PlayerEvent>(investigation::on_player_event);
    r.on_event::<WatcherProgressed>(investigation::on_watcher_progressed);
    r.on_request(explore::on_get_area_explore_point);
    r.on_request(reputation::on_get_info);
    r.on_request(reputation::on_get_map_info);
    r.on_request(reputation::on_take_level_reward);
    r.on_request(reputation::on_take_explore_reward);
    r.on_request(reputation::on_take_parent_quest_reward);
    r.on_request(investigation::on_take_reward);
    r.on_request(investigation::on_take_target_reward);
    r.on_notify(investigation::on_mark_target_monster);
    r.login_notify(RANK_INVESTIGATION, investigation::notify_all);
    r.login_notify(RANK_REPUTATION, reputation::notify_all);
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
            ("RANK_INVESTIGATION", RANK_INVESTIGATION),
            ("RANK_REPUTATION", RANK_REPUTATION),
        ] {
            let line = format!("pub const {name}: LoginRank = LoginRank({});", rank.0);
            assert!(burst.contains(&line), "{line}");
        }
    }
}
