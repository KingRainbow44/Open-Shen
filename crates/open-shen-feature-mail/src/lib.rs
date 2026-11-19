//! Mail: the cached mailbox, the client's mail requests, first-login and bag overflow mails.

pub mod cache;
mod handlers;
pub mod intent;
pub mod reply;
pub mod system;
#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ChangeMailStarNotify, DelMailReq, GetAllMailNotify, GetAllMailReq, GetMailItemReq,
    ReadMailNotify,
};

pub const PLUGIN: Plugin = Plugin {
    name: "feature-mail",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.init_world(system::init);
    r.on_player(PlayerPhase::Spawned, reply::on_spawned);
    r.on_player(PlayerPhase::FirstLogin, system::on_first_login);
    r.on_notify::<GetAllMailReq>(handlers::on_get_all_mail);
    r.on_notify::<GetAllMailNotify>(handlers::on_get_all_mail_notify);
    r.on_notify::<ReadMailNotify>(handlers::on_read_mail);
    r.on_notify::<ChangeMailStarNotify>(handlers::on_change_mail_star);
    r.on_notify::<DelMailReq>(handlers::on_del_mail);
    r.on_notify::<GetMailItemReq>(handlers::on_get_mail_item);
}
