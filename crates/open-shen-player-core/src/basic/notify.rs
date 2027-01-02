use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    OpenStateUpdateNotify, PlayerDataNotify, PlayerLevelRewardUpdateNotify,
};
use open_shen_types::UnixMillis;

use super::daily::DailyRules;
use super::level::LevelRewardsTaken;
use super::open_state::OpenStates;
use super::profile::Profile;
use super::profile::audit::{self, AuditKind};
use super::props::{all_props, prop_value};
use super::red_point;
use super::time::LoginTimes;

/// `[game] region_id`, which is 0 unless the world preset sets it.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RegionId(pub u32);

/// The basic part of the login burst, in its fixed order.
pub fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let recipient = Recipient::Player(uid);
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
        is_first_login_today: first_login_today(world, player),
        region_id: world.resource::<RegionId>().0,
        ..Default::default()
    };

    send(world, recipient.clone(), data);
    audit::send_audit_data(world, player, AuditKind::Nickname);
    let level_list = world
        .get::<LevelRewardsTaken>(player)
        .map(|taken| taken.0.iter().copied().collect())
        .unwrap_or_default();
    send(
        world,
        recipient.clone(),
        PlayerLevelRewardUpdateNotify { level_list, ..Default::default() },
    );
    let open_state_map = world
        .get::<OpenStates>(player)
        .map(|states| states.iter().map(|(id, value)| (id.0, value)).collect())
        .unwrap_or_default();
    send(
        world,
        recipient.clone(),
        OpenStateUpdateNotify { open_state_map, ..Default::default() },
    );
    red_point::notify(world, player, recipient);
    audit::send_audit_data(world, player, AuditKind::Signature);
}

/// No earlier login, or one on another day turning at midnight.
fn first_login_today(world: &World, player: Entity) -> bool {
    let times = world.get::<LoginTimes>(player).copied().unwrap_or_default();
    let zone = world.resource::<DailyRules>().timezone;

    times.last == UnixMillis::default()
        || zone.local_day(times.last, 0) != zone.local_day(times.cur, 0)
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
                MessageKind::SeenRedPointNotify,
                MessageKind::PlayerSignatureAuditDataNotify,
            ]
        );
        let data = PlayerDataNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(data.server_time, NOW.0);
        assert!(data.is_first_login_today);
        assert_eq!(data.prop_map[&10013].val, 1);
        assert_eq!(data.prop_map[&10015].val, 0);
        assert_eq!(data.region_id, 0);
        let rewards = PlayerLevelRewardUpdateNotify::try_from(sent[2].clone()).unwrap();
        assert!(rewards.level_list.is_empty());
    }

    #[test]
    fn the_burst_sends_the_region_id_and_the_taken_level_rewards() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.world.insert_resource(RegionId(7));
        let taken = LevelRewardsTaken([20, 5, 10].into());
        harness.world.entity_mut(player).insert(taken);
        notify_all(&mut harness.world, player);
        let sent = harness.sent();
        let data = PlayerDataNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(data.region_id, 7);
        let rewards = PlayerLevelRewardUpdateNotify::try_from(sent[2].clone()).unwrap();
        assert_eq!(rewards.level_list, [5, 10, 20]);
    }

    fn first_today(harness: &mut Harness, last: UnixMillis, cur: UnixMillis) -> bool {
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert(LoginTimes { last, cur });
        notify_all(&mut harness.world, player);

        let data = PlayerDataNotify::try_from(harness.sent()[0].clone()).unwrap();

        data.is_first_login_today
    }

    #[test]
    fn the_first_login_of_the_day_turns_at_midnight_not_at_the_reset() {
        let mut harness = Harness::spawned();
        let hour = |hours: i64| UnixMillis(NOW.0.checked_add_signed(hours * 3_600_000).unwrap());

        assert!(first_today(&mut harness, UnixMillis(0), NOW));
        assert!(first_today(&mut harness, hour(-13), hour(-11)));
        assert!(!first_today(&mut harness, hour(-9), hour(-7)));
        assert!(!first_today(&mut harness, hour(-1), NOW));
    }
}
