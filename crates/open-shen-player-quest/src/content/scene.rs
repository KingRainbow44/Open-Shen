//! Contents on where the player is: scenes, quest ranges, level tags, game time, vehicles.

use open_shen_ecs::prelude::*;
use open_shen_resources::QuestContent;
use open_shen_types::{GadgetId, SceneId, Vec3};
use tracing::warn;

use super::{ContentCx, ContentEvent, Step, first_is};
use crate::reads::WorldReads;
use crate::tables;
use crate::trigger::{Entered, QuestTrigger};

/// Official `GameDaySeconds` and `GameHourSeconds`: a game minute passes each real second.
const MINUTES_PER_DAY: u64 = 1440;
const MINUTES_PER_HOUR: u64 = 60;

fn entered(event: &ContentEvent) -> Option<(SceneId, Entered)> {
    let ContentEvent::World(QuestTrigger::EnterScene { scene_id, kind }) = *event else {
        return None;
    };
    Some((scene_id, kind))
}

/// Any scene but `params[0]`; an empty param list never matches.
pub(super) fn leave_scene(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let (scene_id, _) = entered(event)?;
    let left = *content.params.first()? != i64::from(scene_id.0);
    left.then_some(Step::Set(1))
}

pub(super) fn leave_scene_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let (scene_id, _) = (WorldReads::of(cx.world).location)(cx.world, cx.player)?;
    (*content.params.first()? != i64::from(scene_id.0)).then_some(1)
}

/// Recovered from `LEAVE_SCENE`: set on entering `params[0]`, or being there at the refresh.
pub(super) fn present_at_specific_scene(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let (scene_id, _) = entered(event)?;
    first_is(content, scene_id.0).then_some(Step::Set(1))
}

pub(super) fn present_at_specific_scene_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let (scene_id, _) = (WorldReads::of(cx.world).location)(cx.world, cx.player)?;
    first_is(content, scene_id.0).then_some(1)
}

/// Official `onEnterVehicleEvent`: `params[0]` the vehicle's gadget id, 0 for any.
pub(super) fn enter_vehicle(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::EnterVehicle { gadget_id }) = *event else {
        return None;
    };
    is_vehicle(content, gadget_id).then_some(Step::Add(1))
}

/// Official `refreshProgress`: riding a matching vehicle sets 1; getting off never resets it.
pub(super) fn enter_vehicle_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let gadget_id = (WorldReads::of(cx.world).cur_vehicle)(cx.world, cx.player)?;
    is_vehicle(content, gadget_id).then_some(1)
}

/// Recovered: `ENTER_VEHICLE`'s params on getting off; no refresh, a step starts on foot.
pub(super) fn leave_vehicle(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::LeaveVehicle { gadget_id }) = *event else {
        return None;
    };
    is_vehicle(content, gadget_id).then_some(Step::Add(1))
}

/// Recovered: `params[0]` a feature tag the boarded vehicle's tag group holds.
pub(super) fn enter_feature_tag_vehicle(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::EnterVehicle { gadget_id }) = *event else {
        return None;
    };
    holds_feature_tag(cx.world, content, gadget_id).then_some(Step::Add(1))
}

/// Riding a vehicle that holds the tag sets 1, as `ENTER_VEHICLE`.
pub(super) fn enter_feature_tag_vehicle_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let gadget_id = (WorldReads::of(cx.world).cur_vehicle)(cx.world, cx.player)?;
    holds_feature_tag(cx.world, content, gadget_id).then_some(1)
}

/// Recovered: `ENTER_FEATURE_TAG_VEHICLE`'s tag on getting off; no refresh, as `LEAVE_VEHICLE`.
pub(super) fn leave_feature_tag_vehicle(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::LeaveVehicle { gadget_id }) = *event else {
        return None;
    };
    holds_feature_tag(cx.world, content, gadget_id).then_some(Step::Add(1))
}

/// Through the gadget's `VehicleExcelConfigData` tag group; a tag of 0 or no row never holds.
fn holds_feature_tag(world: &World, content: &QuestContent, gadget_id: GadgetId) -> bool {
    let Some(&tag) = content.params.first() else {
        return false;
    };
    let data = tables(world);
    let (Some(gadget), Some(ability)) = (data.try_gadget(), data.try_ability()) else {
        return false;
    };
    let Some(vehicle) = gadget.vehicles.get(gadget_id) else {
        return false;
    };
    let tags = ability.feature_tags.tags(vehicle.feature_tag_group_id);

    tag != 0 && tags.iter().any(|&held| i64::from(held) == tag)
}

