//! Plant fields: sub field crops by wall time, sow, weed, and fields following the arrangement.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    HomePlantFieldData, HomePlantFieldStatus, HomePlantInfoNotify, HomePlantSubFieldData,
};
use open_shen_resources::{GatherBundleRow, HomePlantRow, HomeTables, ResourcePack, Table};
use open_shen_types::{ItemId, Retcode, SceneId, Uid, UnixMillis};

use crate::arrangement::SceneArrangement;
use crate::module::HomeModules;
use crate::root::home_root;
use crate::visitors::{HomeRole, role};

/// Module id, scene id and field guid to its crops, saved in `world-home/plant`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeFields(pub BTreeMap<(u32, SceneId, u32), Field>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub furniture_id: ItemId,
    pub subs: Vec<SubField>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubField {
    pub seed: Option<ItemId>,
    pub planted_at: Option<UnixMillis>,
    pub home_gather_id: u32,
    /// Official `bundle_index_set`: the crop's gather points not yet harvested.
    pub gathers_left: BTreeSet<u32>,
}

/// Official `HomePlantFieldStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubFieldStatus {
    None,
    Seed,
    Sprout,
    Gather,
}

/// A checked `HomePlantSeedReq`: the seed for each empty sub field, in the official order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SowPlan {
    pub field_guid: u32,
    pub seeds: Vec<(u32, ItemId)>,
    /// Seed id and count, 055's cost.
    pub cost: Vec<(ItemId, u32)>,
}

/// Official `getFieldStatus`: growth is wall time since sowing, so it runs while unloaded.
pub fn status(sub: &SubField, row: &HomePlantRow, now: UnixMillis) -> SubFieldStatus {
    let (Some(_), Some(at)) = (sub.seed, sub.planted_at) else {
        return SubFieldStatus::None;
    };
    let grown = now.0.saturating_sub(at.0) / 1000;
    if grown >= u64::from(row.grow_secs) {
        SubFieldStatus::Gather
    } else if grown >= u64::from(row.sprout_secs) {
        SubFieldStatus::Sprout
    } else {
        SubFieldStatus::Seed
    }
}

/// Official `HomeSubFieldData::seed`: a bundle's typed points, else (or with no row) point 0.
pub fn fresh_gathers(bundle_id: u32, bundles: &Table<GatherBundleRow>) -> BTreeSet<u32> {
    let Some(bundle) = bundles.get(bundle_id) else {
        return BTreeSet::from([0]);
    };

    (0..)
        .zip(&bundle.points)
        .filter(|(_, point)| point.point_type != 0)
        .map(|(index, _)| index)
        .collect()
}

/// The gather points a sub field sown with `row` and grown into `home_gather_id` starts with.
pub(crate) fn sown_gathers(
    data: &ResourcePack,
    row: &HomePlantRow,
    home_gather_id: u32,
) -> BTreeSet<u32> {
    let bundle_id = row
        .home_gathers
        .iter()
        .find(|gather| gather.home_gather_id == home_gather_id)
        .map_or(0, |gather| gather.bundle_id);

    fresh_gathers(bundle_id, &data.gadget().gather_bundles)
}

/// Official `getNextStatusTime`: the wait until the sub field's next status; none once ripe.
pub fn next_change(sub: &SubField, row: &HomePlantRow, now: UnixMillis) -> Option<Duration> {
    let at = sub.planted_at.filter(|_| sub.seed.is_some())?;
    let secs = match status(sub, row, now) {
        SubFieldStatus::Seed => row.sprout_secs,
        SubFieldStatus::Sprout => row.grow_secs,
        SubFieldStatus::None | SubFieldStatus::Gather => return None,
    };
    let due = at.0 + u64::from(secs) * 1000;

    Some(Duration::from_millis(due.saturating_sub(now.0)))
}

