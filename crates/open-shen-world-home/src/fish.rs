//! Fishponds and the fish each holds (official `HomeFishFarmingComp`).

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{HomeFishFarmingInfo, HomeFishFarmingInfoNotify};
use open_shen_resources::{HomeTables, RaiseFishRow};
use open_shen_types::{ItemId, Retcode, SceneId, Uid};

use crate::module::{HomeModules, ModuleState};
use crate::root::home_root;
use crate::visitors::{HomeRole, role};

/// A pond piece's fish; they stay while its guid holds the same furniture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pond {
    pub scene_id: SceneId,
    pub furniture_id: ItemId,
    pub fish: Vec<ItemId>,
}

/// Module id to pond guid to its pond, saved in `world-home/fish`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeFish(pub BTreeMap<u32, BTreeMap<u32, Pond>>);

/// A checked `HomeUpdateFishFarmingInfoReq`; `needed` is what the owner must hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FishPlan {
    module_id: u32,
    ponds: BTreeMap<u32, Pond>,
    pub needed: BTreeMap<ItemId, u32>,
}

/// Official `HomeModuleFishFarmingData::fromData` for every scene of `module`.
pub(crate) fn sync_ponds(
    tables: &HomeTables,
    module: &ModuleState,
    stored: &BTreeMap<u32, Pond>,
) -> BTreeMap<u32, Pond> {
    let mut ponds = BTreeMap::new();
    for (&scene_id, scene) in &module.scenes {
        let deployed = scene.blocks.values().flat_map(|block| &block.deployed);
        for piece in deployed.filter(|piece| raise_row(tables, piece.furniture_id).is_some()) {
            let kept = stored
                .get(&piece.guid)
                .filter(|pond| pond.furniture_id == piece.furniture_id);
            let pond = Pond {
                scene_id,
                furniture_id: piece.furniture_id,
                fish: kept.map(|pond| pond.fish.clone()).unwrap_or_default(),
            };
            ponds.insert(piece.guid, pond);
        }
    }

    ponds
}

/// Official `onHomeUpdateFishFarmingInfoReq` up to the owner's fish counts, which the seam checks.
pub fn check_update(
    world: &World,
    uid: Uid,
    info: &HomeFishFarmingInfo,
) -> Result<FishPlan, Retcode> {
    if role(world, uid) != HomeRole::Owner || home_root(world).is_none() {
        return Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD);
    }
    let (module_id, mut ponds) = current_ponds(world).ok_or(Retcode::FAIL)?;
    let guid = info.fishpond_guid;
    let pond = ponds
        .get_mut(&guid)
        .ok_or(Retcode::HOME_FURNITURE_GUID_ERROR)?;

    let data = world.resource::<GameData>().0.clone();
    let tables = data.home();
    let row = raise_row(tables, pond.furniture_id).ok_or(Retcode::FAIL)?;
    let capacity = tables
        .fishponds
        .get(&pond.furniture_id)
        .ok_or(Retcode::FAIL)?;
    let fish: Vec<ItemId> = info.fish_id_list.iter().copied().map(ItemId).collect();
    if fish.len() > capacity.max_fish_count as usize {
        return Err(Retcode::HOME_FISH_FARMING_LIMIT);
    }
    let takes = |id: &ItemId| {
        row.fish_types
            .iter()
            .any(|kind| kind == special_type(tables, *id))
    };
    if !fish.iter().all(takes) {
        return Err(Retcode::HOME_INVALID_CLIENT_PARAM);
    }
    pond.fish = fish;

    let mut needed = BTreeMap::new();
    for id in ponds.values().flat_map(|pond| &pond.fish) {
        *needed.entry(*id).or_default() += 1;
    }

    Ok(FishPlan {
        module_id,
        ponds,
        needed,
    })
}

pub fn apply_update(world: &mut World, plan: FishPlan) {
    store(world, plan.module_id, plan.ponds);
}

/// Official `fillCurFishFarmingData`: every pond of the current module.
pub fn info_notify(world: &World) -> HomeFishFarmingInfoNotify {
    let ponds = current_ponds(world)
        .map(|(_, ponds)| ponds)
        .unwrap_or_default();
    let list = ponds.iter().map(|(&guid, pond)| HomeFishFarmingInfo {
        fishpond_guid: guid,
        fish_id_list: pond.fish.iter().map(|id| id.0).collect(),
        ..HomeFishFarmingInfo::default()
    });

    HomeFishFarmingInfoNotify {
        fish_farming_info_list: list.collect(),
        ..HomeFishFarmingInfoNotify::default()
    }
}