fn is_vehicle(content: &QuestContent, gadget_id: GadgetId) -> bool {
    let Some(&wanted) = content.params.first() else {
        return false;
    };
    wanted == 0 || wanted == i64::from(gadget_id.0)
}

/// Assumed: `LEAVE_SCENE_RANGE`'s range, counting a train call made from inside it.
pub(super) fn call_player_train_in_range(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    if *event != ContentEvent::World(QuestTrigger::PlayerTrainCalled) {
        return None;
    }
    let range = scene_range(cx.world, content)?;
    let (scene_id, pos) = (WorldReads::of(cx.world).location)(cx.world, cx.player)?;
    (!range.excludes(scene_id, pos)).then_some(Step::Add(1))
}

pub(super) fn enter_my_world(
    _: &ContentCx,
    _: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let (_, kind) = entered(event)?;
    (kind == Entered::MyWorld).then_some(Step::Add(1))
}

pub(super) fn enter_my_world_scene(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let (scene_id, kind) = entered(event)?;
    (kind == Entered::MyWorld && first_is(content, scene_id.0)).then_some(Step::Add(1))
}

pub(super) fn enter_room(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let (scene_id, kind) = entered(event)?;
    (kind == Entered::MyRoom && first_is(content, scene_id.0)).then_some(Step::Add(1))
}

/// Official `rewriteQuestContent` swaps `param` for the `param_str` scene list: `"2001,2002"`.
pub(super) fn enter_my_home_world(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let (scene_id, kind) = entered(event)?;
    let listed = content
        .param_str
        .split(',')
        .any(|piece| piece.trim().parse() == Ok(scene_id.0));
    (kind == Entered::MyHomeWorld && listed).then_some(Step::Add(1))
}

pub(super) fn any_manual_transport(
    _: &ContentCx,
    _: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    (*event == ContentEvent::World(QuestTrigger::ManualTransport)).then_some(Step::Add(1))
}

/// A `LEAVE_SCENE_RANGE` content's range, registered with the world when its quest starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneRange {
    pub scene_id: SceneId,
    pub center: Vec3,
    pub radius: f32,
}

impl SceneRange {
    /// Official `isNotInSceneRange` for a placed player: another scene is outside.
    fn excludes(&self, scene_id: SceneId, pos: Vec3) -> bool {
        scene_id != self.scene_id || pos.distance(self.center) > self.radius
    }
}

/// `[3_14832:2449.336,194.600,-2011.861]` (a rotation may follow), or a dummy point's name.
pub fn scene_range(world: &World, content: &QuestContent) -> Option<SceneRange> {
    range_at(world, &content.params, &content.param_str)
}

fn range_at(world: &World, params: &[i64], point: &str) -> Option<SceneRange> {
    let [scene, radius] = params[..] else {
        return None;
    };
    let scene_id = SceneId(u32::try_from(scene).ok()?);
    let center = match point.trim().strip_prefix('[') {
        Some(placed) => placed_point(placed)?.0,
        None => (WorldReads::of(world).dummy_point)(world, scene_id, point)?,
    };

    Some(SceneRange {
        scene_id,
        center,
        radius: radius as f32,
    })
}

/// Official `rewriteQuestContent`: `"Q3007CityCenterPos;1072,1073"`, the range's point, then rooms.
pub fn room_range(world: &World, content: &QuestContent) -> Option<(SceneRange, Vec<SceneId>)> {
    let (point, rooms) = content.param_str.split_once(';')?;
    let rooms = rooms
        .split(',')
        .map(|room| room.trim().parse().ok().map(SceneId))
        .collect::<Option<Vec<_>>>()?;
    let range = range_at(world, &content.params, point)?;
    Some((range, rooms))
}

/// The part after `[`: `3_14832:2449.336,194.600,-2011.861]`, and the rotation when one follows.
pub(crate) fn placed_point(placed: &str) -> Option<(Vec3, Option<Vec3>)> {
    let (_, coords) = placed.strip_suffix(']')?.split_once(':')?;
    let axes: Vec<f32> = coords
        .split(',')
        .map(|axis| axis.trim().parse().ok())
        .collect::<Option<_>>()?;

    match axes[..] {
        [x, y, z] => Some((Vec3 { x, y, z }, None)),
        [x, y, z, rx, ry, rz] => {
            let rot = Vec3 {
                x: rx,
                y: ry,
                z: rz,
            };
            Some((Vec3 { x, y, z }, Some(rot)))
        }
        _ => None,
    }
}

