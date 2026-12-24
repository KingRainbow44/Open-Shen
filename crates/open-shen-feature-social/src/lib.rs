//! Social: friends, profiles, the showcase and chat through multi, and the server contact.

pub mod call;
pub mod chat;
pub mod friends;
pub mod profile;
pub mod proto;
pub mod save;
#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AddBlacklistReq, AskAddFriendReq, DealAddFriendReq, DeleteFriendReq, GetBeyondPlayerInfoReq,
    GetFriendShowAvatarInfoReq, GetPlayerAskFriendListReq, GetPlayerBlacklistReq,
    GetPlayerFriendListReq, GetPlayerSocialDetailReq, PrivateChatReq, PullPrivateChatReq,
    PullRecentChatReq, RemoveBlacklistReq, SetFriendRemarkNameReq,
};

pub const PLUGIN: Plugin = Plugin { name: "feature-social", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.on_player(PlayerPhase::Spawned, friends::cache::on_spawned);
    r.init_world(|world, _| {
        world.init_resource::<profile::BriefHooks>();
    });
    r.persist(save::SHOWCASE);
    r.persist(save::EMOJI_COLLECTION);
    r.on_notify::<GetPlayerFriendListReq>(friends::on_get_friend_list);
    r.on_notify::<GetPlayerAskFriendListReq>(friends::on_get_ask_friend_list);
    r.on_notify::<AskAddFriendReq>(friends::on_ask_add_friend);
    r.on_notify::<DealAddFriendReq>(friends::on_deal_add_friend);
    r.on_notify::<DeleteFriendReq>(friends::on_delete_friend);
    r.on_notify::<AddBlacklistReq>(friends::on_add_blacklist);
    r.on_notify::<RemoveBlacklistReq>(friends::on_remove_blacklist);
    r.on_notify::<GetPlayerBlacklistReq>(friends::on_get_blacklist);
    r.on_notify::<SetFriendRemarkNameReq>(friends::on_set_remark);
    r.on_request(friends::on_get_recent_mp_players);
    r.on_notify::<GetBeyondPlayerInfoReq>(friends::on_get_beyond_player_info);
    r.on_request(friends::on_get_beyond_player_social_info);
    r.on_request(friends::on_player_report);
    r.on_notify::<GetPlayerSocialDetailReq>(profile::on_get_social_detail);
    r.on_request(profile::showcase::on_update_show_avatars);
    r.on_request(profile::showcase::on_update_show_name_cards);
    r.on_notify::<GetFriendShowAvatarInfoReq>(profile::showcase::on_get_show_avatar_info);
    r.on_notify::<PrivateChatReq>(chat::on_private_chat);
    r.on_notify::<PullPrivateChatReq>(chat::on_pull_private_chat);
    r.on_notify::<PullRecentChatReq>(chat::on_pull_recent_chat);
    r.on_request(chat::on_read_private_chat);
    r.on_request(chat::on_get_emoji_collection);
    r.on_request(chat::on_set_emoji_collection);
    r.on_request(chat::stranger::on_set_setting);
    r.on_request(chat::stranger::on_pull);
    r.on_request(chat::stranger::on_chat);
    r.on_event::<WallClockRewound>(chat::on_clock_rewound);
}
