pub mod gather_points;
pub mod oneoff_gather;
pub mod sought;
pub mod timer;
pub mod vm;

use std::collections::{BTreeSet, HashMap};
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::{iter, panic, thread};

use open_shen_ecs::prelude::*;
use open_shen_lua::{
    BlockGroupEntry, ChunkKey, GroupScript, LuaError, RegionScript, SceneScript, Vm,
};
use open_shen_types::{BlockId, GadgetId, GroupId, MonsterId, SceneId, Vec2, Vec3};
use open_shen_world_scene::aoi::{Cell, VisionLevel, VisionTable, VisionTypeMutex};
use open_shen_world_scene::weather::MeshCell;
use tracing::{debug, warn};

use crate::consts::{EventType, RegionShape};
use crate::group::MemberKind;
use crate::load::GroupLoadConfig;
use crate::scripts::gather_points::GatherPoints;
use crate::scripts::oneoff_gather::OneoffGatherPoints;
use crate::scripts::sought::SoughtMember;

/// The mesh origin snaps in steps of this.
const MESH_UNIT_M: f32 = 1000.0;

/// The levels with a load mesh, in mesh order.
///
/// Nearby and SuperNearby have none.
const MESH_LEVELS: [VisionLevel; 4] = [
    VisionLevel::Normal,
    VisionLevel::LittleRemote,
    VisionLevel::Remote,
    VisionLevel::Super,
];

/// Remote's index in `MESH_LEVELS`, the mesh one-off gather points are filed in.
pub(crate) const REMOTE_MESH: usize = 2;

const MISSING_BLOCK_SCENES_SHOWN: usize = 10;

/// Every scene's groups, filled by the game at startup.
///
/// A world clones the handle map.
#[derive(Resource, Clone, Default)]
pub struct SceneScripts(pub Arc<HashMap<SceneId, Arc<SceneGroups>>>);

pub struct SceneGroups {
    pub scene: SceneScript,
    pub entries: HashMap<GroupId, (BlockId, BlockGroupEntry)>,
    pub load_mesh: GroupLoadMesh,
    pub gathers: GatherPoints,
    pub oneoff_gathers: OneoffGatherPoints,
    pub sought: Vec<SoughtMember>,
    /// From `groups_replacement.lua`: each group and the groups it replaces, cycles dropped.
    pub replaces: HashMap<GroupId, Vec<GroupId>>,
    /// From `scene<N>_vision_type_mutex.lua`.
    ///
    /// A missing or broken file is none.
    pub vision_mutex: VisionTypeMutex,
    /// Groups with an `EVENT_DEATH_ZONE_STATUS_CHANGE` trigger, sorted.
    pub death_zone_listeners: Vec<GroupId>,
    /// Listed blocks whose script the pack lacks, so their groups never load.
    pub missing_blocks: Vec<BlockId>,
}

/// A member row's `visionLevel`.
///
/// `Unknown` for a name `VisionLevel` lacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowLevel {
    Level(VisionLevel),
    Unknown,
}

/// `MonsterExcelConfigData` and `GadgetExcelConfigData` levels.
///
/// A row without one is Normal.
#[derive(Clone, Debug, Default)]
pub struct MemberLevels {
    pub monsters: HashMap<MonsterId, RowLevel>,
    pub gadgets: HashMap<GadgetId, RowLevel>,
    /// The gadget and monster ids `SceneGroups::sought` lists.
    pub sought: BTreeSet<(MemberKind, u32)>,
}

/// Normal mesh cells per side of a tile in `GroupLoadMesh::tiles`.
const TILE_CELLS: i32 = 16;

/// The groups to load around each Normal mesh cell, kept as rectangles, not cells.
#[derive(Clone, Debug)]
pub struct GroupLoadMesh {
    origin: Vec2,
    size: Vec2,
    widths: [u32; 4],
    rects: Vec<CellRect>,
    groups: Vec<GroupSpan>,
    /// A tile to the indices in `groups` whose rects touch it.
    tiles: HashMap<Cell, Vec<u32>>,
}

impl GroupLoadMesh {
    /// Snaps the origin, builds the meshes and fills each group's load grid.
    pub fn build(
        scene: &SceneScript,
        groups: &[(BlockGroupEntry, Arc<GroupScript>)],
        levels: &MemberLevels,
        table: &VisionTable,
        config: &GroupLoadConfig,
    ) -> Self {
        let origin = Vec2::new(
            snap(scene.begin_pos.x, scene.vision_anchor.x),
            snap(scene.begin_pos.y, scene.vision_anchor.y),
        );
        let size = Vec2::new(
            scene.size.x + scene.begin_pos.x - origin.x,
            scene.size.y + scene.begin_pos.y - origin.y,
        );
        let mut mesh = Self {
            origin,
            size,
            widths: MESH_LEVELS.map(|level| table.get(level).grid_width_m.max(1)),
            rects: Vec::new(),
            groups: Vec::new(),
            tiles: HashMap::new(),
        };

        for (entry, script) in groups {
            mesh.fill(entry, script, levels, table, config);
        }

        mesh
    }

    /// The cell of a position: `(pos - origin) / width`, truncated toward zero.
    pub fn coordinate(&self, mesh: usize, pos: Vec2) -> Cell {
        let width = self.widths[mesh] as f32;
        Cell {
            x: ((pos.x - self.origin.x) / width).trunc() as i32,
            z: ((pos.y - self.origin.y) / width).trunc() as i32,
        }
    }

