//! Each player's nickname at node, which command selectors and completion read.

use open_shen_ecs::prelude::{Entity, PlayerIndex, PlayerPhase, PlayerUid, Registrar, World};
use open_shen_player_core::basic::profile::Profile;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind, ProfileField};
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::{NicknameChangedNotify, PlayerNickname};
use open_shen_types::Uid;
use tracing::warn;

use crate::multi::ServerCalls;

pub(crate) fn register(r: &mut Registrar) {
    r.on_player(PlayerPhase::Login, report);
    r.on_event::<PlayerEvent>(on_player_event);
}

fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let field = ProfileField::Nickname;
    if event.kind == (PlayerEventKind::ProfileChanged { field }) {
        report(world, event.player);
    }
}

/// A world without `ServerCalls` is a test world with no broker, so it reports nothing.
fn report(world: &mut World, player: Entity) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    let Some(calls) = world.get_resource::<ServerCalls>().cloned() else {
        return;
    };

    let notify = NicknameChangedNotify {
        players: vec![player_nickname(world, uid, player)],
        ..NicknameChangedNotify::default()
    };

    let sender = calls.clone();
    let publish = async move {
        let topic = &node::PLAYER_NICKNAME;
        sender.publish_node(uid, topic, &notify).await
    };

    calls.spawn_then(publish, move |_, sent| {
        if let Err(error) = sent {
            warn!("nickname of {uid} not reported to node: {error}");
        }
    });
}

/// Every player's nickname in this world, which a re-announce sends node again.
pub(crate) fn nicknames(world: &World) -> Vec<PlayerNickname> {
    let index = world.resource::<PlayerIndex>();
    let players = index.iter();
    players
        .map(|(uid, player)| player_nickname(world, uid, player))
        .collect()
}

fn player_nickname(world: &World, uid: Uid, player: Entity) -> PlayerNickname {
    let profile = world.get::<Profile>(player);
    PlayerNickname {
        uid: uid.0,
        nickname: profile
            .map(|profile| profile.nickname.clone())
            .unwrap_or_default(),
        ..PlayerNickname::default()
    }
}
