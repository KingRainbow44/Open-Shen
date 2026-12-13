use std::collections::BTreeMap;

use open_shen_common::proto::VecBin;
use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{SceneId, Vec3};

use crate::area::play::AreaPlay;
use crate::ids::{LevelTagId, SceneTagId, WeatherAreaId};
use crate::movement::location::{PlayerLocation, SavedPresence};
use crate::proto::{
    ClimateAreaBin, LocationBin, OwnSceneTagOpsBin, OwnedSceneBin, OwnedWorldCompBin,
    ScenePresenceCompBin, SceneTagOpBin, SceneWeatherAreasBin, WeatherForecastBin,
};
use crate::scene::tags::{OwnWorldTags, SceneTagOp, TagOp, is_transient_dungeon, own_world_tags};
use crate::weather::forecast::AreaForecast;
use crate::weather::{ClimateType, WeatherAreas, WeatherLock};
use crate::world::room_lock::PendingRoomLocks;
use crate::world::spring::SpringPool;
use crate::world::time::TimeLock;
use crate::world::{OwnedScene, OwnedWorld, SceneLocation, WorldState};

pub const PRESENCE: PersistEntry = PersistEntry {
    tag: "world-scene/presence",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: presence_changed,
    save: save_presence,
    load: load_presence,
};

/// The current scene's owner location comes live from `PlayerLocation`, game time from the clock.
pub const OWNED_WORLD: PersistEntry = PersistEntry {
    tag: "world-scene/world",
    scope: PersistScope::WorldOwner,
    schema: SchemaVersion(1),
    steps: &[],
    changed: owned_world_changed,
    save: save_owned_world,
    load: load_owned_world,
};

fn owned_world_changed(cx: &DirtyCx) -> bool {
    changed_on_root::<OwnedWorld>(cx) || changed_on_root::<PlayerLocation>(cx)
}

/// `OwnedWorld` too, as the presence part carries its tag ops.
fn presence_changed(cx: &DirtyCx) -> bool {
    changed_on_root::<SavedPresence>(cx)
        || changed_on_root::<PendingRoomLocks>(cx)
        || changed_on_root::<OwnedWorld>(cx)
        || changed_on_root::<AreaPlay>(cx)
}

fn save_presence(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let presence = root.get::<SavedPresence>().copied().unwrap_or_default();
    let pending = root.get::<PendingRoomLocks>();
    let pending_room_locks = pending.map(|pending| {
        let locks = pending.0.iter();
        locks.map(|(scene, locked)| (scene.0, *locked)).collect()
    });

    let bin = ScenePresenceCompBin {
        cur_scene_id: presence.cur_scene.map_or(0, |scene| scene.0),
        prev_scene_id: presence.prev_scene.map_or(0, |scene| scene.0),
        prev_pos: Some(presence.prev_pos.into()),
        prev_rot: Some(presence.prev_rot.into()),
        resume_at_prev: presence.resume_at_prev,
        pending_room_locks: pending_room_locks.unwrap_or_default(),
        own_world_tag_ops: own_world_tags(cx.world(), cx.root().id())
            .0
            .iter()
            .map(|(scene_id, ops)| OwnSceneTagOpsBin {
                scene_id: scene_id.0,
                ops: tag_ops_bin(ops),
                ..OwnSceneTagOpsBin::default()
            })
            .collect(),
        last_area_play_type: root.get::<AreaPlay>().copied().unwrap_or_default().code(),
        ..ScenePresenceCompBin::default()
    };

    bin.encode(out);

    Ok(())
}