    /// Lists the groups whose Normal mesh cells hold a position, once per block entry.
    pub fn groups_at(&self, pos: Vec2) -> Vec<GroupId> {
        let cell = self.coordinate(0, pos);
        if !self.in_map(0, cell) {
            return Vec::new();
        }

        let Some(indices) = self.tiles.get(&tile_of(cell)) else {
            return Vec::new();
        };

        let mut groups = Vec::new();
        for &index in indices {
            let span = self.groups[index as usize];
            let rects = &self.rects[span.start as usize..span.end as usize];
            if rects.iter().any(|rect| rect.contains(cell)) {
                groups.push(span.group);
            }
        }

        groups
    }

    /// Whether the coordinate changed, for Normal and LittleRemote coordinates only.
    pub fn coordinate_changed(&self, last: Vec2, new: Vec2) -> bool {
        (0..2).any(|mesh| self.coordinate(mesh, last) != self.coordinate(mesh, new))
    }

    /// The Normal cell holding `pos`.
    ///
    /// None off the map, where the weather grid has none.
    pub fn normal_cell(&self, pos: Vec2) -> Option<MeshCell> {
        let cell = self.coordinate(0, pos);
        if !self.in_map(0, cell) {
            return None;
        }

        let width = self.widths[0] as f32;
        let low = Vec2::new(
            self.origin.x + cell.x as f32 * width,
            self.origin.y + cell.z as f32 * width,
        );
        let high = Vec2::new(low.x + width, low.y + width);

        Some(MeshCell { low, high })
    }

    /// Whether the cell is in the map: `ceil(size / width)` cells per axis from the origin.
    pub(crate) fn in_map(&self, mesh: usize, cell: Cell) -> bool {
        let (columns, rows) = self.grid(mesh);
        (0..columns).contains(&cell.x) && (0..rows).contains(&cell.z)
    }

    fn grid(&self, mesh: usize) -> (i32, i32) {
        let width = self.widths[mesh] as f32;
        (
            (self.size.x / width).ceil() as i32,
            (self.size.y / width).ceil() as i32,
        )
    }

    /// Fills the mesh, where every scripted group sits in the Normal mesh (no pools).
    fn fill(
        &mut self,
        entry: &BlockGroupEntry,
        script: &GroupScript,
        levels: &MemberLevels,
        table: &VisionTable,
        config: &GroupLoadConfig,
    ) {
        const MESH: usize = 0;
        let width = self.widths[MESH];
        let mut rects = Vec::new();
        rects.extend(self.square(MESH, plane(entry.pos), 1));
        let normal = load_range(table, VisionLevel::Normal, width) + 1;
        let members_filled = (|| {
            for monster in &script.monsters {
                let level = match monster.vision_level.and_then(VisionLevel::from_code) {
                    Some(level) => level,
                    None => resolve(*levels.monsters.get(&monster.monster_id)?, config),
                };
                let radius = load_range(table, level, width) + 1;
                rects.extend(self.square(MESH, plane(monster.pos), radius));
            }

            for npc in &script.npcs {
                rects.extend(self.square(MESH, plane(npc.pos), normal));
            }

            for gadget in &script.gadgets {
                let level = match gadget.vision_level.and_then(VisionLevel::from_code) {
                    Some(level) => level,
                    None => resolve(*levels.gadgets.get(&gadget.gadget_id)?, config),
                };
                let radius = load_range(table, level, width) + 1;
                rects.extend(self.square(MESH, plane(gadget.pos), radius));
            }

            Some(())
        })();
        if members_filled.is_some() {
            for region in &script.regions {
                rects.extend(self.region_cells(MESH, region));
            }
        }

        self.add_group(&rects, entry.id);
    }

    fn square(&self, mesh: usize, pos: Vec2, radius: i32) -> Option<CellRect> {
        let center = self.coordinate(mesh, pos);
        self.rect(mesh, center, center, radius)
    }

    /// A region's bounds plus 1 m, then one cell around.
    fn region_cells(&self, mesh: usize, region: &RegionScript) -> Option<CellRect> {
        let (center, half) = region_bounds(region)?;
        let min = self.coordinate(
            mesh,
            Vec2::new(center.x - half.x - 1.0, center.y - half.y - 1.0),
        );
        let max = self.coordinate(
            mesh,
            Vec2::new(center.x + half.x + 1.0, center.y + half.y + 1.0),
        );

        self.rect(mesh, min, max, 1)
    }

    /// The cells from `min` to `max` grown by `radius`, clipped to the map.
    fn rect(&self, mesh: usize, min: Cell, max: Cell, radius: i32) -> Option<CellRect> {
        let (columns, rows) = self.grid(mesh);
        let min = Cell {
            x: min.x.saturating_sub(radius).max(0),
            z: min.z.saturating_sub(radius).max(0),
        };
        let max = Cell {
            x: max.x.saturating_add(radius).min(columns - 1),
            z: max.z.saturating_add(radius).min(rows - 1),
        };

        (min.x <= max.x && min.z <= max.z).then_some(CellRect { min, max })
    }

