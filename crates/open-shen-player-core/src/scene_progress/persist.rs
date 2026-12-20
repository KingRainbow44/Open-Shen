use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_resources::SceneRow;
use open_shen_types::{MonsterId, PointId, SceneId, Vec3};

use super::{
    GadgetChains, MapAreas, MapLayers, MapMark, MapMarks, ObtainedWoodTypes, ScenePoints,
    SceneProgress, SeenMonsters,
};
use crate::proto::{MapMarkBin, ScenePointsBin, SceneProgressCompBin};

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
    changed_on_root::<SceneProgress>(cx)
        || changed_on_root::<MapAreas>(cx)
        || changed_on_root::<MapLayers>(cx)
        || changed_on_root::<MapMarks>(cx)
        || changed_on_root::<GadgetChains>(cx)
        || changed_on_root::<ObtainedWoodTypes>(cx)
        || changed_on_root::<SeenMonsters>(cx)
}

/// A transient dungeon's points stay out: they live on the instance.
fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let progress = root.get::<SceneProgress>();
    let map_areas = root.get::<MapAreas>();
    let marks = root.get::<MapMarks>();
    let chains = root.get::<GadgetChains>();
    let woods = root.get::<ObtainedWoodTypes>();
    let layers = root.get::<MapLayers>();
    let seen = root.get::<SeenMonsters>();
    let empty = progress.is_none() && map_areas.is_none() && marks.is_none();
    if empty && chains.is_none() && woods.is_none() && layers.is_none() && seen.is_none() {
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
        marks: marks
            .iter()
            .flat_map(|marks| &marks.0)
            .map(mark_to_bin)
            .collect(),
        gadget_chains: chains.map(|chains| chains.0.clone()).unwrap_or_default(),
        obtained_wood_types: woods
            .iter()
            .flat_map(|woods| woods.0.iter().copied())
            .collect(),
        unlocked_map_layers: layers
            .iter()
            .flat_map(|layers| layers.layers.iter().copied())
            .collect(),
        unlocked_map_layer_groups: layers
            .iter()
            .flat_map(|layers| layers.groups.iter().copied())
            .collect(),
        seen_monsters: seen
            .iter()
            .flat_map(|seen| seen.0.iter().map(|id| id.0))
            .collect(),
        ..Default::default()
    }
    .encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = SceneProgressCompBin::decode(bytes)?;
    let mut progress = SceneProgress(
        bin.scenes
            .into_iter()
            .map(|(scene, points)| (SceneId(scene), points_from_bin(points)))
            .collect(),
    );
    // Repair saves with a statue but no map coverage without replaying rewards or events.
    if let Some(data) = cx.world().get_resource::<GameData>() {
        for (&scene, points) in &mut progress.0 {
            for (tower, area) in super::statue_areas(&data.0, scene) {
                if points.points.contains(&tower) && !points.locked_points.contains(&tower) {
                    points.areas.insert(area);
                }
            }
        }
    }
    let root = cx.root();
    let mut entity = cx.world().entity_mut(root);
    entity.insert(progress);
    if !bin.map_areas.is_empty() {
        entity.insert(MapAreas(bin.map_areas));
    }

    if !bin.marks.is_empty() {
        entity.insert(MapMarks(bin.marks.into_iter().map(mark_from_bin).collect()));
    }

    if !bin.gadget_chains.is_empty() {
        entity.insert(GadgetChains(bin.gadget_chains));
    }

    if !bin.obtained_wood_types.is_empty() {
        let woods = bin.obtained_wood_types.into_iter().collect();
        entity.insert(ObtainedWoodTypes(woods));
    }

    if !bin.unlocked_map_layers.is_empty() || !bin.unlocked_map_layer_groups.is_empty() {
        entity.insert(MapLayers {
            layers: bin.unlocked_map_layers.into_iter().collect(),
            groups: bin.unlocked_map_layer_groups.into_iter().collect(),
        });
    }

    if !bin.seen_monsters.is_empty() {
        let seen = bin.seen_monsters.into_iter().map(MonsterId).collect();
        entity.insert(SeenMonsters(seen));
    }

    Ok(())
}

fn mark_to_bin(mark: &MapMark) -> MapMarkBin {
    MapMarkBin {
        scene_id: mark.scene_id.0,
        name: mark.name.clone(),
        x: mark.pos.x,
        y: mark.pos.y,
        z: mark.pos.z,
        point_type: mark.point_type as u32,
        monster_id: mark.monster_id,
        from_type: mark.from_type as u32,
        quest_id: mark.quest_id,
        map_layer_id: mark.map_layer_id,
        ..Default::default()
    }
}