fn load_presence(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = ScenePresenceCompBin::decode(bytes)?;
    let presence = SavedPresence {
        cur_scene: scene_id(bin.cur_scene_id),
        prev_scene: scene_id(bin.prev_scene_id),
        prev_pos: vec3(bin.prev_pos),
        prev_rot: vec3(bin.prev_rot),
        resume_at_prev: bin.resume_at_prev,
    };

    let locks = bin.pending_room_locks.into_iter();
    let pending: BTreeMap<_, _> = locks
        .map(|(scene, locked)| (SceneId(scene), locked))
        .collect();
    let own_tags: BTreeMap<_, _> = bin
        .own_world_tag_ops
        .iter()
        .map(|scene| (SceneId(scene.scene_id), tag_ops_from_bin(&scene.ops)))
        .collect();
    let root = cx.root();

    let mut entity = cx.world().entity_mut(root);
    entity.insert((presence, AreaPlay::from_code(bin.last_area_play_type)));
    if !pending.is_empty() {
        entity.insert(PendingRoomLocks(pending));
    }

    if !own_tags.is_empty() {
        entity.insert(OwnWorldTags(own_tags));
    }

    Ok(())
}

fn save_owned_world(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let mut owned = root.get::<OwnedWorld>().cloned().unwrap_or_default();
    let current = root
        .get::<SavedPresence>()
        .and_then(|presence| presence.cur_scene);
    if let (Some(scene), Some(location)) = (current, root.get::<PlayerLocation>()) {
        owned.scenes.entry(scene).or_default().owner_location = Some(SceneLocation {
            pos: location.pos,
            rot: location.rot,
            last_valid_pos: location.last_valid_pos,
            last_valid_rot: location.last_valid_rot,
        });
    }

    let world = cx.world();
    for (scene_id, scene) in &mut owned.scenes {
        if is_transient_dungeon(world, *scene_id) {
            scene.tag_ops.clear();
        }
    }

    let game_ms = world
        .get_resource::<WorldState>()
        .and_then(|state| world.get::<PausableClock>(state.root))
        .map_or(owned.game_ms, PausableClock::now_ms);
    let bin = OwnedWorldCompBin {
        scenes: owned.scenes.iter().map(scene_bin).collect(),
        level_tags: owned.level_tags.iter().map(|tag| tag.0).collect(),
        game_ms,
        game_time_locked: owned.game_lock == TimeLock::Locked,
        weather_locked: owned.weather_lock == WeatherLock::Locked,
        ..OwnedWorldCompBin::default()
    };

    bin.encode(out);

    Ok(())
}

fn load_owned_world(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = OwnedWorldCompBin::decode(bytes)?;
    let mut scenes = BTreeMap::new();
    for scene in bin.scenes {
        let (scene_id, owned_scene) = owned_scene_from_bin(scene);
        scenes.insert(scene_id, owned_scene);
    }

    let owned = OwnedWorld {
        scenes,
        level_tags: bin.level_tags.into_iter().map(LevelTagId).collect(),
        game_ms: bin.game_ms,
        game_lock: if bin.game_time_locked {
            TimeLock::Locked
        } else {
            TimeLock::Running
        },
        weather_lock: if bin.weather_locked {
            WeatherLock::Locked
        } else {
            WeatherLock::Free
        },
    };

    let root = cx.root();
    cx.world().entity_mut(root).insert(owned);

    Ok(())
}

/// The scene id and owned state a saved `OwnedSceneBin` stands for.
fn owned_scene_from_bin(scene: OwnedSceneBin) -> (SceneId, OwnedScene) {
    let tag_ops = tag_ops_from_bin(&scene.tag_ops);
    let owner_location = scene.owner_location.map(|location| SceneLocation {
        pos: vec3(location.pos),
        rot: vec3(location.rot),
        last_valid_pos: vec3(location.last_valid_pos),
        last_valid_rot: vec3(location.last_valid_rot),
    });

    let weather_areas = scene.weather_areas.map(|areas| WeatherAreas {
        open: areas.open_areas.into_iter().map(WeatherAreaId).collect(),
        closed: areas.closed_weather_areas.into_iter().collect(),
        climate_types: areas
            .climate_areas
            .iter()
            .map(|area| (area.area_id, area.climate_type))
            .collect(),
        closed_climates: areas.closed_climate_areas.into_iter().collect(),
        forecasts: areas.forecasts.into_iter().map(forecast_from_bin).collect(),
    });

    let owned_scene = OwnedScene {
        owner_location,
        tag_ops,
        weather_areas,
        room_locked: scene.room_locked,
        spring: SpringPool {
            cur: scene.cur_spring_volume,
            last_recover_ms: scene.last_spring_recover_ms,
        },
    };

    (SceneId(scene.scene_id), owned_scene)
}