/// `HomePlantSeedReq` world half: the current module's field and its empty subs from `index` on.
pub fn check_sow(
    world: &World,
    uid: Uid,
    field_guid: u32,
    index: u32,
    seeds: &[ItemId],
) -> Result<SowPlan, Retcode> {
    require_owner(world, uid)?;
    let (_, field) =
        current_field(world, field_guid).ok_or(Retcode::HOME_PLANT_FIELD_PARAM_ERROR)?;
    let start = field
        .subs
        .get(index as usize)
        .ok_or(Retcode::HOME_PLANT_FIELD_PARAM_ERROR)?;
    if start.seed.is_some() {
        return Err(Retcode::HOME_PLANT_FIELD_NOT_EMPTY);
    }
    // Official `getEmptySubFieldVec`: empty subs from `index` on, wrapping round.
    let size = field.subs.len();
    let empty: Vec<u32> = (index as usize..index as usize + size)
        .map(|at| at % size)
        .filter(|at| field.subs[*at].seed.is_none())
        .map(|at| at as u32)
        .collect();
    if empty.len() < seeds.len() {
        return Err(Retcode::HOME_PLANT_SUB_FIELD_NUM_NOT_ENOUGH);
    }
    let data = world.resource::<GameData>().0.clone();
    let mut cost: BTreeMap<ItemId, u32> = BTreeMap::new();
    for seed in seeds {
        let row = data
            .home()
            .plants
            .get(*seed)
            .ok_or(Retcode::NOT_FOUND_CONFIG)?;
        if row.field_id != field.furniture_id {
            return Err(Retcode::HOME_PLANT_FIELD_TYPE_ERROR);
        }
        *cost.entry(*seed).or_default() += 1;
    }
    Ok(SowPlan {
        field_guid,
        seeds: empty.into_iter().zip(seeds.iter().copied()).collect(),
        cost: cost.into_iter().collect(),
    })
}

/// Sows each sub field and picks its `home_gather_id` by the seed row's weights.
pub fn apply_sow(world: &mut World, plan: &SowPlan) {
    let Some((key, _)) = current_field(world, plan.field_guid) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let now = world.resource::<WallClock>().now();
    let root = home_root(world).expect("current_field found the root");
    for (index, seed) in &plan.seeds {
        let Some(row) = data.home().plants.get(*seed) else {
            continue;
        };
        let weights: Vec<(u32, u32)> = row
            .home_gathers
            .iter()
            .map(|gather| (gather.home_gather_id, gather.weight))
            .collect();
        let gather = world
            .resource_mut::<WorldRng>()
            .pick_weighted(&weights)
            .copied()
            .unwrap_or(0);
        let mut fields = world
            .get_mut::<HomeFields>(root)
            .expect("current_field read it");
        let Some(sub) = fields
            .0
            .get_mut(&key)
            .and_then(|field| field.subs.get_mut(*index as usize))
        else {
            continue;
        };
        *sub = SubField {
            seed: Some(*seed),
            planted_at: Some(now),
            home_gather_id: gather,
            gathers_left: sown_gathers(&data, row, gather),
        };
    }
    crate::crops::show_changes(world);
}

/// `HomePlantWeedReq`: clears one sub field of the current module.
pub fn weed(world: &mut World, uid: Uid, field_guid: u32, index: u32) -> Result<(), Retcode> {
    require_owner(world, uid)?;
    let (key, field) =
        current_field(world, field_guid).ok_or(Retcode::HOME_PLANT_FIELD_PARAM_ERROR)?;
    let sub = field
        .subs
        .get(index as usize)
        .ok_or(Retcode::HOME_PLANT_FIELD_PARAM_ERROR)?;
    if sub.seed.is_none() {
        return Err(Retcode::HOME_PLANT_FIELD_EMPTY);
    }
    let root = home_root(world).expect("current_field found the root");
    let mut fields = world
        .get_mut::<HomeFields>(root)
        .expect("current_field read it");
    fields.0.get_mut(&key).expect("current_field found it").subs[index as usize] =
        SubField::default();
    crate::crops::clear_sub(world, crate::crops::SubKey { field: key, index });
    crate::crops::reschedule(world);
    Ok(())
}

/// Official `updateFieldData`: a moved field keeps its crops, a removed one drops them.
pub(crate) fn sync_fields(
    fields: &mut HomeFields,
    tables: &HomeTables,
    module_id: u32,
    arrangement: &SceneArrangement,
) {
    let scene_id = arrangement.scene_id;
    let mut kept = BTreeMap::new();
    for placed in arrangement.blocks.values().flat_map(|block| &block.fields) {
        let key = (module_id, scene_id, placed.guid);
        let slots = tables
            .farm_fields
            .get(placed.furniture_id)
            .map_or(placed.sub_fields.len(), |row| row.slot_count as usize);
        let field = fields.0.remove(&key).unwrap_or_else(|| Field {
            furniture_id: placed.furniture_id,
            subs: vec![SubField::default(); slots],
        });
        kept.insert(key, field);
    }
    fields
        .0
        .retain(|(module, scene, _), _| (*module, *scene) != (module_id, scene_id));
    fields.0.extend(kept);
}

