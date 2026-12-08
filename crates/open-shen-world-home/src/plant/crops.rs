//! The gadgets sown sub fields show in the live scenes, their growth timer and harvest.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{GadgetBornType, VisionType};
use open_shen_resources::HomePlantRow;
use open_shen_types::{GadgetId, ItemId, SceneId, Vec3};
use open_shen_world_gadget::gather::Gathered;
use open_shen_world_gadget::{GadgetSpawn, Interactable, child_pose, leave_dead_as, spawn_gadget};
use open_shen_world_scene::entity::VisionContext;
use tracing::{debug, warn};

use crate::arrangement::Pose;
use crate::events::HomePlantGathered;
use crate::handlers::notify_field;
use crate::module::{HomeModules, current_module};
use crate::plant::{HomeFields, SubField, SubFieldStatus, next_change, status};
use crate::root::home_root;
use crate::scenes::live_scene;

const MISS: VisionContext = VisionContext { kind: VisionType::MISS, param: 0 };
const DIE: VisionContext = VisionContext { kind: VisionType::DIE, param: 0 };

/// A sub field: its field's module, scene and guid, then its index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SubKey {
    pub field: (u32, SceneId, u32),
    pub index: u32,
}

/// What a crop gadget stands for.
///
/// `point` is the gather point a harvest takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CropSpot {
    sub: SubKey,
    /// None for a sprout or a tree's base.
    point: Option<u32>,
}

/// On the root, not saved: the crop gadgets alive and the status each sub field shows.
#[derive(Component, Debug, Default)]
pub struct HomeCrops {
    spots: BTreeMap<Entity, CropSpot>,
    shown: BTreeMap<SubKey, SubFieldStatus>,
    timer: Option<TimerId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    /// Every sub field anew, a removed field's crops gone.
    All,
    /// Only the sub fields whose status moved since their gadgets spawned.
    Changed,
}

/// Returns the guids of the fields that changed.
pub fn refresh_crops(world: &mut World, scene_id: SceneId, refresh: Refresh) -> BTreeSet<u32> {
    let mut changed = BTreeSet::new();
    let (Some(scene), Some(root)) = (live_scene(world, scene_id), home_root(world)) else {
        return changed;
    };

    let Some(module_id) = world
        .get::<HomeModules>(root)
        .and_then(|modules| modules.current)
    else {
        return changed;
    };

    let was = shown_in_scene(world, root, module_id, scene_id);
    if refresh == Refresh::All {
        forget_dead(world, root);
        for key in was.keys() {
            clear_sub_with(world, *key, MISS);
        }
    }

    let data = world.resource::<GameData>().0.clone();
    let now = world.resource::<WallClock>().now();
    let subs = subs_in_scene(world, root, module_id, scene_id);

    for (key, sub) in subs {
        let row = sub.seed.and_then(|seed| data.home().plants.get(seed));
        let now_status = row.map_or(SubFieldStatus::None, |row| status(&sub, row, now));
        let was = was.get(&key).copied().unwrap_or(SubFieldStatus::None);
        if was != now_status {
            changed.insert(key.field.2);
        } else if refresh == Refresh::Changed {
            continue;
        }

        clear_sub_with(world, key, MISS);

        if let Some(row) = row {
            spawn_crop(world, scene, key, &sub, row, now_status);
        }
    }

    changed
}

/// The status each crop of the scene was last shown in.
fn shown_in_scene(
    world: &World,
    root: Entity,
    module_id: u32,
    scene_id: SceneId,
) -> BTreeMap<SubKey, SubFieldStatus> {
    let in_scene = |key: &SubKey| (key.field.0, key.field.1) == (module_id, scene_id);

    world
        .get::<HomeCrops>(root)
        .map(|crops| {
            let shown = crops.shown.iter().filter(|(key, _)| in_scene(key));
            shown.map(|(key, status)| (*key, *status)).collect()
        })
        .unwrap_or_default()
}