    /// Files `group` under every tile its rects touch, once per tile.
    fn add_group(&mut self, rects: &[CellRect], group: GroupId) {
        if rects.is_empty() {
            return;
        }

        let index = u32::try_from(self.groups.len()).expect("fewer than 4 billion groups");
        let start = u32::try_from(self.rects.len()).expect("fewer than 4 billion rects");
        self.rects.extend_from_slice(rects);
        let end = u32::try_from(self.rects.len()).expect("fewer than 4 billion rects");
        self.groups.push(GroupSpan { group, start, end });

        let mut touched = BTreeSet::new();
        for rect in rects {
            let (low, high) = (tile_of(rect.min), tile_of(rect.max));
            for x in low.x..=high.x {
                for z in low.z..=high.z {
                    touched.insert(Cell { x, z });
                }
            }
        }

        for tile in touched {
            self.tiles.entry(tile).or_default().push(index);
        }
    }
}

/// A group and its run of `GroupLoadMesh::rects`.
#[derive(Clone, Copy, Debug)]
struct GroupSpan {
    group: GroupId,
    start: u32,
    end: u32,
}

/// Inclusive cell bounds inside the map.
#[derive(Clone, Copy, Debug)]
struct CellRect {
    min: Cell,
    max: Cell,
}

impl CellRect {
    fn contains(&self, cell: Cell) -> bool {
        (self.min.x..=self.max.x).contains(&cell.x) && (self.min.z..=self.max.z).contains(&cell.z)
    }
}

/// Cells inside the map are never negative, so plain division picks the tile.
fn tile_of(cell: Cell) -> Cell {
    Cell { x: cell.x / TILE_CELLS, z: cell.z / TILE_CELLS }
}

/// Snaps one axis.
fn snap(begin: f32, anchor: f32) -> f32 {
    let origin = anchor + ((begin - anchor) / MESH_UNIT_M).trunc() * MESH_UNIT_M;
    if origin > begin {
        origin - MESH_UNIT_M
    } else {
        origin
    }
}

/// The level's range over the mesh width, rounded down, at least 1.
fn load_range(table: &VisionTable, level: VisionLevel, mesh_width: u32) -> i32 {
    let range = table.get(level).range_m / mesh_width.max(1);
    i32::try_from(range).unwrap_or(i32::MAX).max(1)
}

/// Loads scenes and blocks on `vm`, groups on it and its forks.
///
/// A failure skips that part.
pub fn load_scene_scripts(
    vm: &mut Vm,
    scenes: &[SceneId],
    levels: &MemberLevels,
    table: &VisionTable,
    config: &GroupLoadConfig,
) -> SceneScripts {
    let replacements = vm.load_replacements().unwrap_or_default();
    let found: Vec<FoundScene> = scenes
        .iter()
        .filter_map(|scene| find_groups(vm, *scene))
        .collect();
    warn_missing_blocks(&found);
    let mut scripts = load_groups(vm, &found).into_iter();
    let scenes: Vec<_> = found
        .into_iter()
        .map(|found| {
            let groups: Vec<_> = found
                .listed
                .iter()
                .zip(scripts.by_ref())
                .filter_map(|(entry, script)| Some((entry.clone(), script?)))
                .collect();
            (found, groups)
        })
        .collect();
    let mut idle = vec![(); worker_count(scenes.len())];
    let built = run_parallel(&mut idle, &scenes, |(), (found, groups)| {
        let load_mesh = GroupLoadMesh::build(&found.scene, groups, levels, table, config);
        let oneoff_gathers = OneoffGatherPoints::build(&load_mesh, groups);
        let edges = replacement_edges(&replacements, &found.entries);

        (
            load_mesh,
            GatherPoints::build(groups),
            oneoff_gathers,
            sought::build(levels, groups),
            edges,
            death_zone_listeners(groups),
        )
    });

    let mut loaded = HashMap::new();
    for ((found, _), built) in scenes.into_iter().zip(built) {
        let (load_mesh, gathers, oneoff_gathers, sought, replaces, death_zone_listeners) = built;
        let scene_groups = SceneGroups {
            scene: found.scene,
            entries: found.entries,
            load_mesh,
            gathers,
            oneoff_gathers,
            sought,
            replaces,
            vision_mutex: found.vision_mutex,
            death_zone_listeners,
            missing_blocks: found.missing_blocks,
        };
        loaded.insert(found.id, Arc::new(scene_groups));
    }

    SceneScripts(Arc::new(loaded))
}

struct FoundScene {
    id: SceneId,
    scene: SceneScript,
    entries: HashMap<GroupId, (BlockId, BlockGroupEntry)>,
    /// Every block's entries in block order, an id listed twice kept twice.
    listed: Vec<BlockGroupEntry>,
    vision_mutex: VisionTypeMutex,
    missing_blocks: Vec<BlockId>,
}

fn find_groups(vm: &mut Vm, id: SceneId) -> Option<FoundScene> {
    let scene = vm.load_scene(id).ok()?;
    let mut entries = HashMap::new();
    let mut listed = Vec::new();
    let mut missing_blocks = Vec::new();
    for block in &scene.blocks {
        let block_script = match vm.load_block(id, *block) {
            Ok(block_script) => block_script,
            Err(LuaError::NotFound { .. }) => {
                debug!("scene {id} lists block {block}, which has no script in the pack");
                missing_blocks.push(*block);
                continue;
            }
            Err(_) => continue,
        };

        for entry in block_script.groups {
            listed.push(entry.clone());
            entries.insert(entry.id, (*block, entry));
        }
    }

    let vision_mutex = vm.load_vision_type_mutex(id).unwrap_or_default();

    Some(FoundScene {
        id,
        scene,
        entries,
        listed,
        vision_mutex,
        missing_blocks,
    })
}

