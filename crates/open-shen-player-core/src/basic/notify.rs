use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    OpenStateUpdateNotify, PlayerDataNotify, PlayerLevelRewardUpdateNotify,
};

use super::audit::{self, AuditKind};
use super::daily::FirstLoginToday;
use super::open_state::OpenStates;
use super::profile::Profile;
use super::props::{all_props, prop_value};

/// The basic part of the login burst, in the official `notifyAllData` order.
pub fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let to = Recipient::Player(uid);
    let data = PlayerDataNotify {
        prop_map: all_props(world, player)
            .into_iter()
            .map(|(prop, value)| (prop.id(), prop_value(prop, value)))
            .collect(),
        nick_name: world
            .get::<Profile>(player)
            .map(|profile| profile.nickname.clone())
            .unwrap_or_default(),
        server_time: world.resource::<WallClock>().now().0,
        is_first_login_today: world.get::<FirstLoginToday>(player).is_some(),
        ..Default::default()
    };
    send(world, to.clone(), data);
    audit::send_audit_data(world, player, AuditKind::Nickname);
    send(world, to.clone(), PlayerLevelRewardUpdateNotify::default());
    let open_state_map = world
        .get::<OpenStates>(player)
        .map(|states| states.iter().map(|(id, value)| (id.0, value)).collect())
        .unwrap_or_default();
    send(
        world,
        to,
        OpenStateUpdateNotify {
            open_state_map,
            ..Default::default()
        },
    );
    audit::send_audit_data(world, player, AuditKind::Signature);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;

    use super::*;
    use crate::basic::testing::{Harness, NOW};

    #[test]
    fn the_burst_sends_player_data_first_and_the_signature_audit_last() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        notify_all(&mut harness.world, player);
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(
            kinds,
            [
                MessageKind::PlayerDataNotify,
                MessageKind::PlayerNicknameAuditDataNotify,
                MessageKind::PlayerLevelRewardUpdateNotify,
                MessageKind::OpenStateUpdateNotify,
                MessageKind::PlayerSignatureAuditDataNotify,
            ]
        );
        let data = PlayerDataNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(data.server_time, NOW.0);
        assert!(data.is_first_login_today);
        assert_eq!(data.prop_map[&10013].val, 1);
        assert!(!data.prop_map.contains_key(&10015));
    }
}