/// Official `onUpdateArrangementInfo`: the module's fields to the owner, so a new one can be sown.
pub(crate) fn on_arranged(world: &mut World) {
    let owner = world.resource::<WorldOwner>().uid;
    if world.resource::<PlayerIndex>().get(owner).is_none() {
        return;
    }

    let notify = HomePlantInfoNotify {
        field_list: field_list(world),
        ..HomePlantInfoNotify::default()
    };
    send(world, Recipient::Player(owner), notify);
}

/// `HomePlantInfoRsp` and `HomePlantInfoNotify`: every field of the current module.
pub fn field_list(world: &World) -> Vec<HomePlantFieldData> {
    let Some(root) = home_root(world) else {
        return Vec::new();
    };
    let Some(module_id) = world
        .get::<HomeModules>(root)
        .and_then(|modules| modules.current)
    else {
        return Vec::new();
    };
    let data = world.resource::<GameData>().0.clone();
    let now = world.resource::<WallClock>().now();
    let modules = world.get::<HomeModules>(root).expect("checked above");
    let Some(fields) = world.get::<HomeFields>(root) else {
        return Vec::new();
    };

    fields
        .0
        .iter()
        .filter(|((module, _, _), _)| *module == module_id)
        .map(|((_, scene_id, guid), field)| {
            let pos = modules.modules[&module_id]
                .scenes
                .get(scene_id)
                .and_then(|scene| scene.field(*guid))
                .map(|(_, placed)| placed.pose.pos)
                .unwrap_or_default();
            HomePlantFieldData {
                spawn_pos: Some(to_vector(pos)),
                sub_field_list: field
                    .subs
                    .iter()
                    .map(|sub| sub_field_data(data.home(), sub, now))
                    .collect(),
                furniture_id: field.furniture_id.0,
                field_guid: *guid,
                scene_id: scene_id.0,
                ..HomePlantFieldData::default()
            }
        })
        .collect()
}

fn sub_field_data(tables: &HomeTables, sub: &SubField, now: UnixMillis) -> HomePlantSubFieldData {
    let Some((seed, row)) = sub
        .seed
        .and_then(|seed| Some((seed, tables.plants.get(seed)?)))
    else {
        return HomePlantSubFieldData::default();
    };
    let end = sub
        .planted_at
        .map_or(0, |at| (at.0 / 1000) as u32 + row.grow_secs);
    HomePlantSubFieldData {
        home_gather_id: sub.home_gather_id,
        field_status: client_status(status(sub, row, now)),
        end_time: end,
        seed_id: seed.0,
        ..HomePlantSubFieldData::default()
    }
}

fn client_status(status: SubFieldStatus) -> HomePlantFieldStatus {
    match status {
        SubFieldStatus::None => HomePlantFieldStatus::STATUE_NONE,
        SubFieldStatus::Seed => HomePlantFieldStatus::STATUE_SEED,
        SubFieldStatus::Sprout => HomePlantFieldStatus::STATUE_SPROUT,
        SubFieldStatus::Gather => HomePlantFieldStatus::STATUE_GATHER,
    }
}

fn current_field(world: &World, field_guid: u32) -> Option<((u32, SceneId, u32), &Field)> {
    let root = home_root(world)?;
    let module_id = world.get::<HomeModules>(root)?.current?;
    world
        .get::<HomeFields>(root)?
        .0
        .iter()
        .find(|((module, _, guid), _)| *module == module_id && *guid == field_guid)
        .map(|(key, field)| (*key, field))
}