fn mark_from_bin(bin: MapMarkBin) -> MapMark {
    MapMark {
        scene_id: SceneId(bin.scene_id),
        name: bin.name,
        pos: Vec3::new(bin.x, bin.y, bin.z),
        point_type: bin.point_type as i32,
        monster_id: bin.monster_id,
        from_type: bin.from_type as i32,
        quest_id: bin.quest_id,
        map_layer_id: bin.map_layer_id,
    }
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
        unlocked: points.unlocked,
        unlocked_forces: points.forces.iter().copied().collect(),
        interacted_entries: points.interacted.iter().copied().collect(),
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
        unlocked: bin.unlocked,
        forces: bin.unlocked_forces.into_iter().collect(),
        not_explored: BTreeSet::new(),
        to_be_explored: BTreeSet::new(),
        interacted: bin.interacted_entries.into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use super::*;
    use crate::basic::testing::{Harness, NOW};
    use crate::scene_progress::tests::{DOMAIN, DUNGEON, STATUE, TEYVAT, WAYPOINT};
    use crate::scene_progress::{
        hold_unexplored, is_point_unlocked, map_layer_group_scenes, map_layer_scenes,
        set_to_be_explored, unlock_area, unlock_point,
    };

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
        teyvat.unlocked = true;
        teyvat.forces.insert(4);
        teyvat.interacted.insert(7);
        let saved = harness.world.get::<SceneProgress>(player).unwrap().clone();

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);
        let (world, player) = (&restored.world, restored.player);
        assert_eq!(world.get::<SceneProgress>(player), Some(&saved));
        assert!(is_point_unlocked(world, player, TEYVAT, WAYPOINT));
        assert!(!is_point_unlocked(world, player, SceneId(5), WAYPOINT));
    }

    #[test]
    fn login_repairs_missing_statue_coverage_and_returns_saved_points() {
        use crate::scene_progress::{fill_scene_area_rsp, fill_scene_point_rsp};

        let mut harness = Harness::spawned();
        let player = harness.player;
        assert!(unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT));
        assert!(unlock_point(&mut harness.world, player, TEYVAT, STATUE));
        let mut progress = harness.world.get_mut::<SceneProgress>(player).unwrap();
        progress.0.get_mut(&TEYVAT).unwrap().areas.clear();

        let restored = Harness::restored(&harness.snapshot(), NOW, false);
        let mut points =
            super::super::GetScenePointRsp { scene_id: TEYVAT.0, ..Default::default() };
        fill_scene_point_rsp(&restored.world, restored.player, &mut points);
        assert_eq!(points.unlocked_point_list, [WAYPOINT.0, STATUE.0]);
        assert_eq!(points.unlock_area_list, [1]);
        let mut areas = super::super::GetSceneAreaRsp { scene_id: TEYVAT.0, ..Default::default() };
        fill_scene_area_rsp(&restored.world, restored.player, &mut areas);
        assert_eq!(areas.area_id_list, [1]);
    }

    #[test]
    fn map_marks_round_trip() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let pin = MapMark {
            scene_id: TEYVAT,
            name: "pin".to_owned(),
            pos: Vec3::new(1.5, 2.0, -3.0),
            point_type: 2,
            monster_id: 21010101,
            from_type: 1,
            quest_id: 35104,
            map_layer_id: 3701,
        };

        let marks = MapMarks(vec![pin]);
        harness.world.entity_mut(player).insert(marks.clone());

        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        assert_eq!(world.get::<MapMarks>(restored.player), Some(&marks));
    }

    #[test]
    fn unlocked_map_layers_and_groups_round_trip() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let layers = MapLayers {
            layers: BTreeSet::from([2901, 3701]),
            groups: BTreeSet::from([37]),
        };

        harness.world.entity_mut(player).insert(layers.clone());

        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        assert_eq!(world.get::<MapLayers>(restored.player), Some(&layers));
    }

    #[test]
    fn emptied_map_layers_restore_as_absent_and_list_the_same_scenes() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert(MapLayers::default());
        let before = (
            map_layer_scenes(&harness.world, player),
            map_layer_group_scenes(&harness.world, player),
        );

        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        let after = (
            map_layer_scenes(world, restored.player),
            map_layer_group_scenes(world, restored.player),
        );
        assert_eq!(world.get::<MapLayers>(restored.player), None);
        assert_eq!(after, before);
    }

    #[test]
    fn gadget_chains_round_trip() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let chains = GadgetChains(BTreeMap::from([(100001, 2), (100004, 0)]));
        harness.world.entity_mut(player).insert(chains.clone());

        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        assert_eq!(world.get::<GadgetChains>(restored.player), Some(&chains));
    }

    #[test]
    fn obtained_wood_types_round_trip() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let woods = ObtainedWoodTypes(BTreeSet::from([1, 17, 34]));
        harness.world.entity_mut(player).insert(woods.clone());

        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        assert_eq!(
            world.get::<ObtainedWoodTypes>(restored.player),
            Some(&woods)
        );
    }

    #[test]
    fn seen_monsters_round_trip() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let seen = SeenMonsters(BTreeSet::from([
            MonsterId(20_010_101),
            MonsterId(28_020_301),
        ]));
        harness.world.entity_mut(player).insert(seen.clone());

        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        assert_eq!(world.get::<SeenMonsters>(restored.player), Some(&seen));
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
    fn the_held_entrances_are_not_saved_but_their_relock_is() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        unlock_point(&mut harness.world, player, TEYVAT, DOMAIN);
        hold_unexplored(&mut harness.world, player, TEYVAT, BTreeSet::from([DOMAIN]));

        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let (world, player) = (&restored.world, restored.player);
        let teyvat = &world.get::<SceneProgress>(player).unwrap().0[&TEYVAT];
        assert!(teyvat.not_explored.is_empty());
        assert_eq!(teyvat.points, BTreeSet::from([WAYPOINT]));
    }

    #[test]
    fn the_to_be_explored_entrances_are_not_saved() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        set_to_be_explored(&mut harness.world, player, TEYVAT, BTreeSet::from([DOMAIN]));

        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let (world, player) = (&restored.world, restored.player);
        let teyvat = &world.get::<SceneProgress>(player).unwrap().0[&TEYVAT];
        assert!(teyvat.to_be_explored.is_empty());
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
        let empty = StoredBlob { schema: SCENE_PROGRESS.schema, data: Arc::from([]) };
        envelope
            .components
            .insert(SCENE_PROGRESS.tag.to_owned(), empty);

        let restored = Harness::restored(&envelope, NOW, false);
        let progress = restored.world.get::<SceneProgress>(restored.player);
        assert_eq!(progress, Some(&SceneProgress::default()));
    }
}