pub(super) fn leave_scene_range(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::LeaveQuestSceneRange { quest }) = *event else {
        return None;
    };
    scene_range(cx.world, content)?;
    (quest == cx.quest).then_some(Step::Set(1))
}

/// Official `isNotInSceneRange`: another scene is outside, no scene or a transfer is neither.
pub(super) fn leave_scene_range_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let Some(range) = scene_range(cx.world, content) else {
        warn!(
            "quest {}: no scene range at {:?}, read as unmet",
            cx.quest, content.param_str
        );
        return None;
    };
    let (scene_id, pos) = (WorldReads::of(cx.world).location)(cx.world, cx.player)?;
    range.excludes(scene_id, pos).then_some(1)
}

/// Official `isParamMatch`: left its range, or entered a scene outside it, never in a listed room.
pub(super) fn leave_scene_range_and_room(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    match *event {
        ContentEvent::World(QuestTrigger::LeaveQuestSceneRange { quest }) if quest == cx.quest => {
            let (_, rooms) = room_range(cx.world, content)?;
            let (scene_id, _) = (WorldReads::of(cx.world).location)(cx.world, cx.player)?;
            (!rooms.contains(&scene_id)).then_some(Step::Set(1))
        }
        ContentEvent::World(QuestTrigger::EnterScene { .. }) => {
            leave_scene_range_and_room_now(cx, content).map(Step::Set)
        }
        _ => None,
    }
}

/// Official `refreshProgress`: outside the range and in none of the rooms.
pub(super) fn leave_scene_range_and_room_now(
    cx: &ContentCx,
    content: &QuestContent,
) -> Option<u32> {
    let (range, rooms) = room_range(cx.world, content)?;
    let (scene_id, pos) = (WorldReads::of(cx.world).location)(cx.world, cx.player)?;
    let outside = !rooms.contains(&scene_id) && range.excludes(scene_id, pos);
    outside.then_some(1)
}

pub(super) fn scene_level_tag_eq(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::LevelTag { level_tag }) = *event else {
        return None;
    };
    first_is(content, level_tag).then_some(Step::Set(1))
}

pub(super) fn scene_level_tag_eq_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let tag = u32::try_from(*content.params.first()?).ok()?;
    let tags = (WorldReads::of(cx.world).level_tags)(cx.world, cx.player);
    tags.contains(&tag).then_some(1)
}

/// Official `isGameTimeTickParamMatch`: `params[0]` days after the start, in the `param_str` hours.
fn tick_matches(content: &QuestContent, start_minutes: u32, now_minutes: u64) -> bool {
    let Some(days) = content
        .params
        .first()
        .and_then(|&days| u64::try_from(days).ok())
    else {
        return false;
    };
    let hours: Vec<Option<u64>> = content
        .param_str
        .split(',')
        .map(|hour| hour.trim().parse().ok())
        .collect();
    let [Some(begin), Some(end)] = hours[..] else {
        return false;
    };
    let first_day = days + u64::from(start_minutes) / MINUTES_PER_DAY;
    let (day, hour) = (
        now_minutes / MINUTES_PER_DAY,
        now_minutes % MINUTES_PER_DAY / MINUTES_PER_HOUR,
    );
    if first_day > day {
        return false;
    }

    if begin < end {
        (begin..end).contains(&hour)
    } else {
        (hour >= end || days == 0 || first_day != day) && (hour < end || hour >= begin)
    }
}

pub(super) fn game_time_tick(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::GameTime { minutes }) = *event else {
        return None;
    };
    tick_matches(content, cx.start_game_minutes, minutes).then_some(Step::Set(1))
}

