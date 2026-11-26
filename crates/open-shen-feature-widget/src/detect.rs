//! The one-off gather point detector's quick use, settled once the seam has searched the world.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item;
use open_shen_proto::game::OneoffGatherPointDetectorData;
use open_shen_resources::ResourcePack;
use open_shen_types::{ItemId, Retcode};

use crate::config::WidgetConfig;
use crate::cooldown::{self, UseOutcome};
use crate::kind::WidgetKind;
use crate::report::{detector_data, notify_detectors};
use crate::state::{DetectorHint, WidgetState};
use crate::use_plan::WidgetUsePlan;

/// What the seam's search turned up, in official `onQuickUse` order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GatherFound {
    NotOwnWorld,
    NoAvatar,
    AllCollected,
    /// A point still to gather lies within `nearbyRadius`.
    Nearby,
    /// The nearest point past `nearbyRadius`, its centre already scattered.
    Found(DetectorHint),
    NotFound,
}

/// The quick use's retcode and the `QuickUseWidgetRsp` detector data.
#[derive(Clone, Debug, PartialEq)]
pub struct GatherAnswer {
    pub result: Result<(), Retcode>,
    pub data: Option<OneoffGatherPointDetectorData>,
}

/// Official `WidgetOneoffGatherPointDetector::onQuickUse` past the cooldown; only a find pays.
pub fn apply_gather_search(
    world: &mut World,
    player: Entity,
    plan: WidgetUsePlan,
    found: GatherFound,
) -> GatherAnswer {
    let material = plan.material;
    let data = world.resource::<GameData>().0.clone();
    let Some(config) = WidgetConfig::find(&data, material) else {
        return GatherAnswer {
            result: Err(Retcode::NOT_FOUND_CONFIG),
            data: None,
        };
    };
    let held = world
        .get::<WidgetState>(player)
        .and_then(|state| state.detectors.get(&material).copied());

    let radius = config.hint_radius;
    let (result, answer_data) = match (found, held) {
        (GatherFound::NotOwnWorld, _) => (Ok(()), Some(detector_data(material, None, 0))),
        (_, Some(hint)) => {
            let data = detector_data(material, Some(&hint), radius);
            (Err(Retcode::PREV_DETECTED_GATHER_NOT_FOUND), Some(data))
        }
        (GatherFound::NoAvatar, None) => (Err(Retcode::AVATAR_NOT_ON_SCENE), None),
        (GatherFound::AllCollected, None) => {
            let data = OneoffGatherPointDetectorData {
                is_all_collected: true,
                ..detector_data(material, None, radius)
            };
            (Ok(()), Some(data))
        }
        (GatherFound::Nearby, None) => (Err(Retcode::WIDGET_ALREADY_WITHIN_NEARBY_RADIUS), None),
        (GatherFound::Found(hint), None) => return settle_find(world, player, plan, &config, hint),
        (GatherFound::NotFound, None) => (Ok(()), Some(detector_data(material, None, radius))),
    };
    cooldown::start_and_notify(world, player, plan.group, UseOutcome::Fail);

    GatherAnswer {
        result,
        data: answer_data,
    }
}

fn settle_find(
    world: &mut World,
    player: Entity,
    plan: WidgetUsePlan,
    config: &WidgetConfig,
    hint: DetectorHint,
) -> GatherAnswer {
    let data = world.resource::<GameData>().0.clone();
    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<WidgetState>().or_default().into_mut();
    state.detectors.insert(config.material, hint);
    let cleared = clear_hint_group(&data, &mut state, config);
    if !cleared.is_empty() {
        notify_detectors(world, player, &cleared);
    }

    if let Some(cost) = plan.cost {
        item::pay(world, cost);
    }
    cooldown::start_and_notify(world, player, plan.group, UseOutcome::Success);

    GatherAnswer {
        result: Ok(()),
        data: Some(detector_data(
            config.material,
            Some(&hint),
            config.hint_radius,
        )),
    }
}