/// One summary line per boot.
///
/// The per-block lines are debug.
fn warn_missing_blocks(found: &[FoundScene]) {
    let mut scenes: Vec<SceneId> = found
        .iter()
        .filter(|scene| !scene.missing_blocks.is_empty())
        .map(|scene| scene.id)
        .collect();
    if scenes.is_empty() {
        return;
    }

    scenes.sort_unstable();
    let blocks: usize = found.iter().map(|scene| scene.missing_blocks.len()).sum();
    let shown: Vec<String> = scenes
        .iter()
        .take(MISSING_BLOCK_SCENES_SHOWN)
        .map(ToString::to_string)
        .collect();
    warn!(
        "{blocks} listed block scripts of {} scenes are not in the pack, so their groups never \
         load; first scenes: {}",
        scenes.len(),
        shown.join(", ")
    );
}

/// Every listed group of every scene, in listing order.
///
/// A fork that fails only costs a thread.
fn load_groups(vm: &mut Vm, found: &[FoundScene]) -> Vec<Option<Arc<GroupScript>>> {
    let jobs: Vec<(SceneId, GroupId)> = found
        .iter()
        .flat_map(|scene| scene.listed.iter().map(|entry| (scene.id, entry.id)))
        .collect();
    let mut forks = Vec::new();
    for _ in 1..worker_count(jobs.len()) {
        match vm.fork() {
            Ok(fork) => forks.push(fork),
            Err(error) => {
                warn!(
                    "startup group loads run on {} threads: {error}",
                    forks.len() + 1
                );
                break;
            }
        }
    }

    let mut vms: Vec<&mut Vm> = iter::once(vm).chain(forks.iter_mut()).collect();

    run_parallel(&mut vms, &jobs, |vm, &(scene, group)| {
        let script = vm.load_group(scene, group).ok();
        vm.unload(&ChunkKey::Group(group));

        script
    })
}

fn worker_count(jobs: usize) -> usize {
    thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .min(jobs)
        .max(1)
}

/// Runs `work` on every job, the first worker on this thread.
///
/// Results keep the jobs' order.
fn run_parallel<W: Send, J: Sync, R: Send>(
    workers: &mut [W],
    jobs: &[J],
    work: impl Fn(&mut W, &J) -> R + Sync,
) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let drain = |worker: &mut W| {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(job) = jobs.get(index) else {
                return done;
            };
            done.push((index, work(worker, job)));
        }
    };

    let drain = &drain;
    let mut results: Vec<Option<R>> = iter::repeat_with(|| None).take(jobs.len()).collect();
    let (first, rest) = workers.split_first_mut().expect("at least one worker");
    thread::scope(|scope| {
        let mut handles = Vec::new();
        for worker in rest {
            match thread::Builder::new().spawn_scoped(scope, move || drain(worker)) {
                Ok(handle) => handles.push(handle),
                Err(error) => {
                    warn!(
                        "startup work runs on {} threads: {error}",
                        handles.len() + 1
                    );
                    break;
                }
            }
        }

        let here = drain(first);
        let joined = handles.into_iter().map(|handle| {
            handle
                .join()
                .unwrap_or_else(|panic| panic::resume_unwind(panic))
        });

        for (index, result) in iter::once(here).chain(joined).flatten() {
            results[index] = Some(result);
        }
    });

    results
        .into_iter()
        .map(|result| result.expect("every job ran on one worker"))
        .collect()
}

type Edges = HashMap<GroupId, Vec<GroupId>>;

/// Edges between this scene's groups.
///
/// An edge closing a cycle is logged and dropped.
fn replacement_edges(
    replacements: &[(GroupId, Vec<GroupId>)],
    entries: &HashMap<GroupId, (BlockId, BlockGroupEntry)>,
) -> Edges {
    let mut replaces: Edges = HashMap::new();
    let mut sorted: Vec<&(GroupId, Vec<GroupId>)> = replacements
        .iter()
        .filter(|(new, _)| entries.contains_key(new))
        .collect();
    sorted.sort_by_key(|(new, _)| *new);
    for (new, olds) in sorted {
        for old in olds.iter().filter(|old| entries.contains_key(old)) {
            if reaches(&replaces, *old, *new) {
                warn!("groups {new} and {old} replace each other, both load");
                continue;
            }
            replaces.entry(*new).or_default().push(*old);
        }
    }

    replaces
}

fn death_zone_listeners(groups: &[(BlockGroupEntry, Arc<GroupScript>)]) -> Vec<GroupId> {
    let listens = |script: &GroupScript| {
        script.triggers.iter().any(|trigger| {
            EventType::from_code(trigger.event) == Some(EventType::DeathZoneStatusChange)
        })
    };
    let mut listeners: Vec<GroupId> = groups
        .iter()
        .filter(|(_, script)| listens(script))
        .map(|(entry, _)| entry.id)
        .collect();

    listeners.sort_unstable();
    listeners.dedup();

    listeners
}

fn reaches(edges: &Edges, from: GroupId, to: GroupId) -> bool {
    let mut seen = BTreeSet::new();
    let mut stack = vec![from];
    while let Some(at) = stack.pop() {
        if at == to {
            return true;
        }
        if seen.insert(at) {
            stack.extend(edges.get(&at).into_iter().flatten().copied());
        }
    }

    false
}