/// Official `onUpdateArrangementInfo`: the ponds follow the layout, the owner hears of them.
pub(crate) fn on_arranged(world: &mut World) {
    let Some((module_id, ponds)) = current_ponds(world) else {
        return;
    };
    store(world, module_id, ponds);

    let owner = world.resource::<WorldOwner>().uid;
    if world.resource::<PlayerIndex>().get(owner).is_some() {
        let notify = info_notify(world);
        send(world, Recipient::Player(owner), notify);
    }
}

/// The current module's ponds, the stored fish synced to its layout.
fn current_ponds(world: &World) -> Option<(u32, BTreeMap<u32, Pond>)> {
    let root = home_root(world)?;
    let modules = world.get::<HomeModules>(root)?;
    let module = modules.modules.get(&modules.current?)?;
    let empty = BTreeMap::new();
    let stored = world
        .get::<HomeFish>(root)
        .and_then(|fish| fish.0.get(&module.module_id))
        .unwrap_or(&empty);
    let tables = world.resource::<GameData>().0.home();

    Some((module.module_id, sync_ponds(tables, module, stored)))
}

fn store(world: &mut World, module_id: u32, ponds: BTreeMap<u32, Pond>) {
    let Some(root) = home_root(world) else {
        return;
    };
    if let Some(mut fish) = world.get_mut::<HomeFish>(root) {
        fish.0.insert(module_id, ponds);
    }
}

fn special_type(tables: &HomeTables, id: ItemId) -> &str {
    let row = tables.furniture.get(id);
    row.map_or("", |row| row.special_furniture_type.as_str())
}

