//! Official `disable_transfer_point_interaction_set_`: waypoints an activity keeps unusable.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ActivityDisableTransferPointInteractionNotify, Uint32Pair};
use open_shen_types::{PointId, SceneId};

use crate::ids::ActivityId;
use crate::record::Activities;
use crate::send_to;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Interaction {
    Disabled,
    Enabled,
}

/// Official `DISABLE_`/`ENABLE_TRANSFER_POINT_INTERACTION`: the notify goes even when unchanged.
pub(crate) fn change(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    pair: (SceneId, PointId),
    interaction: Interaction,
) {
    let Some(mut activities) = world.get_mut::<Activities>(player) else {
        return;
    };
    let Some(record) = activities.records.get_mut(&activity) else {
        return;
    };

    match interaction {
        Interaction::Disabled => record.disabled_transfer_points.insert(pair),
        Interaction::Enabled => record.disabled_transfer_points.remove(&pair),
    };

    let (scene, point) = pair;
    let notify = ActivityDisableTransferPointInteractionNotify {
        scene_point_pair: Some(Uint32Pair {
            key: scene.0,
            value: point.0,
            ..Uint32Pair::default()
        }),
        is_disable: interaction == Interaction::Disabled,
        ..ActivityDisableTransferPointInteractionNotify::default()
    };
    send_to(world, player, notify);
}

/// The listed records' pairs, ascending, as `Uint32Pair { key: scene, value: point }`.
pub(crate) fn disabled_in(
    world: &World,
    player: Entity,
    activities: &[ActivityId],
) -> Vec<Uint32Pair> {
    let Some(records) = world.get::<Activities>(player) else {
        return Vec::new();
    };
    let listed = activities
        .iter()
        .filter_map(|activity| records.get(*activity));
    let pairs: BTreeSet<_> = listed
        .flat_map(|record| record.disabled_transfer_points.iter().copied())
        .collect();

    pairs
        .into_iter()
        .map(|(scene, point)| Uint32Pair {
            key: scene.0,
            value: point.0,
            ..Uint32Pair::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_player_quest::state::QuestBook;
    use open_shen_player_quest::vars::set_global_var;
    use open_shen_proto::game::{
        ActivityCondStateChangeNotify, GetActivityInfoReq, GetActivityInfoRsp,
    };

    use super::*;
    use crate::testing::*;

    const POINT: (SceneId, PointId) = (SceneId(3), PointId(357));

    fn pair(scene: u32, point: u32) -> Uint32Pair {
        Uint32Pair {
            key: scene,
            value: point,
            ..Uint32Pair::default()
        }
    }

    fn notified(harness: &mut Harness) -> Vec<(Option<Uint32Pair>, bool)> {
        let notifies = harness.sent_of::<ActivityDisableTransferPointInteractionNotify>();
        let notifies = notifies.into_iter();
        notifies
            .map(|notify| (notify.scene_point_pair, notify.is_disable))
            .collect()
    }

    #[test]
    fn a_disabled_transfer_point_is_notified_kept_and_listed_until_enabled() {
        let mut harness = Harness::open(OTHER);
        let (player, activity) = (harness.player, ActivityId(OTHER));

        change(
            &mut harness.world,
            player,
            activity,
            POINT,
            Interaction::Disabled,
        );
        harness.settle();
        let disabled = notified(&mut harness);
        let kept = harness.record(OTHER).disabled_transfer_points;
        let listed = disabled_in(&harness.world, player, &[activity]);
        change(
            &mut harness.world,
            player,
            activity,
            POINT,
            Interaction::Enabled,
        );
        change(
            &mut harness.world,
            player,
            activity,
            POINT,
            Interaction::Enabled,
        );
        harness.settle();

        assert_eq!(disabled, [(Some(pair(3, 357)), true)]);
        assert_eq!(kept, BTreeSet::from([POINT]));
        assert_eq!(listed, [pair(3, 357)]);
        let enabled = (Some(pair(3, 357)), false);
        assert_eq!(notified(&mut harness), [enabled.clone(), enabled]);
        assert!(harness.record(OTHER).disabled_transfer_points.is_empty());
    }

    #[test]
    fn the_cond_notify_lists_the_records_disabled_points() {
        let mut harness = Harness::open(OTHER);
        let (player, activity) = (harness.player, ActivityId(OTHER));
        harness
            .world
            .entity_mut(player)
            .insert(QuestBook::default());
        change(
            &mut harness.world,
            player,
            activity,
            POINT,
            Interaction::Disabled,
        );
        harness.sent();

        set_global_var(&mut harness.world, player, VAR_KEY, 2);
        harness.settle();

        let notifies = harness.sent_of::<ActivityCondStateChangeNotify>();
        let lists: Vec<_> = notifies
            .into_iter()
            .map(|notify| notify.disable_transfer_point_interaction_list)
            .collect();
        assert_eq!(lists, [vec![pair(3, 357)]]);
    }

    #[test]
    fn activity_info_lists_the_disabled_transfer_points_of_the_opening_records_asked_for() {
        let mut harness = Harness::open(OTHER);
        let (player, activity) = (harness.player, ActivityId(OTHER));
        change(
            &mut harness.world,
            player,
            activity,
            POINT,
            Interaction::Disabled,
        );
        harness.sent();

        let asked = |ids: Vec<u32>| GetActivityInfoReq {
            activity_id_list: ids,
            ..GetActivityInfoReq::default()
        };
        let rsp: GetActivityInfoRsp = harness.request(asked(vec![OTHER]).into());
        let other: GetActivityInfoRsp = harness.request(asked(vec![FUNGUS]).into());

        assert_eq!(rsp.disable_transfer_point_interaction_list, [pair(3, 357)]);
        assert!(other.disable_transfer_point_interaction_list.is_empty());
    }
}
