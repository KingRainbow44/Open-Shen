use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_resources::SceneRow;
use open_shen_types::{PointId, SceneId};

use super::{MapAreas, ScenePoints, SceneProgress};
use crate::proto::{ScenePointsBin, SceneProgressCompBin};

pub const SCENE_PROGRESS: PersistEntry = PersistEntry {
    tag: "player-core/scene-progress",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed,
    save,
    load,
};

fn changed(cx: &DirtyCx) -> bool {
    changed_on_root::<SceneProgress>(cx) || changed_on_root::<MapAreas>(cx)
}

/// A transient dungeon's points stay out: official keeps them on the instance.
fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let progress = root.get::<SceneProgress>();
    let map_areas = root.get::<MapAreas>();
    if progress.is_none() && map_areas.is_none() {
        return Ok(());
    }
    let data = &cx.world().resource::<GameData>().0;
    let kept = |scene: &SceneId| {
        let row = data.scene().scenes.get(*scene);
        !row.is_some_and(SceneRow::is_transient_dungeon)
    };

    SceneProgressCompBin {
        scenes: progress
            .iter()
            .flat_map(|progress| &progress.0)
            .filter(|(scene, _)| kept(scene))
            .map(|(scene, points)| (scene.0, points_to_bin(points)))
            .collect(),
        map_areas: map_areas.map(|areas| areas.0.clone()).unwrap_or_default(),
        ..Default::default()
    }
    .encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = SceneProgressCompBin::decode(bytes)?;
    let progress = SceneProgress(
        bin.scenes
            .into_iter()
            .map(|(scene, points)| (SceneId(scene), points_from_bin(points)))
            .collect(),
    );
    let root = cx.root();
    let mut entity = cx.world().entity_mut(root);
    entity.insert(progress);
    if !bin.map_areas.is_empty() {
        entity.insert(MapAreas(bin.map_areas));
    }
    Ok(())
}

fn points_to_bin(points: &ScenePoints) -> ScenePointsBin {
    let ids = |set: &std::collections::BTreeSet<PointId>| set.iter().map(|id| id.0).collect();
    ScenePointsBin {
        points: ids(&points.points),
        locked_points: ids(&points.locked_points),
        areas: points.areas.iter().copied().collect(),
        hidden_points: ids(&points.hidden),
        unhidden_points: ids(&points.unhidden),
        group_unlimit_points: ids(&points.group_unlimit),
        ..Default::default()
    }
}

fn point_ids(ids: Vec<u32>) -> BTreeSet<PointId> {
    ids.into_iter().map(PointId).collect()
}

fn points_from_bin(bin: ScenePointsBin) -> ScenePoints {
    ScenePoints {
        points: bin.points.into_iter().map(PointId).collect(),
        locked_points: bin.locked_points.into_iter().map(PointId).collect(),
        areas: bin.areas.into_iter().collect(),
        hidden: point_ids(bin.hidden_points),
        unhidden: point_ids(bin.unhidden_points),
        group_unlimit: point_ids(bin.group_unlimit_points),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use super::*;
    use crate::basic::testing::{Harness, NOW};
    use crate::scene_progress::tests::{DUNGEON, TEYVAT, WAYPOINT};
    use crate::scene_progress::{is_point_unlocked, unlock_area, unlock_point};

    #[test]
    fn scene_progress_comp_bin_encodes_to_the_golden_bytes() {
        let bytes = b"\x0a\x0a\x08\x03\x12\x06\x0a\x01\x0a\x12\x01\x0b";
        let bin = SceneProgressCompBin::decode(bytes).unwrap();
        let expected = SceneProgressCompBin {
            scenes: BTreeMap::from([(
                3,
                ScenePointsBin {
                    points: vec![10],
                    locked_points: vec![11],
                    ..Default::default()
                },
            )]),
            ..Default::default()
        };
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn scene_progress_round_trips_every_set() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        unlock_area(&mut harness.world, player, TEYVAT, 1);
        let mut progress = harness.world.get_mut::<SceneProgress>(player).unwrap();
        let teyvat = progress.0.get_mut(&TEYVAT).unwrap();
        teyvat.locked_points.insert(PointId(11));
        teyvat.hidden.insert(PointId(12));
        teyvat.unhidden.insert(PointId(13));
        teyvat.group_unlimit.insert(PointId(14));
        let saved = harness.world.get::<SceneProgress>(player).unwrap().clone();

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);
        let (world, player) = (&restored.world, restored.player);
        assert_eq!(world.get::<SceneProgress>(player), Some(&saved));
        assert!(is_point_unlocked(world, player, TEYVAT, WAYPOINT));
        assert!(!is_point_unlocked(world, player, SceneId(5), WAYPOINT));
    }

    #[test]
    fn changed_map_areas_round_trip() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let areas = MapAreas(BTreeMap::from([(1, false), (2, true)]));
        harness.world.entity_mut(player).insert(areas.clone());

        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        assert_eq!(world.get::<MapAreas>(restored.player), Some(&areas));
    }

    #[test]
    fn a_transient_dungeons_points_are_not_saved() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        let mut progress = harness.world.get_mut::<SceneProgress>(player).unwrap();
        let dungeon = progress.0.entry(DUNGEON).or_default();
        dungeon.points.insert(PointId(1));

        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let progress = restored
            .world
            .get::<SceneProgress>(restored.player)
            .unwrap();
        assert!(!progress.0.contains_key(&DUNGEON));
        assert!(progress.0.contains_key(&TEYVAT));
    }

    #[test]
    fn an_empty_blob_loads_no_progress() {
        let mut envelope = Harness::spawned().snapshot();
        let empty = StoredBlob {
            schema: SCENE_PROGRESS.schema,
            data: Arc::from([]),
        };
        envelope
            .components
            .insert(SCENE_PROGRESS.tag.to_owned(), empty);

        let restored = Harness::restored(&envelope, NOW, false);
        let progress = restored.world.get::<SceneProgress>(restored.player);
        assert_eq!(progress, Some(&SceneProgress::default()));
    }
}
