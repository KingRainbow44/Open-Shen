//! One-off gather points by type and Remote cell, and the one-offs a group holds dead.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_lua::{BlockGroupEntry, GroupScript};
use open_shen_protobuf::Message;
use open_shen_types::{ConfigId, GroupId, SceneId, Vec3};
use open_shen_world_scene::aoi::Cell;
use open_shen_world_scene::scene::scene_entity;
use tracing::warn;

use crate::group::{GroupIndex, GroupKey, MemberKind};
use crate::persist::{BlockStore, GROUP_STATE, member_key};
use crate::proto::GroupStateCompBin;
use crate::records::GroupRecords;
use crate::scripts::{GroupLoadMesh, REMOTE_MESH, SceneScripts};

/// A one-off gadget of a group script that has a gather `point_type`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OneoffGatherPoint {
    pub group: GroupId,
    pub config: ConfigId,
    pub pos: Vec3,
    /// In the Remote mesh.
    pub cell: Cell,
}

/// A scene's one-off gather points by `point_type`.
#[derive(Clone, Debug, Default)]
pub struct OneoffGatherPoints(HashMap<u32, Vec<OneoffGatherPoint>>);

impl OneoffGatherPoints {
    /// A point off the Remote mesh is left out: there is no grid to file it in.
    pub(crate) fn build(
        mesh: &GroupLoadMesh,
        groups: &[(BlockGroupEntry, Arc<GroupScript>)],
    ) -> Self {
        let mut points: HashMap<u32, Vec<OneoffGatherPoint>> = HashMap::new();
        for (entry, script) in groups {
            for gadget in &script.gadgets {
                let point_type = gadget.point_type.unwrap_or_default();
                if !gadget.is_oneoff || point_type == 0 {
                    continue;
                }

                let cell = mesh.coordinate(REMOTE_MESH, gadget.pos.xz());
                if !mesh.in_map(REMOTE_MESH, cell) {
                    continue;
                }

                let point = OneoffGatherPoint {
                    group: entry.id,
                    config: gadget.config_id,
                    pos: gadget.pos,
                    cell,
                };

                points.entry(point_type).or_default().push(point);
            }
        }

        Self(points)
    }

    pub fn of_type(&self, point_type: u32) -> &[OneoffGatherPoint] {
        self.0
            .get(&point_type)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Finds the entries `range` Remote cells or fewer away per axis.
    pub fn near(
        &self,
        mesh: &GroupLoadMesh,
        from: Vec3,
        range: u32,
        point_type: u32,
    ) -> Vec<&OneoffGatherPoint> {
        let centre = mesh.coordinate(REMOTE_MESH, from.xz());
        let within = |mine: i32, theirs: i32| mine.abs_diff(theirs) <= range;

        self.of_type(point_type)
            .iter()
            .filter(|point| within(centre.x, point.cell.x) && within(centre.z, point.cell.z))
            .collect()
    }
}

/// Every gadget dead in `group`, one-off or not, loaded or saved.
pub fn dead_gadgets(world: &World, scene: SceneId, group: GroupId) -> BTreeSet<ConfigId> {
    dead_of(world, scene, group, Deaths::Any)
}

/// The one-off gadgets dead in `group`, loaded or saved.
pub fn dead_oneoff_gadgets(world: &World, scene: SceneId, group: GroupId) -> BTreeSet<ConfigId> {
    dead_of(world, scene, group, Deaths::Oneoff)
}

/// Which of a group's dead lists a read takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Deaths {
    Oneoff,
    Any,
}

fn dead_of(world: &World, scene: SceneId, group: GroupId, deaths: Deaths) -> BTreeSet<ConfigId> {
    let loaded = scene_entity(world, scene)
        .and_then(|scene| {
            world
                .resource::<GroupIndex>()
                .get(GroupKey { scene, group })
        })
        .and_then(|entity| world.get::<GroupRecords>(entity));
    if let Some(records) = loaded {
        let oneoffs = records.oneoff_dead.keys().copied();
        let others = records
            .dead
            .iter()
            .copied()
            .filter(|_| deaths == Deaths::Any);

        return of_kind(oneoffs.chain(others), MemberKind::Gadget);
    }

    saved_state(world, scene, group).map_or_else(BTreeSet::new, |bin| {
        saved_dead(&bin, deaths, MemberKind::Gadget)
    })
}

/// An unloaded group's save, `None` for a group never visited.
///
/// An unreadable one reads as `None` too, which the group's own load reports.
pub(super) fn saved_state(
    world: &World,
    scene: SceneId,
    group: GroupId,
) -> Option<GroupStateCompBin> {
    let scripts = world.get_resource::<SceneScripts>()?;
    let (block, _) = scripts.0.get(&scene)?.entries.get(&group)?;
    let envelope = world.get_resource::<BlockStore>()?.group(*block, group)?;
    let blob = envelope.components.get(GROUP_STATE.tag)?;

    GroupStateCompBin::decode(&blob.data[..])
        .inspect_err(|error| warn!("group {group}: saved state unreadable: {error}"))
        .ok()
}

