//! UGC stubs: music game beatmaps and the UGC dungeon editor answer at once and keep nothing.

mod dungeon;
mod music;

use open_shen_ecs::prelude::*;

/// Official `PlayerUgcComp` is the 63rd component built, rank 6300 in 031; a test pins it.
const RANK_UGC: LoginRank = LoginRank(6300);

pub const PLUGIN: Plugin = Plugin {
    name: "feature-ugc",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.on_request(music::get_ugc);
    r.on_request(music::save_ugc);
    r.on_request(dungeon::op_starred_dungeon);
    r.on_request(dungeon::op_starred_room);
    r.on_request(dungeon::create_candidate_team);
    r.on_request(dungeon::buy_item_in_shop);
    r.login_notify(RANK_UGC, music::notify_state);
    r.login_notify(RANK_UGC, dungeon::notify_starred);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_rank_matches_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");

        let line = format!("pub const RANK_UGC: LoginRank = LoginRank({});", RANK_UGC.0);
        assert!(burst.contains(&line), "{line}");
    }
}