pub(super) fn game_time_tick_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let minutes = (WorldReads::of(cx.world).game_minutes)(cx.world)?;
    tick_matches(content, cx.start_game_minutes, minutes).then_some(1)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_resources::{
        AbilityTables, FeatureTagGroupRow, FeatureTagGroups, GadgetTables, QuestContentType,
        ResourcePack, Table, TypeName, VehicleRow,
    };
    use open_shen_types::QuestId;

    use super::*;
    use crate::api::state;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{Harness, MAIN, QUEST, RIDE_AND_QUEST, RIDE_QUEST, RIDE_VEHICLE, content};
    use crate::trigger::trigger;

    fn cx(harness: &Harness) -> ContentCx<'_> {
        ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        }
    }

    fn enter(scene: u32, kind: Entered) -> ContentEvent {
        ContentEvent::World(QuestTrigger::EnterScene {
            scene_id: SceneId(scene),
            kind,
        })
    }

    fn tick(days: i64, hours: &str) -> QuestContent {
        QuestContent {
            kind: TypeName::Known(QuestContentType::GameTimeTick),
            params: vec![days, 0],
            param_str: hours.into(),
            ..QuestContent::default()
        }
    }

    fn at(day: u64, hour: u64) -> u64 {
        day * MINUTES_PER_DAY + hour * MINUTES_PER_HOUR
    }

    #[test]
    fn game_time_tick_matches_a_window_that_wraps_midnight() {
        let night = tick(1, "20,6");
        let start = u32::try_from(at(2, 12)).unwrap();

        assert!(!tick_matches(&night, start, at(2, 22)));
        assert!(!tick_matches(&night, start, at(3, 3)));
        assert!(tick_matches(&night, start, at(3, 21)));
        assert!(tick_matches(&night, start, at(4, 3)));
        assert!(!tick_matches(&night, start, at(4, 12)));
    }

    #[test]
    fn game_time_tick_matches_a_plain_window_from_the_start_day_on() {
        let morning = tick(0, "6,10");
        let start = u32::try_from(at(5, 23)).unwrap();

        assert!(tick_matches(&morning, start, at(5, 6)));
        assert!(!tick_matches(&morning, start, at(5, 10)));
        assert!(!tick_matches(&morning, start, at(4, 7)));
        assert!(tick_matches(&tick(0, "0,24"), start, at(9, 23)));
        assert!(!tick_matches(&tick(0, "0,24,1"), start, at(9, 23)));
        assert!(!tick_matches(&tick(0, ""), start, at(9, 23)));
    }

    #[test]
    fn a_scene_range_reads_its_centre_from_param_str() {
        let world = Harness::new().world;
        let content = QuestContent {
            kind: TypeName::Known(QuestContentType::LeaveSceneRange),
            params: vec![3, 420],
            param_str: "[3_14832:2449.336,194.600,-2011.861]".into(),
            ..QuestContent::default()
        };

        let range = scene_range(&world, &content).unwrap();

        assert_eq!(range.scene_id, SceneId(3));
        assert_eq!(range.radius, 420.0);
        assert_eq!(
            range.center,
            Vec3 {
                x: 2449.336,
                y: 194.6,
                z: -2011.861
            }
        );
        let rotated = QuestContent {
            param_str: "[3_13678:2384.473,204.613,-1142.478,0.000,106.232,0.000]".into(),
            ..content.clone()
        };
        assert_eq!(
            scene_range(&world, &rotated).map(|range| range.center),
            Some(Vec3 {
                x: 2384.473,
                y: 204.613,
                z: -1142.478
            })
        );
        for refused in [
            "Q3007CityCenterPos",
            "[3_1:1,2,3,4]",
            "[3_1:1,2,3,4,5,6,7]",
            "[3_1:1,2,3,4,5,x]",
        ] {
            let other = QuestContent {
                param_str: refused.into(),
                ..content.clone()
            };
            assert_eq!(scene_range(&world, &other), None, "{refused}");
        }
    }

    #[test]
    fn a_named_scene_range_centres_on_the_scenes_dummy_point() {
        let mut harness = Harness::new();
        harness.world.insert_resource(WorldReads {
            dummy_point: |_, scene_id, name| {
                let found = scene_id == SceneId(3) && name == "Q10101BookRoute2";
                found.then_some(Vec3::new(2375.924, 261.85, -1464.116))
            },
            ..WorldReads::default()
        });
        let named = |scene, name: &str| QuestContent {
            kind: TypeName::Known(QuestContentType::LeaveSceneRange),
            params: vec![scene, 15],
            param_str: name.into(),
            ..QuestContent::default()
        };

        let range = scene_range(&harness.world, &named(3, "Q10101BookRoute2"));

        let expected = SceneRange {
            scene_id: SceneId(3),
            center: Vec3::new(2375.924, 261.85, -1464.116),
            radius: 15.0,
        };
        assert_eq!(range, Some(expected));
        for (scene, name) in [(3, "Q10101BookRoute9"), (5, "Q10101BookRoute2")] {
            assert_eq!(scene_range(&harness.world, &named(scene, name)), None);
        }
    }

    /// 3008's city range: `Q3007CityCenterPos` stands at 100, 0, 100 in scene 3.
    fn city_reads(location: fn(&World, Entity) -> Option<(SceneId, Vec3)>) -> WorldReads {
        WorldReads {
            dummy_point: |_, scene_id, name| {
                let found = scene_id == SceneId(3) && name == "Q3007CityCenterPos";
                found.then_some(Vec3::new(100.0, 0.0, 100.0))
            },
            location,
            ..WorldReads::default()
        }
    }

    fn city(param_str: &str) -> QuestContent {
        QuestContent {
            kind: TypeName::Known(QuestContentType::LeaveSceneRangeAndRoom),
            params: vec![3, 230],
            param_str: param_str.into(),
            ..QuestContent::default()
        }
    }

    #[test]
    fn a_room_range_reads_its_point_then_its_rooms() {
        let mut harness = Harness::new();
        harness.world.insert_resource(city_reads(|_, _| None));

        let read = room_range(&harness.world, &city("Q3007CityCenterPos;1072, 1073"));

        let range = SceneRange {
            scene_id: SceneId(3),
            center: Vec3::new(100.0, 0.0, 100.0),
            radius: 230.0,
        };
        assert_eq!(read, Some((range, vec![SceneId(1072), SceneId(1073)])));
        for refused in [
            "Q3007CityCenterPos",
            "Q3007CityCenterPos;",
            "Q3007CityCenterPos;1072;1073",
            "Q3007CityCenterPos;1072,x",
            "Q3008CityCenterPos;1072",
        ] {
            assert_eq!(
                room_range(&harness.world, &city(refused)),
                None,
                "{refused}"
            );
        }
    }

    #[test]
    fn a_room_content_sets_outside_its_range_but_never_in_a_listed_room() {
        let mut harness = Harness::new();
        let rooms = city("Q3007CityCenterPos;1072,1073,1074,1075");
        let left = |quest| ContentEvent::World(QuestTrigger::LeaveQuestSceneRange { quest });
        let got =
            |harness: &Harness, event| leave_scene_range_and_room(&cx(harness), &rooms, &event);
        let now = |harness: &Harness| leave_scene_range_and_room_now(&cx(harness), &rooms);

        harness.world.insert_resource(city_reads(|_, _| {
            Some((SceneId(3), Vec3::new(400.0, 0.0, 100.0)))
        }));
        assert_eq!(got(&harness, left(QUEST)), Some(Step::Set(1)));
        assert_eq!(got(&harness, left(QuestId(QUEST.0 + 1))), None);
        assert_eq!(
            got(&harness, enter(3, Entered::MyWorld)),
            Some(Step::Set(1))
        );
        assert_eq!(now(&harness), Some(1));

        harness.world.insert_resource(city_reads(|_, _| {
            Some((SceneId(3), Vec3::new(120.0, 0.0, 100.0)))
        }));
        assert_eq!(got(&harness, enter(3, Entered::MyWorld)), None);
        assert_eq!(now(&harness), None);

        harness
            .world
            .insert_resource(city_reads(|_, _| Some((SceneId(1073), Vec3::default()))));
        assert_eq!(got(&harness, left(QUEST)), None);
        assert_eq!(got(&harness, enter(1073, Entered::MyRoom)), None);
        assert_eq!(now(&harness), None);

        harness
            .world
            .insert_resource(city_reads(|_, _| Some((SceneId(1076), Vec3::default()))));
        assert_eq!(
            got(&harness, enter(1076, Entered::MyRoom)),
            Some(Step::Set(1))
        );
        assert_eq!(now(&harness), Some(1));

        harness.world.insert_resource(city_reads(|_, _| None));
        assert_eq!(got(&harness, left(QUEST)), None);
        assert_eq!(now(&harness), None);
    }

    #[test]
    fn enter_my_world_counts_only_the_owners_own_world() {
        let harness = Harness::new();
        let home = content(QuestContentType::EnterMyWorld, &[0, 0]);

        let got = |event| enter_my_world(&cx(&harness), &home, &event);
        assert_eq!(got(enter(3, Entered::MyWorld)), Some(Step::Add(1)));
        assert_eq!(got(enter(3, Entered::Other)), None);
        assert_eq!(got(enter(3, Entered::MyRoom)), None);
    }

    #[test]
    fn enter_my_world_scene_needs_its_scene_in_the_owners_world() {
        let harness = Harness::new();
        let teyvat = content(QuestContentType::EnterMyWorldScene, &[3, 0]);

        let got = |event| enter_my_world_scene(&cx(&harness), &teyvat, &event);
        assert_eq!(got(enter(3, Entered::MyWorld)), Some(Step::Add(1)));
        assert_eq!(got(enter(5, Entered::MyWorld)), None);
        assert_eq!(got(enter(3, Entered::Other)), None);
    }

    #[test]
    fn enter_room_needs_its_scene_as_the_owners_room() {
        let harness = Harness::new();
        let room = content(QuestContentType::EnterRoom, &[2010, 0]);

        let got = |event| enter_room(&cx(&harness), &room, &event);
        assert_eq!(got(enter(2010, Entered::MyRoom)), Some(Step::Add(1)));
        assert_eq!(got(enter(2011, Entered::MyRoom)), None);
        assert_eq!(got(enter(2010, Entered::Other)), None);
    }

    #[test]
    fn enter_my_home_world_takes_any_listed_scene_of_the_owners_home() {
        let harness = Harness::new();
        let realms = QuestContent {
            param_str: "2001,2002,2003".into(),
            ..content(QuestContentType::EnterMyHomeWorld, &[0, 0])
        };

        let got = |event| enter_my_home_world(&cx(&harness), &realms, &event);
        assert_eq!(got(enter(2002, Entered::MyHomeWorld)), Some(Step::Add(1)));
        assert_eq!(got(enter(2004, Entered::MyHomeWorld)), None);
        assert_eq!(got(enter(2002, Entered::Other)), None);
        assert_eq!(got(enter(0, Entered::MyHomeWorld)), None);
    }

    #[test]
    fn leave_scene_sets_on_entering_any_other_scene() {
        let harness = Harness::new();
        let left = content(QuestContentType::LeaveScene, &[3, 0]);
        let no_scene = content(QuestContentType::LeaveScene, &[]);

        let got = |event| leave_scene(&cx(&harness), &left, &event);
        assert_eq!(got(enter(5, Entered::Other)), Some(Step::Set(1)));
        assert_eq!(got(enter(3, Entered::MyWorld)), None);
        let entered = enter(5, Entered::MyWorld);
        assert_eq!(leave_scene(&cx(&harness), &no_scene, &entered), None);
    }

    #[test]
    fn present_at_specific_scene_sets_on_entering_its_scene_or_being_there() {
        let mut harness = Harness::new();
        let present = content(QuestContentType::PresentAtSpecificScene, &[20299, 0]);
        let got =
            |harness: &Harness, event| present_at_specific_scene(&cx(harness), &present, &event);
        assert_eq!(
            got(&harness, enter(20299, Entered::Other)),
            Some(Step::Set(1))
        );
        assert_eq!(got(&harness, enter(3, Entered::MyWorld)), None);
        assert_eq!(present_at_specific_scene_now(&cx(&harness), &present), None);

        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(20299), Vec3::default())),
            ..WorldReads::default()
        });

        assert_eq!(
            present_at_specific_scene_now(&cx(&harness), &present),
            Some(1)
        );
    }

    #[test]
    fn enter_vehicle_counts_its_vehicle_or_any_and_sets_while_one_is_ridden() {
        let mut harness = Harness::new();
        let skiff = content(QuestContentType::EnterVehicle, &[45001001, 0]);
        let any = content(QuestContentType::EnterVehicle, &[0, 0]);
        let sorush = content(QuestContentType::EnterVehicle, &[45002001, 0]);
        let no_params = content(QuestContentType::EnterVehicle, &[]);
        let boarded = |gadget| {
            ContentEvent::World(QuestTrigger::EnterVehicle {
                gadget_id: GadgetId(gadget),
            })
        };
        let got = |content, gadget| enter_vehicle(&cx(&harness), content, &boarded(gadget));
        assert_eq!(got(&skiff, 45001001), Some(Step::Add(1)));
        assert_eq!(got(&skiff, 45002001), None);
        assert_eq!(got(&any, 45002001), Some(Step::Add(1)));
        assert_eq!(got(&no_params, 45001001), None);
        let entered = enter(3, Entered::MyWorld);
        assert_eq!(enter_vehicle(&cx(&harness), &any, &entered), None);
        assert_eq!(enter_vehicle_now(&cx(&harness), &any), None);

        harness.world.insert_resource(WorldReads {
            cur_vehicle: |_, _| Some(GadgetId(45001001)),
            ..WorldReads::default()
        });

        let now = |content| enter_vehicle_now(&cx(&harness), content);
        assert_eq!(now(&skiff), Some(1));
        assert_eq!(now(&any), Some(1));
        assert_eq!(now(&sorush), None);
        assert_eq!(now(&no_params), None);
    }

    #[test]
    fn leave_vehicle_counts_getting_off_its_vehicle_or_any_and_never_refreshes() {
        let mut harness = Harness::new();
        let drillhead = content(QuestContentType::LeaveVehicle, &[45003011, 0]);
        let any = content(QuestContentType::LeaveVehicle, &[0, 0]);
        let no_params = content(QuestContentType::LeaveVehicle, &[]);
        let left = |gadget| {
            ContentEvent::World(QuestTrigger::LeaveVehicle {
                gadget_id: GadgetId(gadget),
            })
        };
        let boarded = ContentEvent::World(QuestTrigger::EnterVehicle {
            gadget_id: GadgetId(45003011),
        });
        harness.world.insert_resource(WorldReads {
            cur_vehicle: |_, _| None,
            ..WorldReads::default()
        });

        let got = |content, event: &ContentEvent| leave_vehicle(&cx(&harness), content, event);
        assert_eq!(got(&drillhead, &left(45003011)), Some(Step::Add(1)));
        assert_eq!(got(&drillhead, &left(45003021)), None);
        assert_eq!(got(&any, &left(45003021)), Some(Step::Add(1)));
        assert_eq!(got(&no_params, &left(45003011)), None);
        assert_eq!(got(&drillhead, &boarded), None);
        let handler = crate::content::content_handler(QuestContentType::LeaveVehicle);
        assert!(handler.unwrap().refresh.is_none());
    }

    /// 45003011 a Drillhead (tags 30010, 30011), 45003021 a Hookwalker (30012), 45001001 untagged.
    fn tagged_vehicles(harness: &mut Harness) {
        let vehicle = |id, feature_tag_group_id| VehicleRow {
            id: GadgetId(id),
            feature_tag_group_id,
        };
        let group = |group_id, tag_ids| FeatureTagGroupRow { group_id, tag_ids };
        let vehicles = vec![
            vehicle(45003011, 30000011),
            vehicle(45003021, 30000012),
            vehicle(45001001, 0),
        ];
        let groups = vec![
            group(30000011, vec![30010, 30011, 0]),
            group(30000012, vec![30010, 30012]),
        ];
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_gadget(GadgetTables {
            vehicles: Table::from_rows("vehicles", vehicles).unwrap(),
            ..GadgetTables::default()
        });
        pack.set_ability(AbilityTables {
            feature_tags: FeatureTagGroups::from_rows("groups", groups).unwrap(),
            ..AbilityTables::default()
        });
        harness.world.insert_resource(GameData(Arc::new(pack)));
    }

    #[test]
    fn the_feature_tag_vehicle_contents_count_a_vehicle_whose_tag_group_holds_the_tag() {
        let mut harness = Harness::new();
        tagged_vehicles(&mut harness);
        let enter_drillhead = content(QuestContentType::EnterFeatureTagVehicle, &[30011, 0]);
        let leave_drillhead = content(QuestContentType::LeaveFeatureTagVehicle, &[30011, 0]);
        let enter_none = content(QuestContentType::EnterFeatureTagVehicle, &[0, 0]);
        let boarded = |gadget| {
            ContentEvent::World(QuestTrigger::EnterVehicle {
                gadget_id: GadgetId(gadget),
            })
        };
        let left = |gadget| {
            ContentEvent::World(QuestTrigger::LeaveVehicle {
                gadget_id: GadgetId(gadget),
            })
        };

        let enter = |content, event: &ContentEvent| {
            enter_feature_tag_vehicle(&cx(&harness), content, event)
        };
        assert_eq!(
            enter(&enter_drillhead, &boarded(45003011)),
            Some(Step::Add(1))
        );
        assert_eq!(enter(&enter_drillhead, &boarded(45003021)), None);
        assert_eq!(enter(&enter_drillhead, &boarded(45001001)), None);
        assert_eq!(enter(&enter_drillhead, &boarded(45009999)), None);
        assert_eq!(enter(&enter_none, &boarded(45001001)), None);
        assert_eq!(enter(&enter_drillhead, &left(45003011)), None);
        let leave = |content, event: &ContentEvent| {
            leave_feature_tag_vehicle(&cx(&harness), content, event)
        };
        assert_eq!(leave(&leave_drillhead, &left(45003011)), Some(Step::Add(1)));
        assert_eq!(leave(&leave_drillhead, &left(45003021)), None);
        assert_eq!(leave(&leave_drillhead, &boarded(45003011)), None);
    }

    #[test]
    fn entering_a_feature_tag_vehicle_refreshes_while_one_is_ridden_and_leaving_never_does() {
        let mut harness = Harness::new();
        tagged_vehicles(&mut harness);
        let drillhead = content(QuestContentType::EnterFeatureTagVehicle, &[30011, 0]);
        let hookwalker = content(QuestContentType::EnterFeatureTagVehicle, &[30012, 0]);
        assert_eq!(
            enter_feature_tag_vehicle_now(&cx(&harness), &drillhead),
            None
        );

        harness.world.insert_resource(WorldReads {
            cur_vehicle: |_, _| Some(GadgetId(45003011)),
            ..WorldReads::default()
        });

        let now = |content| enter_feature_tag_vehicle_now(&cx(&harness), content);
        assert_eq!(now(&drillhead), Some(1));
        assert_eq!(now(&hookwalker), None);
        let leave = crate::content::content_handler(QuestContentType::LeaveFeatureTagVehicle);
        assert!(leave.unwrap().refresh.is_none());
    }

    #[test]
    fn an_or_ride_step_fails_on_getting_off_its_vehicle_and_an_and_one_stays() {
        let mut harness = Harness::new();
        for quest in [RIDE_QUEST, RIDE_AND_QUEST] {
            harness.push(QuestOp::Accept {
                quest,
                source: AcceptSource::Gm,
                gate: Gate::Skip,
            });
        }

        let left = |gadget| QuestTrigger::LeaveVehicle {
            gadget_id: GadgetId(gadget),
        };

        trigger(&mut harness.world, harness.player, left(45003011));
        harness.settle();
        let after_another = state(&harness.world, harness.player, RIDE_QUEST);
        trigger(&mut harness.world, harness.player, left(RIDE_VEHICLE));
        harness.settle();

        assert_eq!(after_another, QuestState::Unfinished);
        let now = |quest| state(&harness.world, harness.player, quest);
        assert_eq!(now(RIDE_QUEST), QuestState::Failed);
        assert_eq!(now(RIDE_AND_QUEST), QuestState::Unfinished);
    }

    fn train_stop(x: f32) -> Vec3 {
        Vec3 {
            x,
            y: 211.571,
            z: 7803.098,
        }
    }

    #[test]
    fn a_train_call_counts_only_from_inside_the_content_s_range() {
        let mut harness = Harness::new();
        let near = QuestContent {
            kind: TypeName::Known(QuestContentType::CallPlayerTrainInRange),
            params: vec![3, 9],
            param_str: "[3_16407:8545.332,211.571,7803.098,0.000,83.334,0.000]".into(),
            ..QuestContent::default()
        };
        let called = ContentEvent::World(QuestTrigger::PlayerTrainCalled);
        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(3), train_stop(8550.0))),
            ..WorldReads::default()
        });
        let inside = call_player_train_in_range(&cx(&harness), &near, &called);
        let transport = ContentEvent::World(QuestTrigger::ManualTransport);
        let other_event = call_player_train_in_range(&cx(&harness), &near, &transport);
        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(3), train_stop(8560.0))),
            ..WorldReads::default()
        });
        let outside = call_player_train_in_range(&cx(&harness), &near, &called);

        assert_eq!(inside, Some(Step::Add(1)));
        assert_eq!(other_event, None);
        assert_eq!(outside, None);
    }

    #[test]
    fn any_manual_transport_counts_each_transport() {
        let harness = Harness::new();
        let any = content(QuestContentType::AnyManualTransport, &[0, 0]);
        let transport = ContentEvent::World(QuestTrigger::ManualTransport);

        assert_eq!(
            any_manual_transport(&cx(&harness), &any, &transport),
            Some(Step::Add(1))
        );
        let entered = enter(3, Entered::MyWorld);
        assert_eq!(any_manual_transport(&cx(&harness), &any, &entered), None);
    }
}
