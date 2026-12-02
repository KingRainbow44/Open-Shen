//! Matchmaking, player side: the match state and its packets, bans, drafts and play records.

pub mod draft;
pub mod events;
pub mod facts;
pub mod invite;
pub mod join;
pub mod match_state;
pub mod mp_play;
pub mod mp_play_battle;
mod persist;
pub mod play;
pub mod proto;
pub mod punish;
pub mod request;
pub mod scene_play;
#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::PlayerStartMatchReq;

/// Official `World::isWorldFull`.
pub const MAX_WORLD_PLAYERS: usize = 4;

/// The game's burst rank of official `PlayerScenePlayComp`; a test pins it to the table.
const RANK_SCENE_PLAY: LoginRank = LoginRank(4200);

pub const PLUGIN: Plugin = Plugin {
    name: "feature-match",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.persist(persist::MATCH);
    r.init_world(|world, _| {
        world.init_resource::<punish::HideAndSeekMatch>();
    });
    r.on_player(PlayerPhase::Leaving, on_leaving);
    r.on_notify::<PlayerStartMatchReq>(request::on_start);
    r.on_request(request::on_cancel);
    r.on_request(request::on_confirm);
    r.on_request(punish::on_ban_info);
    r.on_request(draft::on_owner_start);
    r.on_request(draft::on_guest_reply_invite);
    r.on_request(draft::on_guest_reply_twice_confirm);
    r.on_request(mp_play::on_owner_check);
    r.on_request(mp_play::on_owner_start_invite);
    r.on_request(mp_play::on_guest_reply);
    r.on_request(scene_play::on_owner_check);
    r.on_request(scene_play::on_owner_start_invite);
    r.on_request(scene_play::on_guest_reply);
    r.login_notify(RANK_SCENE_PLAY, play::notify_scene_plays);
}

fn on_leaving(world: &mut World, player: Entity) {
    request::on_leaving(world, player);
    invite::finish(world, player);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scene_play_burst_rank_matches_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");
        let line = format!(
            "pub const RANK_SCENE_PLAY: LoginRank = LoginRank({});",
            RANK_SCENE_PLAY.0
        );
        assert!(burst.contains(&line), "{line}");
    }
}