/// The first row naming an unknown level logs once per process.
fn resolve(level: RowLevel, config: &GroupLoadConfig) -> VisionLevel {
    static WARNED: AtomicBool = AtomicBool::new(false);
    match level {
        RowLevel::Level(level) => level,
        RowLevel::Unknown => {
            if !WARNED.swap(true, Ordering::Relaxed) {
                warn!(
                    "a member row names an unknown vision level, loading those members as {:?}",
                    config.half_remote_level
                );
            }

            config.half_remote_level
        }
    }
}

fn plane(pos: Vec3) -> Vec2 {
    Vec2::new(pos.x, pos.z)
}

/// Half the region's extent on the plane, and its center there.
fn region_bounds(region: &RegionScript) -> Option<(Vec2, Vec2)> {
    let half = match RegionShape::from_code(region.shape)? {
        RegionShape::None => return None,
        RegionShape::Sphere | RegionShape::Cylinder => {
            let radius = region.radius.unwrap_or_default();
            Vec2::new(radius, radius)
        }
        RegionShape::Cubic => {
            let size = region.size.unwrap_or_default();
            Vec2::new(size.x / 2.0, size.z / 2.0)
        }
        RegionShape::Polygon => {
            let (min, max) = bounding_box(&region.point_array)?;
            let center = Vec2::new((min.x + max.x) / 2.0, (min.y + max.y) / 2.0);

            return Some((
                center,
                Vec2::new((max.x - min.x) / 2.0, (max.y - min.y) / 2.0),
            ));
        }
    };

    Some((plane(region.pos), half))
}