fn require_owner(world: &World, uid: Uid) -> Result<(), Retcode> {
    match role(world, uid) {
        HomeRole::Owner => Ok(()),
        HomeRole::Visitor => Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_shen_types::Vec3;

    use crate::arrangement::{PlacedField, Pose};
    use crate::module::choose_first_module;
    use crate::testing::{
        CROP_GATHER, EXTERIOR, FIELD, GROW_SECS, GUEST, OWNER, SEED, SPROUT_SECS, TREE_BUNDLE,
        TREE_GATHER, crop_gadgets, tables, world,
    };

    const GUID: u32 = 900;

    fn row() -> HomePlantRow {
        tables().plants.get(SEED).unwrap().clone()
    }

    fn sown(at: UnixMillis) -> SubField {
        SubField {
            seed: Some(SEED),
            planted_at: Some(at),
            home_gather_id: TREE_GATHER,
            gathers_left: BTreeSet::from([0]),
        }
    }

    fn after(at: UnixMillis, secs: u32) -> UnixMillis {
        UnixMillis(at.0 + u64::from(secs) * 1000)
    }

    fn placed(guid: u32, x: f32) -> PlacedField {
        PlacedField {
            guid,
            furniture_id: FIELD,
            pose: Pose {
                pos: Vec3::new(x, 0.0, 0.0),
                ..Pose::default()
            },
            sub_fields: vec![Pose::default(); 4],
        }
    }

    fn field_world() -> World {
        let mut world = world();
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
        exterior.blocks.get_mut(&1).unwrap().fields = vec![placed(GUID, 1.0)];
        let arrangement = exterior.clone();
        let mut fields = world.get_mut::<HomeFields>(root).unwrap();
        sync_fields(&mut fields, &crate::testing::tables(), 1, &arrangement);
        world
    }

    fn sub(world: &World, index: usize) -> SubField {
        let root = home_root(world).unwrap();
        world.get::<HomeFields>(root).unwrap().0[&(1, EXTERIOR, GUID)].subs[index].clone()
    }

    #[test]
    fn a_seed_sprouts_after_sprout_time() {
        let at = UnixMillis(1_000_000);

        assert_eq!(
            status(&SubField::default(), &row(), at),
            SubFieldStatus::None
        );
        assert_eq!(
            status(&sown(at), &row(), after(at, SPROUT_SECS - 1)),
            SubFieldStatus::Seed
        );
        assert_eq!(
            status(&sown(at), &row(), after(at, SPROUT_SECS)),
            SubFieldStatus::Sprout
        );
    }

    #[test]
    fn a_sprout_is_ready_after_grow_time() {
        let at = UnixMillis(1_000_000);

        assert_eq!(
            status(&sown(at), &row(), after(at, GROW_SECS - 1)),
            SubFieldStatus::Sprout
        );
        assert_eq!(
            status(&sown(at), &row(), after(at, GROW_SECS)),
            SubFieldStatus::Gather
        );
    }

    #[test]
    fn growth_continues_while_the_home_is_unloaded() {
        let mut world = field_world();
        let plan = check_sow(&world, OWNER, GUID, 0, &[SEED]).unwrap();
        apply_sow(&mut world, &plan);
        let root = home_root(&world).unwrap();
        let saved = world.get::<HomeFields>(root).unwrap().clone();
        let planted = sub(&world, 0).planted_at.unwrap();

        let mut later = field_world();
        let root = home_root(&later).unwrap();
        *later.get_mut::<HomeFields>(root).unwrap() = saved;
        later
            .resource_mut::<WallClock>()
            .set(after(planted, GROW_SECS));

        let list = field_list(&later);
        assert_eq!(
            list[0].sub_field_list[0].field_status,
            HomePlantFieldStatus::STATUE_GATHER
        );
    }

    #[test]
    fn sowing_a_non_empty_sub_field_is_refused() {
        let mut world = field_world();
        let plan = check_sow(&world, OWNER, GUID, 1, &[SEED, SEED]).unwrap();
        assert_eq!(plan.seeds, [(1, SEED), (2, SEED)]);
        assert_eq!(plan.cost, [(SEED, 2)]);
        apply_sow(&mut world, &plan);

        assert_eq!(
            check_sow(&world, OWNER, GUID, 1, &[SEED]),
            Err(Retcode::HOME_PLANT_FIELD_NOT_EMPTY)
        );
        assert_eq!(
            check_sow(&world, OWNER, GUID, 0, &[SEED; 3]),
            Err(Retcode::HOME_PLANT_SUB_FIELD_NUM_NOT_ENOUGH)
        );
        assert_eq!(
            check_sow(&world, OWNER, GUID + 1, 0, &[SEED]),
            Err(Retcode::HOME_PLANT_FIELD_PARAM_ERROR)
        );
        assert_eq!(
            check_sow(&world, GUEST, GUID, 0, &[SEED]),
            Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)
        );
        assert!([7001, 7002].contains(&sub(&world, 1).home_gather_id));
    }

    #[test]
    fn a_bundle_crop_keeps_every_point_with_a_type() {
        let bundles = crop_gadgets().gather_bundles;

        assert_eq!(fresh_gathers(TREE_BUNDLE, &bundles), BTreeSet::from([0, 2]));
    }

    #[test]
    fn a_crop_without_a_bundle_or_its_row_keeps_index_zero() {
        let bundles = crop_gadgets().gather_bundles;

        assert_eq!(fresh_gathers(0, &bundles), BTreeSet::from([0]));
        assert_eq!(fresh_gathers(999, &bundles), BTreeSet::from([0]));
    }

    #[test]
    fn the_next_change_is_the_sprout_then_the_ripe_time() {
        let at = UnixMillis(1_000_000);
        let secs = |secs: u32| Some(Duration::from_secs(u64::from(secs)));

        assert_eq!(
            next_change(&sown(at), &row(), after(at, 10)),
            secs(SPROUT_SECS - 10)
        );
        assert_eq!(
            next_change(&sown(at), &row(), after(at, SPROUT_SECS + 5)),
            secs(GROW_SECS - SPROUT_SECS - 5)
        );
        assert_eq!(next_change(&sown(at), &row(), after(at, GROW_SECS)), None);
        assert_eq!(next_change(&SubField::default(), &row(), at), None);
    }

    #[test]
    fn sowing_fills_the_gathers_of_the_picked_crop() {
        let mut world = field_world();
        let mut pack = crate::testing::pack();
        pack.set_gadget(crop_gadgets());
        world.insert_resource(GameData(std::sync::Arc::new(pack)));
        let plan = check_sow(&world, OWNER, GUID, 0, &[SEED, SEED, SEED]).unwrap();

        apply_sow(&mut world, &plan);

        for index in 0..3 {
            let sub = sub(&world, index);
            let want = match sub.home_gather_id {
                TREE_GATHER => BTreeSet::from([0, 2]),
                CROP_GATHER => BTreeSet::from([0]),
                other => panic!("gather {other} is not the seed's"),
            };
            assert_eq!(sub.gathers_left, want);
        }
    }

    #[test]
    fn a_seed_for_another_field_type_is_refused() {
        let mut world = field_world();

        assert_eq!(
            check_sow(&world, OWNER, GUID, 0, &[ItemId(1)]),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
        let root = home_root(&world).unwrap();
        let mut fields = world.get_mut::<HomeFields>(root).unwrap();
        fields.0.get_mut(&(1, EXTERIOR, GUID)).unwrap().furniture_id = ItemId(1);
        assert_eq!(
            check_sow(&world, OWNER, GUID, 0, &[SEED]),
            Err(Retcode::HOME_PLANT_FIELD_TYPE_ERROR)
        );
    }

    #[test]
    fn weeding_clears_a_sown_sub_field() {
        let mut world = field_world();
        let plan = check_sow(&world, OWNER, GUID, 0, &[SEED]).unwrap();
        apply_sow(&mut world, &plan);

        weed(&mut world, OWNER, GUID, 0).unwrap();

        assert_eq!(sub(&world, 0), SubField::default());
        assert_eq!(
            weed(&mut world, OWNER, GUID, 0),
            Err(Retcode::HOME_PLANT_FIELD_EMPTY)
        );
        assert_eq!(
            weed(&mut world, OWNER, GUID, 9),
            Err(Retcode::HOME_PLANT_FIELD_PARAM_ERROR)
        );
    }

    #[test]
    fn moving_a_field_keeps_its_crops() {
        let mut world = field_world();
        let plan = check_sow(&world, OWNER, GUID, 0, &[SEED]).unwrap();
        apply_sow(&mut world, &plan);
        let root = home_root(&world).unwrap();
        let mut moved = crate::module::current_module(&world).unwrap().scenes[&EXTERIOR].clone();
        moved.blocks.get_mut(&1).unwrap().fields = vec![placed(GUID, 50.0)];

        sync_fields(
            &mut world.get_mut::<HomeFields>(root).unwrap(),
            &crate::testing::tables(),
            1,
            &moved,
        );

        assert_eq!(sub(&world, 0).seed, Some(SEED));
    }

    #[test]
    fn a_new_field_takes_its_sub_fields_from_the_slot_count() {
        let mut fields = HomeFields::default();
        let mut arrangement = crate::testing::sample();
        let block = arrangement.blocks.get_mut(&1).unwrap();
        block.fields[0].sub_fields.truncate(2);

        sync_fields(&mut fields, &crate::testing::tables(), 1, &arrangement);

        assert_eq!(fields.0[&(1, EXTERIOR, 7)].subs.len(), 4);
    }

    #[test]
    fn removing_a_field_drops_its_crops() {
        let mut world = field_world();
        let root = home_root(&world).unwrap();
        let mut removed = crate::module::current_module(&world).unwrap().scenes[&EXTERIOR].clone();
        removed.blocks.get_mut(&1).unwrap().fields = vec![placed(GUID + 1, 1.0)];

        sync_fields(
            &mut world.get_mut::<HomeFields>(root).unwrap(),
            &crate::testing::tables(),
            1,
            &removed,
        );

        let fields = &world.get::<HomeFields>(root).unwrap().0;
        assert!(!fields.contains_key(&(1, EXTERIOR, GUID)));
        assert_eq!(fields[&(1, EXTERIOR, GUID + 1)].subs.len(), 4);
    }
}
