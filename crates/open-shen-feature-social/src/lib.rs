//! Social: the server contact in every friend list and private chat with it.

pub mod chat;
pub mod contact;
pub mod friends;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::PrivateChatReq;

pub const PLUGIN: Plugin = Plugin {
    name: "feature-social",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.init_world(contact::init);
    r.on_request(friends::on_get_friend_list);
    r.on_notify::<PrivateChatReq>(chat::on_private_chat);
    r.on_request(chat::on_pull_private_chat);
    r.on_request(chat::on_pull_recent_chat);
    r.on_request(chat::on_read_private_chat);
}