fn bounding_box(points: &[Vec2]) -> Option<(Vec2, Vec2)> {
    let first = *points.first()?;
    let mut min = first;
    let mut max = first;
    for point in points {
        min = Vec2::new(min.x.min(point.x), min.y.min(point.y));
        max = Vec2::new(max.x.max(point.x), max.y.max(point.y));
    }

    Some((min, max))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use open_shen_lua::{GadgetScript, NpcScript, SandboxSpec, ScriptCache, VmLimits};
    use open_shen_types::ConfigId;
    use open_shen_world_scene::aoi::VisionSpec;

    use super::*;
    use crate::consts::SANDBOX_TABLES;

    pub(crate) fn table() -> VisionTable {
        let spec = |grid_width_m, range_m| VisionSpec { grid_width_m, range_m };
        VisionTable::from_rows(&[
            (VisionLevel::Normal, spec(100, 250)),
            (VisionLevel::LittleRemote, spec(250, 500)),
            (VisionLevel::Remote, spec(500, 1000)),
            (VisionLevel::Super, spec(1000, 4000)),
            (VisionLevel::Nearby, spec(20, 40)),
            (VisionLevel::SuperNearby, spec(10, 20)),
        ])
        .unwrap()
    }

    fn config() -> GroupLoadConfig {
        GroupLoadConfig {
            unload_delay: Duration::from_secs(10),
            max_unloads_per_pass: 50,
            pass_every: Duration::from_secs(1),
            half_remote_level: VisionLevel::Normal,
            unlisted_npc_born: false,
        }
    }

    pub(crate) fn scene(begin: Vec2, size: Vec2, anchor: Vec2) -> SceneScript {
        SceneScript {
            scene: SceneId(3),
            begin_pos: begin,
            size,
            born_pos: Vec3::ZERO,
            born_rot: Vec3::ZERO,
            born_points: Vec::new(),
            die_y: 0.0,
            vision_anchor: anchor,
            blocks: Vec::new(),
            block_rects: Vec::new(),
        }
    }

    pub(crate) fn entry(id: u32, pos: Vec3) -> BlockGroupEntry {
        BlockGroupEntry {
            id: GroupId(id),
            pos,
            area: None,
            refresh_id: None,
            dynamic_load: false,
            replaceable: None,
            business_type: None,
            vision_type: None,
            load_strategy: None,
            life_cycle: Vec::new(),
            weathers: Vec::new(),
            activity_id: None,
            force_unload_nodelay: false,
            unload_when_disconnect: false,
            is_ignore_world_level_revise: false,
            is_load_by_vision_type: false,
            register_events: Vec::new(),
            chain_condition: None,
            force_clean_sub_entity: false,
            group_tags: Vec::new(),
        }
    }

    pub(crate) fn empty_group(id: u32) -> GroupScript {
        GroupScript {
            id: GroupId(id),
            monsters: Vec::new(),
            npcs: Vec::new(),
            gadgets: Vec::new(),
            regions: Vec::new(),
            points: Vec::new(),
            triggers: Vec::new(),
            variables: Vec::new(),
            suites: Vec::new(),
            suite_disk: Default::default(),
            init_config: Default::default(),
            garbage_gadgets: Vec::new(),
            monster_pools: Vec::new(),
            pos_follow: Default::default(),
        }
    }

    /// Parsed, not built: a struct literal breaks whenever the Lua crate adds a field.
    fn parse_group(source: &str) -> GroupScript {
        let path = "Scene/3/scene3_group1.lua".to_owned();
        let cache = ScriptCache::preload([(path, source.as_bytes().to_vec())]);
        let sandbox = SandboxSpec { constants: SANDBOX_TABLES.to_vec() };
        let mut vm = Vm::new(cache, &sandbox, VmLimits::default()).unwrap();

        (*vm.load_group(SceneId(3), GroupId(1)).unwrap()).clone()
    }

    pub(crate) fn gadget(config: u32, gadget: u32, pos: Vec3) -> GadgetScript {
        GadgetScript {
            config_id: ConfigId(config),
            gadget_id: GadgetId(gadget),
            pos,
            rot: Vec3::ZERO,
            level: 1,
            state: None,
            area_id: None,
            room: 0,
            drop_tag: None,
            drop_id: None,
            chest_drop_id: None,
            drop_count: None,
            boss_chest: None,
            is_blossom_chest: false,
            route_id: None,
            start_route: true,
            flow_platform: None,
            point_type: None,
            interact_id: None,
            owner: None,
            explore: None,
            is_oneoff: false,
            persistent: false,
            showcutscene: false,
            autopick: false,
            is_use_point_array: false,
            mark_flag: None,
            draft_id: None,
            offering_id: 0,
            vision_level: None,
            is_enable_interact: true,
            talk_state: 0,
            worktop_config: None,
            arguments: Vec::new(),
            is_guest_can_operate: false,
            fishing_id: None,
            fishing_areas: Vec::new(),
            guest_ban_drop: 0,
            crucible_config: None,
            server_global_values: BTreeMap::new(),
        }
    }

    fn npc(config: u32, pos: Vec3) -> NpcScript {
        NpcScript {
            config_id: ConfigId(config),
            npc_id: open_shen_types::NpcId(1),
            pos,
            rot: Vec3::ZERO,
            area_id: None,
            room: 0,
        }
    }

    fn origin_scene() -> SceneScript {
        scene(
            Vec2::new(0.0, 0.0),
            Vec2::new(2000.0, 2000.0),
            Vec2::new(0.0, 0.0),
        )
    }

    fn mesh(groups: Vec<(BlockGroupEntry, GroupScript)>, levels: &MemberLevels) -> GroupLoadMesh {
        let groups: Vec<_> = groups
            .into_iter()
            .map(|(entry, script)| (entry, Arc::new(script)))
            .collect();
        GroupLoadMesh::build(&origin_scene(), &groups, levels, &table(), &config())
    }

    /// The Normal mesh cells holding `group`, read back through `groups_at`.
    fn cells_of(mesh: &GroupLoadMesh, group: u32) -> BTreeSet<(i32, i32)> {
        let width = mesh.widths[0] as f32;
        let (columns, rows) = mesh.grid(0);
        let mut cells = BTreeSet::new();
        for x in 0..columns {
            for z in 0..rows {
                let centre = Vec2::new(
                    mesh.origin.x + (x as f32 + 0.5) * width,
                    mesh.origin.y + (z as f32 + 0.5) * width,
                );
                let ids = mesh.groups_at(centre);
                let held = ids.iter().filter(|id| **id == GroupId(group)).count();
                assert!(held <= 1, "group {group} listed {held} times at ({x}, {z})");
                if held == 1 {
                    cells.insert((x, z));
                }
            }
        }

        cells
    }

    fn square(x: i32, z: i32, radius: i32) -> BTreeSet<(i32, i32)> {
        let mut cells = BTreeSet::new();
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if (0..20).contains(&(x + dx)) && (0..20).contains(&(z + dz)) {
                    cells.insert((x + dx, z + dz));
                }
            }
        }

        cells
    }

    #[test]
    fn run_parallel_runs_each_job_once_and_keeps_their_order() {
        let jobs: Vec<u32> = (0..200).collect();
        let mut workers = vec![0usize; 4];
        let results = run_parallel(&mut workers, &jobs, |count, job| {
            *count += 1;
            job * 2
        });

        assert_eq!(results, jobs.iter().map(|job| job * 2).collect::<Vec<_>>());
        assert_eq!(workers.iter().sum::<usize>(), jobs.len());
    }

    #[test]
    fn the_mesh_origin_snaps_to_the_vision_anchor_in_1000_m_steps() {
        let scene = scene(
            Vec2::new(-4300.0, 2700.0),
            Vec2::new(8000.0, 6000.0),
            Vec2::new(250.0, -50.0),
        );
        let mesh = GroupLoadMesh::build(&scene, &[], &MemberLevels::default(), &table(), &config());
        assert_eq!(mesh.origin, Vec2::new(-4750.0, 1950.0));
        assert_eq!(mesh.size, Vec2::new(8450.0, 6750.0));
    }

    #[test]
    fn a_coordinate_truncates_toward_zero() {
        let scene = scene(
            Vec2::new(0.0, 0.0),
            Vec2::new(500.0, 500.0),
            Vec2::new(0.0, 0.0),
        );
        let mesh = GroupLoadMesh::build(&scene, &[], &MemberLevels::default(), &table(), &config());
        assert_eq!(
            mesh.coordinate(0, Vec2::new(250.0, 99.0)),
            Cell { x: 2, z: 0 }
        );
        assert_eq!(
            mesh.coordinate(0, Vec2::new(-50.0, -150.0)),
            Cell { x: 0, z: -1 }
        );
        assert_eq!(
            mesh.coordinate(1, Vec2::new(260.0, 0.0)),
            Cell { x: 1, z: 0 }
        );
    }

    #[test]
    fn the_normal_cell_of_a_position_is_its_mesh_square_and_none_off_the_map() {
        let mesh = mesh(Vec::new(), &MemberLevels::default());
        let cell = MeshCell {
            low: Vec2::new(100.0, 200.0),
            high: Vec2::new(200.0, 300.0),
        };
        assert_eq!(mesh.normal_cell(Vec2::new(150.0, 250.0)), Some(cell));
        assert_eq!(mesh.normal_cell(Vec2::new(2050.0, 10.0)), None);
    }

    #[test]
    fn load_range_rounds_down_and_is_never_below_one() {
        let table = table();
        assert_eq!(load_range(&table, VisionLevel::Normal, 100), 2);
        assert_eq!(load_range(&table, VisionLevel::Super, 100), 40);
        assert_eq!(load_range(&table, VisionLevel::Nearby, 100), 1);
        assert_eq!(load_range(&table, VisionLevel::HalfRemote, 100), 4);
    }

    #[test]
    fn a_monster_fills_its_load_range_plus_one_cells() {
        let script = parse_group(
            "monsters = { { config_id = 1, monster_id = 7, level = 1,
                pos = { x = 1050, y = 0, z = 1050 } } }",
        );
        let mut levels = MemberLevels::default();
        levels
            .monsters
            .insert(MonsterId(7), RowLevel::Level(VisionLevel::Normal));
        let mesh = mesh(
            vec![(entry(1, Vec3::new(150.0, 0.0, 150.0)), script)],
            &levels,
        );
        let mut expected = square(1, 1, 1);
        expected.extend(square(10, 10, 3));
        assert_eq!(cells_of(&mesh, 1), expected);
    }

    #[test]
    fn a_script_vision_level_on_a_monster_wins_over_its_row() {
        let script = parse_group(
            "monsters = { { config_id = 1, monster_id = 7, level = 1,
                pos = { x = 1050, y = 0, z = 1050 }, vision_level = 1 } }",
        );
        let mut levels = MemberLevels::default();
        levels
            .monsters
            .insert(MonsterId(7), RowLevel::Level(VisionLevel::Normal));
        let mesh = mesh(
            vec![(entry(1, Vec3::new(150.0, 0.0, 150.0)), script)],
            &levels,
        );
        let mut expected = square(1, 1, 1);
        expected.extend(square(10, 10, 6));
        assert_eq!(cells_of(&mesh, 1), expected);
    }

    #[test]
    fn a_region_fills_its_bounding_cells_plus_one() {
        let script = parse_group(
            "regions = { { config_id = 1, shape = RegionShape.CUBIC,
                pos = { x = 1000, y = 0, z = 1000 }, size = { x = 398, y = 10, z = 10 } } }",
        );
        let mesh = mesh(
            vec![(entry(1, Vec3::new(150.0, 0.0, 150.0)), script)],
            &levels_none(),
        );
        let mut expected = square(1, 1, 1);
        for x in 7..=13 {
            for z in 8..=11 {
                expected.insert((x, z));
            }
        }

        assert_eq!(cells_of(&mesh, 1), expected);
    }

    fn levels_none() -> MemberLevels {
        MemberLevels::default()
    }

    #[test]
    fn a_missing_monster_row_ends_the_fill() {
        let mut script = parse_group(
            "monsters = { { config_id = 1, monster_id = 404, level = 1,
                pos = { x = 1050, y = 0, z = 1050 } } }",
        );
        script.npcs.push(npc(2, Vec3::new(1550.0, 0.0, 1550.0)));
        let mesh = mesh(
            vec![(entry(1, Vec3::new(150.0, 0.0, 150.0)), script)],
            &levels_none(),
        );
        assert_eq!(cells_of(&mesh, 1), square(1, 1, 1));
    }

    #[test]
    fn overlapping_members_list_their_group_once_per_cell() {
        let mut script = empty_group(1);
        for config in [1, 2] {
            script
                .gadgets
                .push(gadget(config, 70, Vec3::new(160.0, 0.0, 160.0)));
        }

        let mut levels = MemberLevels::default();
        levels
            .gadgets
            .insert(GadgetId(70), RowLevel::Level(VisionLevel::Normal));
        let mesh = mesh(
            vec![(entry(1, Vec3::new(150.0, 0.0, 150.0)), script)],
            &levels,
        );
        assert_eq!(cells_of(&mesh, 1), square(1, 1, 3));
        assert_eq!(mesh.groups_at(Vec2::new(160.0, 160.0)), [GroupId(1)]);
    }

    #[test]
    fn cells_outside_the_map_are_skipped() {
        let mesh = mesh(
            vec![(entry(1, Vec3::new(10.0, 0.0, 1990.0)), empty_group(1))],
            &levels_none(),
        );
        assert_eq!(
            cells_of(&mesh, 1),
            BTreeSet::from([(0, 18), (0, 19), (1, 18), (1, 19)])
        );
        assert!(mesh.groups_at(Vec2::new(2500.0, 5.0)).is_empty());
    }

    #[test]
    fn groups_at_lists_every_group_covering_the_cell() {
        let built = mesh(
            vec![
                (entry(1, Vec3::new(150.0, 0.0, 150.0)), empty_group(1)),
                (entry(9, Vec3::new(250.0, 0.0, 250.0)), empty_group(9)),
            ],
            &levels_none(),
        );
        assert_eq!(
            built.groups_at(Vec2::new(220.0, 220.0)),
            [GroupId(1), GroupId(9)]
        );
        assert_eq!(built.groups_at(Vec2::new(50.0, 50.0)), [GroupId(1)]);
        assert!(built.groups_at(Vec2::new(1500.0, 1500.0)).is_empty());
    }

    #[test]
    fn a_group_spanning_several_tiles_is_found_in_each_of_them() {
        let script = parse_group(
            "monsters = { { config_id = 1, monster_id = 7, level = 1,
                pos = { x = 1650, y = 0, z = 1650 }, vision_level = 1 } }",
        );
        let mut levels = MemberLevels::default();
        levels
            .monsters
            .insert(MonsterId(7), RowLevel::Level(VisionLevel::Normal));
        let mesh = mesh(
            vec![(entry(1, Vec3::new(150.0, 0.0, 150.0)), script)],
            &levels,
        );
        let mut expected = square(1, 1, 1);
        expected.extend(square(16, 16, 6));
        assert_eq!(cells_of(&mesh, 1), expected);
        assert!(mesh.tiles.len() > 1);
    }

    #[test]
    fn a_rect_ending_on_a_tile_edge_stays_out_of_the_next_tile() {
        let mesh = mesh(
            vec![
                (entry(1, Vec3::new(1450.0, 0.0, 1450.0)), empty_group(1)),
                (entry(2, Vec3::new(1550.0, 0.0, 1550.0)), empty_group(2)),
            ],
            &levels_none(),
        );
        assert_eq!(
            mesh.groups_at(Vec2::new(1550.0, 1550.0)),
            [GroupId(1), GroupId(2)]
        );
        assert_eq!(mesh.groups_at(Vec2::new(1650.0, 1650.0)), [GroupId(2)]);
    }

    #[test]
    fn only_normal_and_little_remote_cells_count_as_a_coordinate_change() {
        let mesh = mesh(Vec::new(), &levels_none());
        assert!(!mesh.coordinate_changed(Vec2::new(10.0, 10.0), Vec2::new(90.0, 90.0)));
        assert!(mesh.coordinate_changed(Vec2::new(10.0, 10.0), Vec2::new(110.0, 10.0)));
        assert!(mesh.coordinate_changed(Vec2::new(10.0, 10.0), Vec2::new(10.0, 260.0)));
    }

    #[test]
    fn a_gadget_of_an_unknown_level_fills_with_the_configured_level() {
        let mut script = empty_group(1);
        script
            .gadgets
            .push(gadget(1, 70, Vec3::new(1050.0, 0.0, 1050.0)));
        let mut levels = MemberLevels::default();
        levels.gadgets.insert(GadgetId(70), RowLevel::Unknown);
        let groups = vec![(entry(1, Vec3::new(150.0, 0.0, 150.0)), Arc::new(script))];
        let remote = GroupLoadConfig { half_remote_level: VisionLevel::Remote, ..config() };
        let mesh = GroupLoadMesh::build(&origin_scene(), &groups, &levels, &table(), &remote);
        let mut expected = square(1, 1, 1);
        expected.extend(square(10, 10, 11));
        assert_eq!(cells_of(&mesh, 1), expected);
    }

    #[test]
    fn death_zone_listeners_are_the_groups_with_a_zone_switch_trigger() {
        let listener = Arc::new(parse_group(
            r#"triggers = { { config_id = 1, name = "zone", source = "", action = "",
                event = EventType.EVENT_DEATH_ZONE_STATUS_CHANGE } }"#,
        ));
        let other = Arc::new(parse_group(
            r#"triggers = { { config_id = 1, name = "load", source = "", action = "",
                event = EventType.EVENT_GROUP_LOAD } }"#,
        ));
        let groups = vec![
            (entry(9, Vec3::ZERO), Arc::clone(&listener)),
            (entry(2, Vec3::ZERO), other),
            (entry(4, Vec3::ZERO), Arc::clone(&listener)),
            (entry(9, Vec3::ZERO), listener),
        ];

        assert_eq!(death_zone_listeners(&groups), [GroupId(4), GroupId(9)]);
    }

    #[test]
    fn a_listed_block_the_pack_lacks_is_missing_and_the_others_still_load() {
        let scene = r#"
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 2000.0, z = 2000.0 },
    born_pos = { x = 0.0, y = 0.0, z = 0.0 },
    born_rot = { x = 0.0, y = 0.0, z = 0.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 3001, 3002, 3003 }