fn scene_bin((scene_id, scene): (&SceneId, &OwnedScene)) -> OwnedSceneBin {
    let owner_location = scene.owner_location.map(|location| LocationBin {
        pos: Some(location.pos.into()),
        rot: Some(location.rot.into()),
        last_valid_pos: Some(location.last_valid_pos.into()),
        last_valid_rot: Some(location.last_valid_rot.into()),
        ..LocationBin::default()
    });
    let tag_ops = tag_ops_bin(&scene.tag_ops);
    let weather_areas = scene
        .weather_areas
        .as_ref()
        .map(|areas| SceneWeatherAreasBin {
            open_areas: areas.open.iter().map(|area| area.0).collect(),
            closed_weather_areas: areas.closed.iter().copied().collect(),
            climate_areas: areas
                .climate_types
                .iter()
                .map(|(&area_id, &climate_type)| ClimateAreaBin {
                    area_id,
                    climate_type,
                    ..ClimateAreaBin::default()
                })
                .collect(),
            closed_climate_areas: areas.closed_climates.iter().copied().collect(),
            forecasts: areas.forecasts.iter().map(forecast_bin).collect(),
            ..SceneWeatherAreasBin::default()
        });

    OwnedSceneBin {
        scene_id: scene_id.0,
        owner_location,
        tag_ops,
        weather_areas,
        room_locked: scene.room_locked,
        cur_spring_volume: scene.spring.cur,
        last_spring_recover_ms: scene.spring.last_recover_ms,
        ..OwnedSceneBin::default()
    }
}

fn forecast_bin((area, forecast): (&WeatherAreaId, &AreaForecast)) -> WeatherForecastBin {
    WeatherForecastBin {
        height_area_id: area.0,
        climate_type: forecast.climate.0,
        next_climate_time: forecast.next_climate_time,
        forecast_climates: forecast.forecast.iter().map(|climate| climate.0).collect(),
        ..WeatherForecastBin::default()
    }
}

fn forecast_from_bin(bin: WeatherForecastBin) -> (WeatherAreaId, AreaForecast) {
    let forecast = AreaForecast {
        climate: ClimateType(bin.climate_type),
        next_climate_time: bin.next_climate_time,
        forecast: bin.forecast_climates.into_iter().map(ClimateType).collect(),
    };

    (WeatherAreaId(bin.height_area_id), forecast)
}

/// `Reload` is never stored: recording it only drops the earlier op.
fn tag_ops_bin(ops: &[SceneTagOp]) -> Vec<SceneTagOpBin> {
    ops.iter()
        .filter(|op| op.op != TagOp::Reload)
        .map(|op| SceneTagOpBin {
            tag: op.tag.0,
            remove: op.op == TagOp::Remove,
            ..SceneTagOpBin::default()
        })
        .collect()
}

fn tag_ops_from_bin(bins: &[SceneTagOpBin]) -> Vec<SceneTagOp> {
    bins.iter()
        .map(|op| SceneTagOp {
            tag: SceneTagId(op.tag),
            op: if op.remove { TagOp::Remove } else { TagOp::Add },
        })
        .collect()
}

fn scene_id(raw: u32) -> Option<SceneId> {
    (raw != 0).then_some(SceneId(raw))
}