/// Every sub field of the scene's fields, each with its key.
fn subs_in_scene(
    world: &World,
    root: Entity,
    module_id: u32,
    scene_id: SceneId,
) -> Vec<(SubKey, SubField)> {
    world
        .get::<HomeFields>(root)
        .map(|fields| {
            fields
                .0
                .iter()
                .filter(|((module, scene, _), _)| (*module, *scene) == (module_id, scene_id))
                .flat_map(|(key, field)| {
                    (0..)
                        .zip(&field.subs)
                        .map(move |(index, sub)| (SubKey { field: *key, index }, sub.clone()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Refreshes the plants in both live scenes, then times the next change.
pub(crate) fn show_changes(world: &mut World) -> BTreeSet<u32> {
    let mut changed = BTreeSet::new();
    if let Some(module) = current_module(world) {
        for scene_id in module.live_scenes() {
            changed.extend(refresh_crops(world, scene_id, Refresh::Changed));
        }
    }

    reschedule(world);

    changed
}

/// One wall timer at the earliest status change among the live scenes' sown sub fields.
pub(crate) fn reschedule(world: &mut World) {
    let Some(root) = home_root(world) else {
        return;
    };

    if let Some(timer) = world
        .get_mut::<HomeCrops>(root)
        .and_then(|mut crops| crops.timer.take())
    {
        cancel(world, timer);
    }

    let Some(module) = current_module(world) else {
        return;
    };

    let live: Vec<SceneId> = module
        .live_scenes()
        .into_iter()
        .filter(|scene_id| live_scene(world, *scene_id).is_some())
        .collect();
    let Some(delay) = earliest_change(world, root, &live) else {
        return;
    };

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat: Repeat::Once,
        owner: root,
        callback: on_timer,
        payload: 0,
    };

    match schedule(world, spec) {
        Ok(timer) => {
            if let Some(mut crops) = world.get_mut::<HomeCrops>(root) {
                crops.timer = Some(timer);
            }
        }
        Err(error) => warn!("home crop timer not scheduled: {error}"),
    }
}

/// The delay to the earliest status change among the sown sub fields of the live scenes.
fn earliest_change(world: &World, root: Entity, live: &[SceneId]) -> Option<Duration> {
    let data = world.resource::<GameData>().0.clone();
    let now = world.resource::<WallClock>().now();
    let module_id = world
        .get::<HomeModules>(root)
        .and_then(|modules| modules.current);
    let fields = world.get::<HomeFields>(root)?;

    fields
        .0
        .iter()
        .filter(|((module, scene, _), _)| Some(*module) == module_id && live.contains(scene))
        .flat_map(|(_, field)| &field.subs)
        .filter_map(|sub| {
            let row = data.home().plants.get(sub.seed?)?;
            next_change(sub, row, now)
        })
        .min()
}

/// Every sown sub field keeps the growth it had and the home is told its new end times.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let Some(root) = home_root(world) else {
        return;
    };

    let Some(mut fields) = world.get_mut::<HomeFields>(root) else {
        return;
    };

    let mut moved = BTreeSet::new();
    for (&(_, _, guid), field) in &mut fields.0 {
        let sown = field
            .subs
            .iter_mut()
            .filter_map(|sub| sub.planted_at.as_mut());
        for planted_at in sown {
            *planted_at = planted_at.saturating_sub(rewound.back);
            moved.insert(guid);
        }
    }

    reschedule(world);

    for field in crate::plant::field_list(world) {
        if moved.contains(&field.field_guid) {
            notify_field(world, field.field_guid);
        }
    }
}

fn on_timer(world: &mut World, _: Fired) {
    if let Some(mut crops) = home_root(world).and_then(|root| world.get_mut::<HomeCrops>(root)) {
        crops.timer = None;
    }
    for guid in show_changes(world) {
        notify_field(world, guid);
    }
}

/// Drops the spots of gadgets gone with a scene the home left.
fn forget_dead(world: &mut World, root: Entity) {
    let Some(crops) = world.get::<HomeCrops>(root) else {
        return;
    };

    let dead: Vec<Entity> = crops
        .spots
        .keys()
        .copied()
        .filter(|entity| world.get_entity(*entity).is_err())
        .collect();

    let mut crops = world.get_mut::<HomeCrops>(root).expect("read above");

    for entity in dead {
        crops.spots.remove(&entity);
    }
}

/// Despawns the sub field's crop gadgets and forgets what it showed.
pub(crate) fn clear_sub(world: &mut World, sub: SubKey) {
    clear_sub_with(world, sub, MISS);
}

/// In spawn order, each gadget dies and then leaves.
fn clear_sub_with(world: &mut World, sub: SubKey, vision: VisionContext) {
    let Some(mut crops) = home_root(world).and_then(|root| world.get_mut::<HomeCrops>(root)) else {
        return;
    };

    crops.shown.remove(&sub);
    let mut gone: Vec<(Option<u32>, Entity)> = crops
        .spots
        .iter()
        .filter(|(_, spot)| spot.sub == sub)
        .map(|(entity, spot)| (spot.point, *entity))
        .collect();
    gone.sort();
    crops.spots.retain(|_, spot| spot.sub != sub);

    for (_, gadget) in gone {
        leave_dead_as(world, gadget, vision);
    }
}

/// Nothing for a seed, the sprout, or the crop by its points.
fn spawn_crop(
    world: &mut World,
    scene: Entity,
    key: SubKey,
    sub: &SubField,
    row: &HomePlantRow,
    status: SubFieldStatus,
) {
    let Some(pose) = sub_pose(world, key) else {
        return;
    };

    let gadgets = crop_gadgets(world, sub, row, status, pose);
    let root = home_root(world).expect("refresh_crops found the root");
    for crop in gadgets {
        let spawn = GadgetSpawn {
            entity: None,
            scene,
            gadget_id: crop.gadget_id,
            pos: crop.pos,
            rot: crop.rot,
            born: GadgetBornType::NONE,
            state: 0,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };
        match spawn_gadget(world, spawn) {
            Ok(entity) => {
                if let Some(mut crops) = world.get_mut::<HomeCrops>(root) {
                    crops
                        .spots
                        .insert(entity, CropSpot { sub: key, point: crop.point });
                }
            }
            Err(error) => debug!("home crop {} not spawned: {error}", crop.gadget_id),
        }
    }

    if let Some(mut crops) = world.get_mut::<HomeCrops>(root) {
        crops.shown.insert(key, status);
    }
}

/// A gadget a crop shows, with the gather point it stands for.
struct CropGadget {
    gadget_id: GadgetId,
    pos: Vec3,
    rot: Vec3,
    point: Option<u32>,
}

/// The gadgets a crop shows in `status`: the sprout, or the bundle's base and its points left.
fn crop_gadgets(
    world: &World,
    sub: &SubField,
    row: &HomePlantRow,
    status: SubFieldStatus,
    pose: Pose,
) -> Vec<CropGadget> {
    match status {
        SubFieldStatus::None | SubFieldStatus::Seed => Vec::new(),
        SubFieldStatus::Sprout => vec![CropGadget {
            gadget_id: row.sprout_gadget_id,
            pos: pose.pos,
            rot: pose.rot,
            point: None,
        }],
        SubFieldStatus::Gather => gather_gadgets(world, sub, row, pose),
    }
}

/// The base gadget and each point left of a ripe crop's bundle, or its lone gather gadget.
fn gather_gadgets(
    world: &World,
    sub: &SubField,
    row: &HomePlantRow,
    pose: Pose,
) -> Vec<CropGadget> {
    let data = world.resource::<GameData>().0.clone();
    let bundle = row
        .home_gathers
        .iter()
        .find(|gather| gather.home_gather_id == sub.home_gather_id)
        .and_then(|gather| data.gadget().gather_bundles.get(gather.bundle_id));
    let gadget_of = |point_type: u32| {
        data.gadget()
            .gathers
            .get(point_type)
            .map(|gather| gather.gadget_id)
    };

    let mut gadgets = Vec::new();
    match bundle {
        Some(bundle) => {
            gadgets.push(CropGadget {
                gadget_id: bundle.base_gadget_id,
                pos: pose.pos,
                rot: pose.rot,
                point: None,
            });
            for index in &sub.gathers_left {
                let Some(point) = bundle.points.get(*index as usize) else {
                    continue;
                };

                let Some(gadget_id) = gadget_of(point.point_type) else {
                    continue;
                };

                let (pos, rot) = child_pose(pose.pos, pose.rot, point.offset(), point.rot());
                gadgets.push(CropGadget { gadget_id, pos, rot, point: Some(*index) });
            }
        }
        None => {
            if let Some(gadget_id) = gadget_of(sub.home_gather_id) {
                gadgets.push(CropGadget {
                    gadget_id,
                    pos: pose.pos,
                    rot: pose.rot,
                    point: Some(0),
                });
            }
        }
    }

    gadgets
}

fn sub_pose(world: &World, key: SubKey) -> Option<Pose> {
    let (_, scene_id, guid) = key.field;
    let (_, placed) = current_module(world)?.scenes.get(&scene_id)?.field(guid)?;

    placed.sub_fields.get(key.index as usize).copied()
}

/// After the gather granted the item and took the gadget away.
pub(crate) fn on_gathered(world: &mut World, event: &Gathered) {
    let Some(root) = home_root(world) else {
        return;
    };

    let Some(spot) = world
        .get::<HomeCrops>(root)
        .and_then(|crops| crops.spots.get(&event.gadget).copied())
    else {
        return;
    };

    let Some(point) = spot.point else {
        return;
    };

    let Some((furniture_id, home_gather_id, emptied)) = take_point(world, root, spot.sub, point)
    else {
        return;
    };

    if emptied {
        clear_sub_with(world, spot.sub, DIE);
        reschedule(world);
    } else if let Some(mut crops) = world.get_mut::<HomeCrops>(root) {
        crops.spots.remove(&event.gadget);
    }

    notify_field(world, spot.sub.field.2);
    let owner = world.resource::<WorldOwner>().uid;
    emit(
        world,
        HomePlantGathered {
            owner,
            uid: event.uid,
            furniture_id,
            home_gather_id,
        },
    );
}

/// Takes the point from the sub field, emptying it with the last.
///
/// Returns the field's furniture, its crop and whether the sub field emptied.
fn take_point(
    world: &mut World,
    root: Entity,
    key: SubKey,
    point: u32,
) -> Option<(ItemId, u32, bool)> {
    let mut fields = world.get_mut::<HomeFields>(root)?;
    let field = fields.0.get_mut(&key.field)?;
    let furniture_id = field.furniture_id;
    let sub = field.subs.get_mut(key.index as usize)?;
    let home_gather_id = sub.home_gather_id;
    sub.gathers_left.remove(&point);
    let emptied = sub.gathers_left.is_empty();
    if emptied {
        *sub = SubField::default();
    }

    Some((furniture_id, home_gather_id, emptied))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use open_shen_proto::Packet;
    use open_shen_proto::game::HomePlantFieldNotify;
    use open_shen_types::{ConfigId, GroupId, LifeState, UnixMillis};
    use open_shen_world_gadget::Gadget;
    use open_shen_world_scene::aoi::{PlayerView, ViewState};
    use open_shen_world_scene::entity::Transform;
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::peer::assign_peer;

    use super::*;
    use crate::arrangement::PlacedField;
    use crate::module::choose_first_module;
    use crate::plant::{sync_fields, weed};
    use crate::testing::{
        CROP, CROP_GATHER, EXTERIOR, FIELD, FRUIT, GROW_SECS, OWNER, SEED, SPROUT, SPROUT_SECS,
        TREE_BASE, TREE_GATHER, crop_gadgets, drain_events, live_world_with, tables,
    };

    const GUID: u32 = 900;
    const SUB_POS: Vec3 = Vec3::new(5.0, 0.0, 5.0);
    const SUB_ROT: Vec3 = Vec3::new(0.0, 90.0, 0.0);

    /// A live home whose exterior field `GUID` has sub field 0 sown `ago` seconds back.
    fn crop_world(gather: u32, gathers_left: &[u32], ago: u32) -> World {
        let mut world = live_world_with(crop_gadgets());
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        let mut modules = world.get_mut::<HomeModules>(root).unwrap();
        let exterior = modules
            .modules
            .get_mut(&1)
            .unwrap()
            .scenes
            .get_mut(&EXTERIOR)
            .unwrap();
        let sub_pose = Pose { pos: SUB_POS, rot: SUB_ROT };
        exterior.blocks.get_mut(&1).unwrap().fields = vec![PlacedField {
            guid: GUID,
            furniture_id: FIELD,
            pose: Pose::default(),
            sub_fields: vec![sub_pose; 4],
        }];

        let arrangement = exterior.clone();

        let now = world.resource::<WallClock>().now();
        let mut fields = world.get_mut::<HomeFields>(root).unwrap();
        sync_fields(&mut fields, &tables(), 1, &arrangement);
        fields.0.get_mut(&(1, EXTERIOR, GUID)).unwrap().subs[0] = SubField {
            seed: Some(SEED),
            planted_at: Some(UnixMillis(now.0 - u64::from(ago) * 1000)),
            home_gather_id: gather,
            gathers_left: gathers_left.iter().copied().collect(),
        };

        world
    }

    fn shown(world: &mut World) -> Vec<(GadgetId, Vec3, Entity)> {
        let crops = [SPROUT, TREE_BASE, FRUIT, CROP];
        let mut query = world.query::<(Entity, &Gadget, &Transform)>();
        let mut shown: Vec<_> = query
            .iter(world)
            .filter(|(_, gadget, _)| crops.contains(&gadget.gadget_id))
            .map(|(entity, gadget, transform)| (gadget.gadget_id, transform.pos, entity))
            .collect();
        shown.sort_by(|a, b| (a.0.0, a.1.z).partial_cmp(&(b.0.0, b.1.z)).unwrap());

        shown
    }

    fn ids(world: &mut World) -> Vec<GadgetId> {
        shown(world).into_iter().map(|(id, _, _)| id).collect()
    }

    fn near(got: Vec3, want: Vec3) -> bool {
        got.distance(want) < 1e-3
    }

    fn sub(world: &World) -> SubField {
        let root = home_root(world).unwrap();
        world.get::<HomeFields>(root).unwrap().0[&(1, EXTERIOR, GUID)].subs[0].clone()
    }

    fn gathered(world: &World, gadget: Entity) -> Gathered {
        Gathered {
            uid: OWNER,
            gadget,
            gadget_id: world
                .get::<Gadget>(gadget)
                .map_or(GadgetId(0), |held| held.gadget_id),
            group_id: GroupId(0),
            config_id: ConfigId(0),
            item: ItemId(100_029),
            area_id: 0,
            point_type: 0,
        }
    }

    fn field_notifies(world: &mut World) -> Vec<u32> {
        let sent = world.resource_mut::<Outbox>().take();
        sent.into_iter()
            .filter_map(|entry| HomePlantFieldNotify::try_from(entry.packet).ok())
            .filter_map(|notify| notify.field.map(|field| field.field_guid))
            .collect()
    }

    #[derive(Debug, PartialEq)]
    enum Seen {
        Died(u32),
        Left(VisionType, u32),
    }

    /// The owner, with every entity of the live exterior in view.
    fn watch_exterior(world: &mut World) {
        let scene = live_scene(world, EXTERIOR).unwrap();
        let mut query = world.query::<(Entity, &InScene)>();
        let visible = query
            .iter(world)
            .filter(|(_, in_scene)| in_scene.scene == scene)
            .map(|(entity, in_scene)| (entity, in_scene.id))
            .collect();
        let view = PlayerView {
            scene: Some(scene),
            state: ViewState::Active,
            eye: None,
            visible,
        };

        let player = spawn_player(world, OWNER).unwrap();
        world.entity_mut(player).insert(view);
        assign_peer(world, player).unwrap();
    }

    /// Each death and disappear sent, in send order.
    fn deaths_and_leaves(world: &mut World) -> Vec<Seen> {
        let sent = world.resource_mut::<Outbox>().take();
        let mut seen = Vec::new();
        for entry in sent {
            match entry.packet {
                Packet::LifeStateChangeNotify(notify) => {
                    assert_eq!(notify.life_state, LifeState::Dead.code());
                    seen.push(Seen::Died(notify.entity_id));
                }
                Packet::SceneEntityDisappearNotify(notify) => {
                    let vision = notify.disappear_type;
                    seen.extend(notify.entity_list.iter().map(|id| Seen::Left(vision, *id)));
                }
                _ => {}
            }
        }

        seen
    }

    #[test]
    fn a_sprouting_sub_field_shows_its_sprout_gadget() {
        let mut world = crop_world(CROP_GATHER, &[0], SPROUT_SECS);

        refresh_crops(&mut world, EXTERIOR, Refresh::All);

        let shown = shown(&mut world);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].0, SPROUT);
        assert!(near(shown[0].1, SUB_POS));
    }

    #[test]
    fn a_ripe_bundle_shows_its_base_and_a_gadget_per_point_left() {
        let mut world = crop_world(TREE_GATHER, &[0, 2], GROW_SECS);

        refresh_crops(&mut world, EXTERIOR, Refresh::All);

        let shown = shown(&mut world);
        let far = child_pose(SUB_POS, SUB_ROT, Vec3::new(2.0, 0.0, 0.0), Vec3::ZERO).0;
        assert_eq!(
            shown.iter().map(|(id, _, _)| *id).collect::<Vec<_>>(),
            [FRUIT, FRUIT, TREE_BASE]
        );
        assert!(near(shown[0].1, far) && near(shown[1].1, SUB_POS));
        assert!(near(shown[2].1, SUB_POS));
    }

    #[test]
    fn a_respawn_brings_the_scenes_crops_back() {
        let mut world = crop_world(CROP_GATHER, &[0], GROW_SECS);

        crate::scenes::spawn::respawn(&mut world, EXTERIOR);

        assert_eq!(ids(&mut world), [CROP]);
    }

    #[test]
    fn a_respawn_drops_the_crops_of_a_removed_field() {
        let mut world = crop_world(CROP_GATHER, &[0], GROW_SECS);
        refresh_crops(&mut world, EXTERIOR, Refresh::All);
        let root = home_root(&world).unwrap();
        let mut fields = world.get_mut::<HomeFields>(root).unwrap();
        fields.0.clear();

        refresh_crops(&mut world, EXTERIOR, Refresh::All);

        assert!(ids(&mut world).is_empty());
    }

    #[test]
    fn the_crop_timer_swaps_the_sprout_for_the_crop_and_tells_the_home() {
        let mut world = crop_world(CROP_GATHER, &[0], SPROUT_SECS);
        refresh_crops(&mut world, EXTERIOR, Refresh::All);
        reschedule(&mut world);
        world.resource_mut::<Outbox>().take();
        let ripe = sub(&world).planted_at.unwrap().0 + u64::from(GROW_SECS) * 1000;

        world
            .resource_mut::<WallClock>()
            .set(UnixMillis(ripe - 1000));
        fire_due(&mut world, &mut |_| {});
        assert_eq!(ids(&mut world), [SPROUT]);
        world.resource_mut::<WallClock>().set(UnixMillis(ripe));
        fire_due(&mut world, &mut |_| {});

        assert_eq!(ids(&mut world), [CROP]);
        assert_eq!(field_notifies(&mut world), [GUID]);
    }

    #[test]
    fn a_clock_set_back_keeps_a_crop_its_growth_and_tells_the_home() {
        let mut world = crop_world(CROP_GATHER, &[0], SPROUT_SECS);
        refresh_crops(&mut world, EXTERIOR, Refresh::All);
        reschedule(&mut world);
        world.resource_mut::<Outbox>().take();
        let planted = sub(&world).planted_at.unwrap();
        let back = Duration::from_secs(3600);

        let now = world.resource::<WallClock>().now();
        rewind_wall_clock(&mut world, now.saturating_sub(back));
        on_clock_rewound(&mut world, &WallClockRewound { back });
        let told = field_notifies(&mut world);
        let ripe = planted.saturating_sub(back).0 + u64::from(GROW_SECS) * 1000;
        world.resource_mut::<WallClock>().set(UnixMillis(ripe));
        fire_due(&mut world, &mut |_| {});

        assert_eq!(sub(&world).planted_at, Some(planted.saturating_sub(back)));
        assert_eq!(told, [GUID]);
        assert_eq!(ids(&mut world), [CROP]);
    }

    #[test]
    fn a_harvest_takes_one_point_and_reports_the_field_and_gather() {
        let mut world = crop_world(TREE_GATHER, &[0, 2], GROW_SECS);
        refresh_crops(&mut world, EXTERIOR, Refresh::All);
        drain_events::<HomePlantGathered>(&mut world);
        world.resource_mut::<Outbox>().take();
        let picked = shown(&mut world)[1].2;
        let event = gathered(&world, picked);

        on_gathered(&mut world, &event);

        assert_eq!(sub(&world).gathers_left, BTreeSet::from([2]));
        assert_eq!(ids(&mut world), [FRUIT, FRUIT, TREE_BASE]);
        assert_eq!(field_notifies(&mut world), [GUID]);
        let reported = HomePlantGathered {
            owner: OWNER,
            uid: OWNER,
            furniture_id: FIELD,
            home_gather_id: TREE_GATHER,
        };

        assert_eq!(drain_events::<HomePlantGathered>(&mut world), [reported]);
    }

    #[test]
    fn harvesting_the_last_point_clears_the_sub_field_and_its_gadgets() {
        let mut world = crop_world(TREE_GATHER, &[2], GROW_SECS);
        refresh_crops(&mut world, EXTERIOR, Refresh::All);
        let picked = shown(&mut world)[0].2;
        let event = gathered(&world, picked);

        on_gathered(&mut world, &event);

        assert_eq!(sub(&world), SubField::default());
        assert!(ids(&mut world).is_empty());
    }

    #[test]
    fn the_last_harvest_kills_the_tree_base_then_its_fruit_each_before_it_leaves() {
        let mut world = crop_world(TREE_GATHER, &[2], GROW_SECS);
        refresh_crops(&mut world, EXTERIOR, Refresh::All);
        watch_exterior(&mut world);
        world.resource_mut::<Outbox>().take();
        let [(FRUIT, _, fruit), (TREE_BASE, _, base)] = shown(&mut world)[..] else {
            panic!("the tree and one fruit should stand");
        };

        let [base_id, fruit_id] =
            [base, fruit].map(|gadget| world.get::<InScene>(gadget).unwrap().id.raw());
        let event = gathered(&world, fruit);

        on_gathered(&mut world, &event);

        let died_then_left = [
            Seen::Died(base_id),
            Seen::Left(VisionType::DIE, base_id),
            Seen::Died(fruit_id),
            Seen::Left(VisionType::DIE, fruit_id),
        ];
        assert_eq!(deaths_and_leaves(&mut world), died_then_left);
    }

    #[test]
    fn a_gather_of_another_gadget_changes_no_crop() {
        let mut world = crop_world(CROP_GATHER, &[0], GROW_SECS);
        refresh_crops(&mut world, EXTERIOR, Refresh::All);
        let stranger = world.spawn_empty().id();
        let event = gathered(&world, stranger);

        on_gathered(&mut world, &event);

        assert_eq!(sub(&world).gathers_left, BTreeSet::from([0]));
        assert!(drain_events::<HomePlantGathered>(&mut world).is_empty());
    }

    #[test]
    fn weeding_takes_the_crop_away() {
        let mut world = crop_world(CROP_GATHER, &[0], GROW_SECS);
        refresh_crops(&mut world, EXTERIOR, Refresh::All);

        weed(&mut world, OWNER, GUID, 0).unwrap();

        assert!(ids(&mut world).is_empty());
    }
}