/// The 7.2 table names the pond types; official 3.4 knew only `Fishpond` and `Fishtank`.
fn raise_row(tables: &HomeTables, id: ItemId) -> Option<&RaiseFishRow> {
    let special = special_type(tables, id);
    tables
        .raise_fish
        .iter()
        .find(|row| row.pond_type == special)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arrangement::Furniture;
    use crate::module::choose_first_module;
    use crate::testing::{
        EXTERIOR, FISH, GUEST, LAVA_FISH, LAVA_POND, OWNER, POND, POND_CAPACITY, ROOM, TABLE, TANK,
        piece, tables, world,
    };

    fn module_with(pieces: &[(SceneId, Furniture)]) -> ModuleState {
        let mut module = ModuleState::new(&tables(), 1, 1).unwrap();
        for (scene, piece) in pieces {
            let arrangement = module.scenes.get_mut(scene).unwrap();
            let block = arrangement.blocks.values_mut().next().unwrap();
            block.deployed.push(*piece);
        }
        module
    }

    fn pond(scene_id: SceneId, furniture_id: ItemId, fish: &[ItemId]) -> Pond {
        Pond {
            scene_id,
            furniture_id,
            fish: fish.to_vec(),
        }
    }

    /// A home on module 1 with `pieces` deployed and `ponds` stored for it.
    fn pond_world(pieces: &[(SceneId, Furniture)], ponds: BTreeMap<u32, Pond>) -> World {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        let mut modules = world.get_mut::<HomeModules>(root).unwrap();
        *modules.modules.get_mut(&1).unwrap() = module_with(pieces);
        world
            .entity_mut(root)
            .insert(HomeFish(BTreeMap::from([(1, ponds)])));
        world
    }

    fn info(guid: u32, fish: &[ItemId]) -> HomeFishFarmingInfo {
        HomeFishFarmingInfo {
            fishpond_guid: guid,
            fish_id_list: fish.iter().map(|id| id.0).collect(),
            ..HomeFishFarmingInfo::default()
        }
    }

    #[test]
    fn every_pond_type_piece_of_the_module_is_a_pond_and_new_ones_start_empty() {
        let module = module_with(&[
            (EXTERIOR, piece(POND, 30)),
            (EXTERIOR, piece(TABLE, 31)),
            (ROOM, piece(TANK, 32)),
        ]);

        let ponds = sync_ponds(&tables(), &module, &BTreeMap::new());

        let expected =
            BTreeMap::from([(30, pond(EXTERIOR, POND, &[])), (32, pond(ROOM, TANK, &[]))]);
        assert_eq!(ponds, expected);
    }

    #[test]
    fn a_pond_keeps_its_fish_a_swapped_piece_empties_and_a_removed_one_goes() {
        let module = module_with(&[
            (EXTERIOR, piece(POND, 30)),
            (EXTERIOR, piece(LAVA_POND, 31)),
        ]);
        let stored = BTreeMap::from([
            (30, pond(EXTERIOR, POND, &[FISH])),
            (31, pond(EXTERIOR, POND, &[FISH])),
            (33, pond(EXTERIOR, POND, &[FISH])),
        ]);

        let ponds = sync_ponds(&tables(), &module, &stored);

        let expected = BTreeMap::from([
            (30, pond(EXTERIOR, POND, &[FISH])),
            (31, pond(EXTERIOR, LAVA_POND, &[])),
        ]);
        assert_eq!(ponds, expected);
    }

    #[test]
    fn the_owner_may_fill_a_pond_and_needs_the_fish_of_every_other_pond_too() {
        let ponds = BTreeMap::from([(31, pond(EXTERIOR, POND, &[FISH]))]);
        let world = pond_world(
            &[(EXTERIOR, piece(POND, 30)), (EXTERIOR, piece(POND, 31))],
            ponds,
        );

        let plan = check_update(&world, OWNER, &info(30, &[FISH, FISH])).unwrap();

        assert_eq!(plan.needed, BTreeMap::from([(FISH, 3)]));
    }

    #[test]
    fn a_fish_update_is_refused_in_official_order() {
        let pieces = [
            (EXTERIOR, piece(POND, 30)),
            (EXTERIOR, piece(TABLE, 31)),
            (ROOM, piece(TANK, 32)),
            (EXTERIOR, piece(LAVA_POND, 33)),
        ];
        let world = pond_world(&pieces, BTreeMap::new());
        let too_many = vec![FISH; POND_CAPACITY as usize + 1];
        let code = |uid, info: HomeFishFarmingInfo| check_update(&world, uid, &info).unwrap_err();

        assert_eq!(
            code(GUEST, info(30, &[FISH])),
            Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD
        );
        assert_eq!(
            code(OWNER, info(31, &[FISH])),
            Retcode::HOME_FURNITURE_GUID_ERROR
        );
        assert_eq!(code(OWNER, info(32, &[FISH])), Retcode::FAIL);
        assert_eq!(
            code(OWNER, info(30, &too_many)),
            Retcode::HOME_FISH_FARMING_LIMIT
        );
        assert_eq!(
            code(OWNER, info(33, &[FISH])),
            Retcode::HOME_INVALID_CLIENT_PARAM
        );
        assert!(check_update(&world, OWNER, &info(33, &[LAVA_FISH])).is_ok());
    }

    #[test]
    fn an_applied_update_fills_the_pond_and_the_notify_lists_every_pond() {
        let world_pieces = [(EXTERIOR, piece(POND, 30)), (ROOM, piece(TANK, 32))];
        let mut world = pond_world(&world_pieces, BTreeMap::new());
        let plan = check_update(&world, OWNER, &info(30, &[FISH])).unwrap();

        apply_update(&mut world, plan);

        let notify = info_notify(&world);
        assert_eq!(
            notify.fish_farming_info_list,
            [info(30, &[FISH]), info(32, &[])]
        );
    }

    #[test]
    fn a_new_layout_drops_a_removed_ponds_fish_and_tells_the_owner() {
        let ponds = BTreeMap::from([(31, pond(EXTERIOR, POND, &[FISH]))]);
        let mut world = pond_world(&[(EXTERIOR, piece(POND, 30))], ponds);
        spawn_player(&mut world, OWNER).unwrap();
        world.resource_mut::<Outbox>().take();

        on_arranged(&mut world);

        let root = home_root(&world).unwrap();
        let stored = &world.get::<HomeFish>(root).unwrap().0[&1];
        assert_eq!(*stored, BTreeMap::from([(30, pond(EXTERIOR, POND, &[]))]));
        let sent = world.resource_mut::<Outbox>().take();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to, Recipient::Player(OWNER));
        assert!(HomeFishFarmingInfoNotify::try_from(sent[0].packet.clone()).is_ok());
    }
}
