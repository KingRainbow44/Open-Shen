//! UGC stubs: beatmaps, custom dungeons and the UGC dungeon editor answer at once, keep nothing.

mod custom;
mod dungeon;
mod handbook;
mod music;

use open_shen_ecs::prelude::*;

/// The 63rd component built at login, rank 6300.
///
/// A test pins it.
const RANK_UGC: LoginRank = LoginRank(6300);

pub const PLUGIN: Plugin = Plugin { name: "feature-ugc", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.add(open_shen_player_watcher::PLUGIN);

    r.on_player(PlayerPhase::Login, handbook::on_login);
    r.on_request(music::get_ugc);
    r.on_request(music::save_ugc);
    r.on_request(music::check_state);
    r.on_request(music::check_update);
    r.on_request(music::get_brief);
    r.on_request(music::publish_ugc);
    r.on_request(music::del_ugc);
    r.on_request(music::vote);
    r.on_request(custom::get_custom_dungeon);
    r.on_request(custom::get_recommend);
    r.on_request(custom::get_store);
    r.on_request(custom::search);
    r.on_request(custom::enter);
    r.on_request(custom::try_room);
    r.on_request(custom::save_room);
    r.on_request(custom::change_room);
    r.on_request(custom::publish);
    r.on_request(custom::remove);
    r.on_request(custom::store);
    r.on_request(custom::like);
    r.on_request(custom::replay);
    r.on_request(custom::back_play_official);
    r.on_request(custom::exit_try);
    r.on_request(custom::out_stuck);
    r.on_request(dungeon::check_feature_switch);
    r.on_request(dungeon::get_brief_list);
    r.on_request(dungeon::op_starred_dungeon);
    r.on_request(dungeon::op_starred_room);
    r.on_request(dungeon::create_candidate_team);
    r.on_request(dungeon::buy_item_in_shop);
    r.on_request(dungeon::enter);
    r.on_request(dungeon::add_new);
    r.on_request(dungeon::save_data);
    r.on_request(dungeon::del);
    r.on_request(dungeon::change_edit_room);
    r.on_request(dungeon::edit);
    r.on_request(dungeon::save_deployment);
    r.on_request(dungeon::exit_stuck);
    r.on_request(dungeon::switch_room);
    r.on_request(dungeon::reply_switch_room_invite);
    r.on_request(dungeon::restart);
    r.on_request(dungeon::back_to_edit);
    r.on_request(dungeon::set_up_avatar_team);
    r.on_request(dungeon::import);
    r.on_request(dungeon::get_shop_gadget_info);
    r.on_request(dungeon::buy_tower);
    r.on_request(dungeon::assemble_buff);
    r.on_request(dungeon::open_chest);
    r.on_request(dungeon::tower_level_up);
    r.on_request(dungeon::tower_remove);
    r.on_request(dungeon::publish);
    r.on_request(dungeon::change_published_setting);
    r.on_request(dungeon::like);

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