fn vec3(bin: Option<VecBin>) -> Vec3 {
    bin.map(Vec3::from).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use open_shen_proto::game::MotionState;
    use open_shen_types::{Uid, UnixMillis};

    use super::*;
    use crate::enter::{Resolved, TransferDest};
    use crate::proto::SCHEMA_LOCK;
    use crate::team::current_avatar;
    use crate::testing;

    fn location(base: f32) -> SceneLocation {
        SceneLocation {
            pos: Vec3::new(base, 1.0, 2.0),
            rot: Vec3::new(0.0, base, 0.0),
            last_valid_pos: Vec3::new(base, 0.5, 2.0),
            last_valid_rot: Vec3::new(0.0, base, 1.0),
        }
    }

    fn rich_world() -> OwnedWorld {
        let mut owned = OwnedWorld {
            game_ms: 0,
            game_lock: TimeLock::Locked,
            weather_lock: WeatherLock::Locked,
            ..OwnedWorld::default()
        };

        owned.level_tags.extend([LevelTagId(12), LevelTagId(4)]);
        owned.scenes.insert(
            SceneId(1001),
            OwnedScene {
                owner_location: None,
                tag_ops: vec![SceneTagOp { tag: SceneTagId(8), op: TagOp::Remove }],
                weather_areas: None,
                room_locked: true,
                spring: SpringPool::default(),
            },
        );
        owned.scenes.insert(
            SceneId(3),
            OwnedScene {
                owner_location: Some(location(7.0)),
                tag_ops: vec![SceneTagOp { tag: SceneTagId(1), op: TagOp::Add }],
                weather_areas: Some(WeatherAreas {
                    open: [WeatherAreaId(9), WeatherAreaId(2)].into(),
                    closed: [30, 10].into(),
                    climate_types: [(6, 4), (2, 3)].into(),
                    closed_climates: [5, 1].into(),
                    forecasts: [(
                        WeatherAreaId(9),
                        AreaForecast {
                            climate: ClimateType(5),
                            next_climate_time: 960,
                            forecast: [ClimateType(3), ClimateType(1)].into(),
                        },
                    )]
                    .into(),
                }),
                room_locked: false,
                spring: SpringPool { cur: 1234.5, last_recover_ms: 99_000 },
            },
        );

        owned
    }

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, SCHEMA_LOCK);
    }

    #[test]
    fn owned_world_round_trips_without_a_transient_dungeons_tag_ops() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.world.entity_mut(owner).insert(rich_world());
        let root = harness.world.resource::<WorldState>().root;
        let now = harness.world.resource::<WallClock>().now();
        harness
            .world
            .entity_mut(root)
            .insert(PausableClock::new(90_000, now));

        let envelope = harness.save(owner);
        let restored = harness.restore(Uid(1), &envelope);
        let mut expected = OwnedWorld { game_ms: 90_000, ..rich_world() };
        let dungeon = expected.scenes.get_mut(&testing::DUNGEON).unwrap();
        dungeon.tag_ops.clear();
        assert_eq!(restored.get::<OwnedWorld>(), Some(&expected));
    }

    #[test]
    fn moving_does_not_dirty_owned_world_but_is_saved() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let owner = harness.player(harness.owner);
        harness.world.entity_mut(owner).insert((
            rich_world(),
            SavedPresence {
                cur_scene: Some(SceneId(3)),
                ..SavedPresence::default()
            },
        ));
        harness.save(owner);
        let owned_tick = |world: &World| {
            world
                .entity(owner)
                .get_ref::<OwnedWorld>()
                .unwrap()
                .last_changed()
        };

        let before = owned_tick(&harness.world);

        let to = Vec3::new(9.0, 9.0, 9.0);
        harness.walk(harness.owner, avatar, to, MotionState::WALK);
        assert_eq!(owned_tick(&harness.world), before);
        let envelope = harness.save(owner);
        let restored = harness.restore(Uid(1), &envelope);
        let saved = &restored.get::<OwnedWorld>().unwrap().scenes[&SceneId(3)];
        assert_eq!(saved.owner_location.unwrap().pos, to);
    }

    #[test]
    fn a_walked_owner_saved_and_restored_resumes_at_its_last_valid_position() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let avatar = current_avatar(&harness.world, owner).unwrap();
        let valid = Vec3::new(11.0, 2.0, 3.0);
        let then = Vec3::new(12.0, 2.0, 3.0);
        harness.walk_past_last_valid(harness.owner, avatar, valid, then);

        let envelope = harness.save(owner);
        let restored = harness.restore(harness.owner, &envelope);
        let Ok(Resolved::Here(dest)) = restored.resolve(&TransferDest::Resume) else {
            panic!("resume did not resolve here");
        };

        assert_eq!((dest.scene_id, dest.pos), (SceneId(3), valid));
    }

    #[test]
    fn an_owner_saved_while_swimming_resumes_at_the_last_ground_spot() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let avatar = current_avatar(&harness.world, owner).unwrap();
        let shore = Vec3::new(11.0, 2.0, 3.0);
        harness.walk_past_last_valid(harness.owner, avatar, shore, shore);
        let now = harness.world.resource::<WallClock>().now().0;
        harness
            .world
            .resource_mut::<WallClock>()
            .set(UnixMillis(now + 2000));
        let water = Vec3::new(15.0, 1.0, 3.0);
        harness.walk(harness.owner, avatar, water, MotionState::SWIM_IDLE);

        let envelope = harness.save(owner);
        let restored = harness.restore(harness.owner, &envelope);
        let Ok(Resolved::Here(dest)) = restored.resolve(&TransferDest::Resume) else {
            panic!("resume did not resolve here");
        };

        assert_eq!(dest.pos, shore);
    }

    #[test]
    fn presence_round_trips_the_resume_flag() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        let presence = SavedPresence {
            cur_scene: Some(SceneId(1001)),
            prev_scene: Some(SceneId(3)),
            prev_pos: Vec3::new(1.0, 2.0, 3.0),
            prev_rot: Vec3::new(0.0, 180.0, 0.0),
            resume_at_prev: true,
        };

        harness.world.entity_mut(owner).insert(presence);

        let envelope = harness.save(owner);
        let restored = harness.restore(Uid(1), &envelope);
        assert_eq!(restored.get::<SavedPresence>(), Some(&presence));
    }

    #[test]
    fn presence_carries_the_owned_worlds_tag_ops_without_a_transient_dungeons() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.world.entity_mut(owner).insert(rich_world());

        let envelope = harness.save(owner);
        let restored = harness.restore(Uid(1), &envelope);
        let added = SceneTagOp { tag: SceneTagId(1), op: TagOp::Add };
        let expected = OwnWorldTags(BTreeMap::from([(SceneId(3), vec![added])]));
        assert_eq!(restored.get::<OwnWorldTags>(), Some(&expected));
    }

    #[test]
    fn presence_keeps_the_loaded_own_world_tags_while_a_guest() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        let removed = SceneTagOp { tag: SceneTagId(7), op: TagOp::Remove };
        let carried = OwnWorldTags(BTreeMap::from([(SceneId(5), vec![removed])]));
        let mut guest = harness.world.entity_mut(owner);
        guest.remove::<OwnedWorld>();
        guest.insert(carried.clone());

        let envelope = harness.save(owner);
        let restored = harness.restore(Uid(1), &envelope);
        assert_eq!(restored.get::<OwnWorldTags>(), Some(&carried));
    }

    #[test]
    fn presence_round_trips_the_area_play() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.world.entity_mut(owner).insert(AreaPlay::Climate);

        let envelope = harness.save(owner);
        let restored = harness.restore(Uid(1), &envelope);
        assert_eq!(restored.get::<AreaPlay>(), Some(&AreaPlay::Climate));
    }

    #[test]
    fn presence_round_trips_a_guests_pending_room_locks() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        let pending = PendingRoomLocks(BTreeMap::from([
            (SceneId(2001), true),
            (SceneId(2002), false),
        ]));
        harness.world.entity_mut(owner).insert(pending.clone());

        let envelope = harness.save(owner);
        let restored = harness.restore(Uid(1), &envelope);
        assert_eq!(restored.get::<PendingRoomLocks>(), Some(&pending));
    }
}