block_rects = {
    { min = { x = 0.0, z = 0.0 }, max = { x = 1000.0, z = 1000.0 } },
    { min = { x = 1000.0, z = 0.0 }, max = { x = 2000.0, z = 1000.0 } },
    { min = { x = 0.0, z = 1000.0 }, max = { x = 1000.0, z = 2000.0 } }
}
"#;
        let files = [
            ("Scene/3/scene3.lua", scene),
            (
                "Scene/3/scene3_block3001.lua",
                "groups = { { id = 133001001, pos = { x = 150, y = 0, z = 150 } } }",
            ),
            ("Scene/3/scene3_block3003.lua", "groups = {"),
            ("Scene/3/scene3_group133001001.lua", ""),
        ];
        let sources = files
            .iter()
            .map(|(path, source)| (path.to_string(), source.as_bytes().to_vec()));
        let sandbox = SandboxSpec { constants: SANDBOX_TABLES.to_vec() };
        let mut vm = Vm::new(ScriptCache::preload(sources), &sandbox, VmLimits::default()).unwrap();

        let scripts =
            load_scene_scripts(&mut vm, &[SceneId(3)], &levels_none(), &table(), &config());

        let groups = &scripts.0[&SceneId(3)];
        assert_eq!(groups.missing_blocks, [BlockId(3002)]);
        assert!(groups.entries.contains_key(&GroupId(133001001)));
    }
}