/// Dead, or a chest opened.
pub(super) fn saved_gone(
    bin: &GroupStateCompBin,
    deaths: Deaths,
    kind: MemberKind,
) -> BTreeSet<ConfigId> {
    let mut gone = saved_dead(bin, deaths, kind);
    if kind == MemberKind::Gadget {
        gone.extend(bin.opened_chests.iter().copied().map(ConfigId));
    }

    gone
}

fn of_kind(
    members: impl Iterator<Item = (MemberKind, ConfigId)>,
    wanted: MemberKind,
) -> BTreeSet<ConfigId> {
    members
        .filter(|(kind, _)| *kind == wanted)
        .map(|(_, config)| config)
        .collect()
}

fn saved_dead(bin: &GroupStateCompBin, deaths: Deaths, kind: MemberKind) -> BTreeSet<ConfigId> {
    let oneoffs = bin
        .oneoff_dead
        .iter()
        .filter_map(|record| member_key(record.member.as_ref()?));
    let others = bin
        .dead
        .iter()
        .filter(|_| deaths == Deaths::Any)
        .filter_map(member_key);

    of_kind(oneoffs.chain(others), kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::{UnloadReason, unload_group};
    use crate::testing::{BIG_WORLD, Harness, Setup};

    const POINTS: &str = r#"
gadgets = {
    { config_id = 1, gadget_id = 1, pos = { x = 150, y = 0, z = 150 },
      point_type = 4002, isOneoff = true },
    { config_id = 2, gadget_id = 1, pos = { x = 160, y = 0, z = 150 }, point_type = 4002 },
    { config_id = 3, gadget_id = 1, pos = { x = 1600, y = 0, z = 1600 },
      point_type = 4002, isOneoff = true },
    { config_id = 4, gadget_id = 1, pos = { x = 170, y = 0, z = 150 },
      point_type = 9001, isOneoff = true },
    { config_id = 5, gadget_id = 1, pos = { x = 180, y = 0, z = 150 }, isOneoff = true },
}
init_config = { suite = 1 }
suites = { { gadgets = { 1, 2, 3, 4, 5 }, rand_weight = 100 } }
"#;

    fn harness() -> Harness {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), POINTS)],
            ..Setup::default()
        };
        Harness::new(setup)
    }

    fn configs(points: &[&OneoffGatherPoint]) -> Vec<u32> {
        points.iter().map(|point| point.config.0).collect()
    }

    #[test]
    fn one_off_gather_points_are_indexed_by_type_and_remote_cell() {
        let harness = harness();
        let scripts = harness.world.resource::<SceneScripts>().clone();
        let groups = &scripts.0[&BIG_WORLD];
        let points = &groups.oneoff_gathers;
        let from = Vec3::new(100.0, 0.0, 100.0);

        let next_door = points.near(&groups.load_mesh, from, 1, 4002);
        let anywhere = points.near(&groups.load_mesh, from, 999, 4002);

        assert_eq!(configs(&next_door), [1]);
        assert_eq!(configs(&anywhere), [1, 3]);
        assert_eq!(points.of_type(4002)[1].cell, Cell { x: 3, z: 3 });
        assert_eq!(points.of_type(9001)[0].config, ConfigId(4));
        assert!(points.of_type(0).is_empty());
    }

    #[test]
    fn the_dead_one_offs_of_a_group_are_read_loaded_then_saved() {
        let mut harness = harness();
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        for config in [1, 2] {
            let gadget = harness.member(group, MemberKind::Gadget, config).unwrap();
            harness.kill(gadget);
        }

        let loaded = dead_oneoff_gadgets(&harness.world, BIG_WORLD, GroupId(7));
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        let saved = dead_oneoff_gadgets(&harness.world, BIG_WORLD, GroupId(7));

        assert_eq!(loaded, BTreeSet::from([ConfigId(1)]));
        assert_eq!(saved, loaded);
        assert!(dead_oneoff_gadgets(&harness.world, BIG_WORLD, GroupId(8)).is_empty());
    }

    #[test]
    fn every_dead_gadget_of_a_group_is_read_loaded_then_saved() {
        let mut harness = harness();
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        for config in [1, 2] {
            let gadget = harness.member(group, MemberKind::Gadget, config).unwrap();
            harness.kill(gadget);
        }

        let loaded = dead_gadgets(&harness.world, BIG_WORLD, GroupId(7));
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        let saved = dead_gadgets(&harness.world, BIG_WORLD, GroupId(7));

        assert_eq!(loaded, BTreeSet::from([ConfigId(1), ConfigId(2)]));
        assert_eq!(saved, loaded);
        assert!(dead_gadgets(&harness.world, BIG_WORLD, GroupId(8)).is_empty());
    }
}