/// Official `procHintGroup`: the other detectors' hints of its `hintGroup` that a find took.
fn clear_hint_group(
    data: &ResourcePack,
    state: &mut WidgetState,
    config: &WidgetConfig,
) -> BTreeMap<ItemId, DetectorHint> {
    let in_group = |material| {
        WidgetConfig::find(data, material).is_some_and(|other| {
            other.kind == Some(WidgetKind::OneoffGatherPointDetector)
                && other.hint_group == config.hint_group
        })
    };

    state
        .detectors
        .extract_if(.., |&material, _| {
            material != config.material && in_group(material)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        OneoffGatherPointDetectorDataNotify, QuickUseWidgetReq, WidgetCoolDownNotify,
    };
    use open_shen_types::{ItemId, PermissionSet, SceneId, UnixMillis, Vec3};

    use super::*;
    use crate::testing::*;
    use crate::use_plan::{UseContext, check_quick_use};

    fn hint(group: u32, config: u32) -> DetectorHint {
        DetectorHint {
            scene: SceneId(3),
            centre: Vec3::new(100.0, 0.0, 200.0),
            group,
            config,
        }
    }

    fn hold(harness: &mut Harness, material: ItemId, hint: DetectorHint) {
        let mut entity = harness.world.entity_mut(harness.player);
        let mut state = entity.entry::<WidgetState>().or_default().into_mut();
        state.detectors.insert(material, hint);
    }

    /// `material` given once, slotted and checked for a quick use.
    fn plan(harness: &mut Harness, material: ItemId) -> WidgetUsePlan {
        harness.give(material, 1);
        harness.slot(material);
        let permissions = PermissionSet::empty();
        let cx = UseContext {
            scene: SceneId(3),
            avatar_pos: Vec3::default(),
            avatar_rot: Vec3::default(),
            in_own_world: true,
            permissions: &permissions,
        };
        let req = QuickUseWidgetReq::default();

        check_quick_use(&harness.world, harness.player, &req, &cx).unwrap()
    }

    fn search(harness: &mut Harness, material: ItemId, found: GatherFound) -> GatherAnswer {
        let plan = plan(harness, material);
        let answer = apply_gather_search(&mut harness.world, harness.player, plan, found);
        harness.settle();

        answer
    }

    /// The one cooldown sent, as (group, `is_success`).
    fn cooldown_sent(harness: &mut Harness) -> (u32, bool) {
        let [notify] = harness
            .sent_of::<WidgetCoolDownNotify>()
            .try_into()
            .unwrap();
        let [data] = notify.group_cool_down_data_list.try_into().unwrap();
        (data.id, data.is_success)
    }

    #[test]
    fn a_find_pays_starts_the_group_and_answers_the_hint() {
        let mut harness = Harness::new();

        let answer = search(&mut harness, DETECTOR, GatherFound::Found(hint(9, 1)));

        assert_eq!(answer.result, Ok(()));
        let data = answer.data.unwrap();
        assert_eq!(
            (data.material_id, data.group_id, data.config_id),
            (DETECTOR.0, 9, 1)
        );
        assert!(data.is_hint_valid);
        assert_eq!(data.hint_radius, 160);
        assert_eq!(harness.count(DETECTOR), 0);
        assert_eq!(harness.state().detectors[&DETECTOR], hint(9, 1));
        assert_eq!(cooldown_sent(&mut harness), (1, true));
    }

    #[test]
    fn a_miss_keeps_the_item_and_starts_the_fail_cooldown() {
        let mut harness = Harness::new();

        let answer = search(&mut harness, DETECTOR, GatherFound::NotFound);

        assert_eq!(answer.result, Ok(()));
        let data = answer.data.unwrap();
        assert_eq!((data.material_id, data.hint_radius), (DETECTOR.0, 160));
        assert!(!data.is_hint_valid);
        assert_eq!(harness.count(DETECTOR), 1);
        assert!(harness.state().detectors.is_empty());
        assert_eq!(cooldown_sent(&mut harness), (1, false));
    }

    #[test]
    fn a_valid_hint_answers_prev_detected_with_that_hint() {
        let mut harness = Harness::new();
        hold(&mut harness, DETECTOR, hint(9, 1));

        let answer = search(&mut harness, DETECTOR, GatherFound::Found(hint(4, 2)));

        assert_eq!(answer.result, Err(Retcode::PREV_DETECTED_GATHER_NOT_FOUND));
        let data = answer.data.unwrap();
        assert_eq!((data.group_id, data.config_id), (9, 1));
        assert!(data.is_hint_valid);
        assert_eq!(harness.count(DETECTOR), 1);
        assert_eq!(harness.state().detectors[&DETECTOR], hint(9, 1));
        assert_eq!(cooldown_sent(&mut harness), (1, false));
    }

    #[test]
    fn outside_the_own_world_the_hint_is_never_read() {
        let mut harness = Harness::new();
        hold(&mut harness, DETECTOR, hint(9, 1));

        let answer = search(&mut harness, DETECTOR, GatherFound::NotOwnWorld);

        assert_eq!(answer.result, Ok(()));
        let data = answer.data.unwrap();
        assert_eq!((data.material_id, data.hint_radius), (DETECTOR.0, 0));
        assert!(!data.is_hint_valid);
        assert_eq!(harness.count(DETECTOR), 1);
        assert_eq!(cooldown_sent(&mut harness), (1, false));
    }

    #[test]
    fn nearby_and_no_avatar_answer_without_data() {
        let mut harness = Harness::new();

        let nearby = search(&mut harness, DETECTOR, GatherFound::Nearby);
        harness.set_now(UnixMillis(NOW.0 + 60_000));
        let no_avatar = search(&mut harness, DETECTOR, GatherFound::NoAvatar);

        let nearby_retcode = Retcode::WIDGET_ALREADY_WITHIN_NEARBY_RADIUS;
        assert_eq!(
            nearby,
            GatherAnswer {
                result: Err(nearby_retcode),
                data: None
            }
        );
        let no_avatar_retcode = Retcode::AVATAR_NOT_ON_SCENE;
        assert_eq!(
            no_avatar,
            GatherAnswer {
                result: Err(no_avatar_retcode),
                data: None
            }
        );
        assert_eq!(harness.count(DETECTOR), 2);
        assert_eq!(cooldown_sent(&mut harness), (1, false));
    }

    #[test]
    fn every_point_got_answers_all_collected() {
        let mut harness = Harness::new();

        let answer = search(&mut harness, DETECTOR, GatherFound::AllCollected);

        assert_eq!(answer.result, Ok(()));
        let data = answer.data.unwrap();
        assert!(data.is_all_collected);
        assert!(!data.is_hint_valid);
        assert_eq!(harness.count(DETECTOR), 1);
        assert_eq!(cooldown_sent(&mut harness), (1, false));
    }

    #[test]
    fn a_find_clears_the_other_hints_of_its_hint_group() {
        let mut harness = Harness::new();
        hold(&mut harness, DETECTOR_PAIR, hint(9, 1));

        search(&mut harness, DETECTOR, GatherFound::Found(hint(4, 2)));

        let detectors = harness.state().detectors;
        assert_eq!(detectors.keys().copied().collect::<Vec<_>>(), [DETECTOR]);
        let notify = harness.sent_of::<OneoffGatherPointDetectorDataNotify>();
        let [sent] = notify.try_into().unwrap();
        let [found, cleared] = sent
            .oneoff_gather_point_detector_data_list
            .try_into()
            .unwrap();
        assert_eq!((found.material_id, found.group_id), (DETECTOR.0, 4));
        assert!(found.is_hint_valid);
        assert_eq!(
            (cleared.material_id, cleared.group_id),
            (DETECTOR_PAIR.0, 9)
        );
        assert!(!cleared.is_hint_valid);
    }
}
