//! Building Snezhnaya's ice creatures: the gadgets, what tells the client of them, their way out.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::convert::{from_vector, to_vector};
use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::PlayerCard;
use open_shen_feature_exploration::ice_creature::add_material;
use open_shen_feature_exploration::ice_creature::build::{
    BuildOrder, BuildSite, BuiltCreature, add_built, built_by, check_build, remove_built,
    take_material,
};
use open_shen_player_core::basic::guid::next_guid;
use open_shen_proto::game::{
    AbilityScalarValueEntry, GadgetBornType, IceCreatureAllGadgetInfoNotify, IceCreatureBuildReq,
    IceCreatureBuildRsp, IceCreatureGadgetInfo, IceCreatureGadgetInfoRemoveNotify,
    IceCreatureGadgetInfoUpdateNotify, Vector, VisionType, ability_scalar_value_entry,
    ability_string, ice_creature_gadget_info_remove_notify::Reason,
};
use open_shen_resources::key_hash;
use open_shen_types::{DungeonId, GadgetId, Guid, Retcode, SceneId, Uid, Vec3};
use open_shen_world_ability::values::seed_server_global_values;
use open_shen_world_ability::{add_snezhnaya_energy, held_snezhnaya_energy};
use open_shen_world_gadget::gadget::death::GadgetDied;
use open_shen_world_gadget::gadget::{GadgetSpawn, Interactable, leave_dead_as, spawn_gadget};
use open_shen_world_gadget::{BuiltIceMelted, PlayerBuilt};
use open_shen_world_scene::area::CurrentArea;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::VisionContext;
use open_shen_world_scene::events::{LeftScene, TransferFinished};
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::world::WorldState;
use tracing::debug;

const DIE: VisionContext = VisionContext { kind: VisionType::DIE, param: 0 };

/// Where on its moving ground a creature stands. Its gadget follows by these.
const FOLLOW_KEYS: [&str; 6] = [
    "SGV_IceCreature_FollowMoveIndex",
    "SGV_IceCreature_FollowMoveOffset_0",
    "SGV_IceCreature_FollowMoveOffset_1",
    "SGV_IceCreature_FollowMoveOffset_2",
    "SGV_IceCreature_FollowMoveTarget_0",
    "SGV_IceCreature_FollowMoveTarget_1",
];

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_build);
    r.on_event(scene_entered);
    r.on_event(scene_left);
    r.on_event(built_melted);
    r.on_event(built_died);
}

fn on_build(world: &mut World, ctx: &HandlerCtx, req: IceCreatureBuildReq) -> IceCreatureBuildRsp {
    match build(world, ctx, &req) {
        Ok(info) => IceCreatureBuildRsp {
            gadget_info: Some(info),
            replace_reason: req.replace_reason,
            ..IceCreatureBuildRsp::default()
        },
        Err(retcode) => IceCreatureBuildRsp {
            retcode: retcode.0,
            ..IceCreatureBuildRsp::default()
        },
    }
}

fn build(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &IceCreatureBuildReq,
) -> Result<IceCreatureGadgetInfo, Retcode> {
    let (uid, player) = (ctx.uid, ctx.player);
    if world.resource::<WorldState>().owner != uid {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }

    let (pos, rot) = (place(&req.pos)?, place(&req.rot)?);
    let presence = *world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::ICE_CREATURE_SCENE_NOT_LEGAL)?;
    let site = site_of(world, player, presence);
    let order = BuildOrder {
        gadget: GadgetId(req.gadget_id),
        site,
        replaced: req.replaced_guid_list.iter().copied().map(Guid).collect(),
        energy_held: held_snezhnaya_energy(world, player),
    };

    let cost = check_build(world, player, &order)?;
    let guid = next_guid(world, player).ok_or(Retcode::FAIL)?;
    let creature = BuiltCreature {
        guid,
        gadget: order.gadget,
        scene: site.scene,
        area: site.area,
        map_layer: req.map_layer_id,
        pos,
        rot,
        built_at: world.resource::<WallClock>().now(),
        is_persistent: !req.is_temporary && site.dungeon.is_none(),
    };

    let follow = follow_values(&req.server_global_value_list);
    let gadget = spawn(world, uid, presence.scene, &creature, &follow)?;
    take_material(world, player, cost.material);
    add_snezhnaya_energy(world, player, -(cost.energy as f32));
    for replaced in &order.replaced {
        make_room(world, uid, player, *replaced);
    }

    let info = info(world, player, uid, &creature, Some(gadget));
    add_built(world, player, creature);
    let notify = IceCreatureGadgetInfoUpdateNotify {
        gadget_info_list: vec![info.clone()],
        ..IceCreatureGadgetInfoUpdateNotify::default()
    };
    send(world, Recipient::Player(uid), notify);

    Ok(info)
}

fn place(vector: &Option<Vector>) -> Result<Vec3, Retcode> {
    let at = vector.as_ref().map(from_vector).unwrap_or_default();
    let is_finite = [at.x, at.y, at.z].iter().all(|axis| axis.is_finite());

    is_finite.then_some(at).ok_or(Retcode::FLOAT_ERROR)
}

fn site_of(world: &World, player: Entity, presence: ScenePresence) -> BuildSite {
    let dungeon = dungeon_at(world, presence.scene);
    let area = world
        .get::<CurrentArea>(player)
        .filter(|area| area.scene == presence.scene_id && dungeon.is_none());

    BuildSite {
        scene: presence.scene_id,
        area: area.map_or(0, |area| area.level1.0),
        dungeon,
    }
}

fn dungeon_at(world: &World, scene: Entity) -> Option<DungeonId> {
    let hooks = &world.resource::<InfoHooks>().dungeon_id;
    hooks.iter().find_map(|dungeon_id| dungeon_id(world, scene))
}

/// The values the gadget follows its moving ground by, no other key a client sends.
fn follow_values(entries: &[AbilityScalarValueEntry]) -> BTreeMap<String, f32> {
    let name_of = |entry: &AbilityScalarValueEntry| match entry.key.as_ref()?.r#type.as_ref()? {
        ability_string::Type::Str(name) => FOLLOW_KEYS.into_iter().find(|key| key == name),
        ability_string::Type::Hash(hash) => {
            let mut keys = FOLLOW_KEYS.into_iter();
            keys.find(|key| key_hash(key).0.0 == *hash)
        }
    };
    let pair = |entry: &AbilityScalarValueEntry| {
        let Some(ability_scalar_value_entry::Value::FloatValue(value)) = entry.value else {
            return None;
        };
        value
            .is_finite()
            .then_some((name_of(entry)?.to_owned(), value))
    };

    entries.iter().filter_map(pair).collect()
}

fn spawn(
    world: &mut World,
    uid: Uid,
    scene: Entity,
    creature: &BuiltCreature,
    follow: &BTreeMap<String, f32>,
) -> Result<Entity, Retcode> {
    let built = PlayerBuilt { owner: uid, guid: creature.guid };
    let entity = world.spawn(built).id();
    if !follow.is_empty() {
        seed_server_global_values(world, entity, follow);
    }

    let spawn = GadgetSpawn {
        entity: Some(entity),
        scene,
        gadget_id: creature.gadget,
        pos: creature.pos,
        rot: creature.rot,
        born: GadgetBornType::NONE,
        state: 0,
        interact: Interactable::Enabled,
        owner: None,
        script: None,
        level: 1,
    };

    spawn_gadget(world, spawn).map_err(|error| {
        debug!(
            "{uid}: ice creature {:?} not built: {error}",
            creature.gadget
        );
        world.despawn(entity);
        Retcode::FAIL
    })
}

/// A creature that gives way refunds its material.
fn make_room(world: &mut World, uid: Uid, player: Entity, guid: Guid) {
    let gadget = gadgets(world, uid).remove(&guid);
    take_down(world, uid, player, guid, true);
    if let Some(gadget) = gadget {
        leave_dead_as(world, gadget, DIE);
    }
}

/// Forgets the creature and tells its builder.
fn take_down(world: &mut World, uid: Uid, player: Entity, guid: Guid, is_refunded: bool) {
    let gadget = gadgets(world, uid).remove(&guid);
    let Some(creature) = remove_built(world, player, guid) else {
        return;
    };

    let notify = IceCreatureGadgetInfoRemoveNotify {
        gadget_info_list: vec![info(world, player, uid, &creature, gadget)],
        reason: Reason::REMOVE,
        ..IceCreatureGadgetInfoRemoveNotify::default()
    };
    send(world, Recipient::Player(uid), notify);

    if is_refunded {
        let data = world.resource::<GameData>().0.clone();
        let row = data.gadget().true_ice.get(creature.gadget);
        add_material(world, player, row.map_or(0, |row| row.material));
    }
}

/// The player's standing gadgets, in every scene of the world.
fn gadgets(world: &mut World, uid: Uid) -> BTreeMap<Guid, Entity> {
    let mut built = world.query_filtered::<(Entity, &PlayerBuilt), With<InScene>>();
    let of_player = built.iter(world).filter(|(_, built)| built.owner == uid);
    of_player
        .map(|(gadget, built)| (built.guid, gadget))
        .collect()
}

fn info(
    world: &World,
    player: Entity,
    uid: Uid,
    creature: &BuiltCreature,
    gadget: Option<Entity>,
) -> IceCreatureGadgetInfo {
    let card = world.get::<PlayerCard>(player).map(|card| card.0.clone());
    let card = card.unwrap_or_default();
    let in_scene = gadget.and_then(|gadget| world.get::<InScene>(gadget));

    IceCreatureGadgetInfo {
        guid: creature.guid.0,
        gadget_id: creature.gadget.0,
        entity_id: in_scene.map_or(0, |at| at.id.raw()),
        scene_id: creature.scene.0,
        pos: Some(to_vector(creature.pos)),
        area_id: creature.area,
        map_layer_id: creature.map_layer,
        creator_uid: uid.0,
        creator_nickname: card.nickname,
        creator_profile_picture: card.profile_picture,
        create_time: u32::try_from(creature.built_at.0 / 1000).unwrap_or(u32::MAX),
        is_temporary: !creature.is_persistent,
        ..IceCreatureGadgetInfo::default()
    }
}

/// In their own world, gives a player's creatures of the scene their gadgets back.
fn scene_entered(world: &mut World, event: &TransferFinished) {
    let uid = event.uid;
    if world.resource::<WorldState>().owner != uid {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    clear_left_behind(world, uid, player);
    let data = world.resource::<GameData>().0.clone();
    if !data.gadget().ice_creatures.allows_scene(event.scene_id) {
        return;
    }

    let Some(scene) = world.get::<ScenePresence>(player).map(|at| at.scene) else {
        return;
    };
    respawn(world, uid, player, scene, event.scene_id);
    notify_all(world, uid, player);
}

/// Refunds what 0.1.11 saved although it should have gone with its builder.
fn clear_left_behind(world: &mut World, uid: Uid, player: Entity) {
    let standing = gadgets(world, uid);
    let left_behind: Vec<Guid> = built_by(world, player)
        .iter()
        .filter(|creature| !creature.is_persistent && !standing.contains_key(&creature.guid))
        .map(|creature| creature.guid)
        .collect();
    for guid in left_behind {
        take_down(world, uid, player, guid, true);
    }
}

fn respawn(world: &mut World, uid: Uid, player: Entity, scene: Entity, scene_id: SceneId) {
    let standing: BTreeSet<Guid> = gadgets(world, uid).into_keys().collect();
    let missing: Vec<BuiltCreature> = built_by(world, player)
        .iter()
        .filter(|creature| creature.scene == scene_id && !standing.contains(&creature.guid))
        .cloned()
        .collect();
    for creature in missing {
        if spawn(world, uid, scene, &creature, &BTreeMap::new()).is_err() {
            remove_built(world, player, creature.guid);
        }
    }
}

fn notify_all(world: &mut World, uid: Uid, player: Entity) {
    let gadgets = gadgets(world, uid);
    let infos = built_by(world, player).iter().map(|creature| {
        let gadget = gadgets.get(&creature.guid).copied();
        info(world, player, uid, creature, gadget)
    });
    let notify = IceCreatureAllGadgetInfoNotify {
        gadget_info_list: infos.collect(),
        uid: uid.0,
        ..IceCreatureAllGadgetInfoNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// A creature on moving ground or in a dungeon goes with its builder.
fn scene_left(world: &mut World, event: &LeftScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let leaving: Vec<Guid> = built_by(world, player)
        .iter()
        .filter(|creature| creature.scene == event.scene_id && !creature.is_persistent)
        .map(|creature| creature.guid)
        .collect();
    for guid in leaving {
        make_room(world, event.uid, player, guid);
    }
}

/// The melting itself refunds, or doesn't.
fn built_melted(world: &mut World, event: &BuiltIceMelted) {
    let built = event.0;
    if let Some(player) = world.resource::<PlayerIndex>().get(built.owner) {
        take_down(world, built.owner, player, built.guid, false);
    }
}

/// One a train or its own ability broke refunds too.
fn built_died(world: &mut World, event: &GadgetDied) {
    let gadget = entity_by_id(world, event.scene, event.entity_id);
    let Some(built) = gadget.and_then(|gadget| world.get::<PlayerBuilt>(gadget).copied()) else {
        return;
    };
    if let Some(player) = world.resource::<PlayerIndex>().get(built.owner) {
        take_down(world, built.owner, player, built.guid, true);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_feature_exploration::ice_creature::material;
    use open_shen_proto::Packet;
    use open_shen_resources::{
        ConstValueRow, ConstValues, GadgetRow, GadgetTables, IceCreatureAreaRow,
        IceCreatureGadgetRow, IceCreatureMiscRow, IceCreaturePrototypeRow, IceCreatureRow,
        IceCreatureTables, ItemTables, LuaCallType, ResourcePack, Table, TrueIceRow,
    };
    use open_shen_types::{ClientSeq, EntityId, LifeState};
    use open_shen_world_ability::ServerGlobalValues;
    use open_shen_world_ability::exec::lua::{AbilityLuaCall, UnscriptedLuaCall};
    use open_shen_world_scene::aoi::{PlayerView, ViewState};
    use open_shen_world_scene::enter::TransferReason;
    use open_shen_world_scene::entity::despawn_entities;
    use open_shen_world_scene::ids::AreaId;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::peer::Peer;
    use open_shen_world_scene::team::entities::TeamEntity;

    use super::*;
    use crate::coop::testing;

    const OWNER: Uid = Uid(1);
    const CUBE: GadgetId = GadgetId(73094010);
    const PROTOTYPE: GadgetId = GadgetId(73189001);
    const THUNDER: GadgetId = GadgetId(73094057);
    const AT: Vec3 = Vec3::new(10.0, 0.0, 10.0);

    struct Harness {
        registry: Arc<Registry>,
        world: World,
        player: Entity,
    }

    impl Harness {
        /// The owner in area 55 of the big world, with 100 material and 250 Kresnik energy.
        fn new() -> Self {
            let mut registrar = Registrar::new();
            registrar.add(open_shen_world_gadget::PLUGIN);
            registrar.add(open_shen_feature_exploration::PLUGIN);
            registrar.add(crate::seam::PLUGIN);
            let registry = Arc::new(registrar.finish().unwrap());
            let mut world = testing::world(&registry, OWNER);
            world.insert_resource(GameData(Arc::new(pack())));
            let player = testing::player(&mut world, &registry, OWNER, SceneKind::BigWorld);
            let area = CurrentArea {
                scene: SceneId(3),
                level1: AreaId(55),
                level2: AreaId(0),
            };
            world.entity_mut(player).insert(area);
            add_material(&mut world, player, 100);
            testing::sent(&mut world);

            Self { registry, world, player }
        }

        fn build(&mut self, is_persistent: bool, replaced: &[u64]) -> IceCreatureBuildRsp {
            let ctx = HandlerCtx {
                uid: OWNER,
                player: self.player,
                client_seq: ClientSeq::default(),
                sent_ms: None,
            };
            let req = IceCreatureBuildReq {
                gadget_id: CUBE.0,
                pos: Some(to_vector(AT)),
                rot: Some(to_vector(Vec3::default())),
                replaced_guid_list: replaced.to_vec(),
                is_temporary: !is_persistent,
                ..IceCreatureBuildReq::default()
            };

            on_build(&mut self.world, &ctx, req)
        }

        fn raise<E: Event>(&mut self, event: E) {
            emit(&mut self.world, event);
            settle(
                &mut self.world,
                self.registry.routes(),
                &mut self.registry.build_react(),
                SettleLimits::default(),
            );
        }

        fn standing(&mut self) -> Vec<Guid> {
            gadgets(&mut self.world, OWNER).into_keys().collect()
        }

        fn removed(&mut self) -> Vec<u64> {
            let sent = testing::sent(&mut self.world).into_iter();
            sent.filter_map(|(_, packet)| match packet {
                Packet::IceCreatureGadgetInfoRemoveNotify(notify) => Some(notify.gadget_info_list),
                _ => None,
            })
            .flatten()
            .map(|info| info.guid)
            .collect()
        }
    }

    fn pack() -> ResourcePack {
        let gadget = |id| GadgetRow { id, ..GadgetRow::default() };
        let creature = |id, gadget, energy, material| IceCreatureRow {
            id,
            gadget_id_list: vec![gadget],
            energy,
            material,
        };
        let limit = IceCreatureAreaRow { area_id: 55, creature_id: 2, max_num: 1 };
        let look = IceCreatureGadgetRow { gadget_id: CUBE, is_default_unlocked: true };
        let prototype = IceCreaturePrototypeRow { id: PROTOTYPE, gadget_id: THUNDER };
        let ice_creatures = IceCreatureTables {
            creatures: Table::from_rows(
                "creatures",
                vec![creature(2, CUBE, 25, 20), creature(9, THUNDER, 50, 25)],
            )
            .unwrap(),
            gadgets: Table::from_rows("looks", vec![look]).unwrap(),
            areas: vec![limit],
            misc: vec![IceCreatureMiscRow { scene_id_list: vec![SceneId(3)] }],
            prototypes: Table::from_rows("prototypes", vec![prototype]).unwrap(),
            ..IceCreatureTables::default()
        };
        let refund = TrueIceRow { gadget_id: CUBE, material: 20 };
        let consts = [
            ("CONST_VALUE_SNEZHNAYA_ICE_CREATURE_MATERIAL_LIMIT", "400"),
            ("CONST_VALUE_SNEZHNAYA_FRIGID_LIMIT", "100"),
            ("CONST_VALUE_SNEZHNAYA_ENERGY_LIMIT", "500"),
            ("CONST_VALUE_SNEZHNAYA_INIT_ENERGY", "0.5"),
            ("CONST_VALUE_SNEZHNAYA_FRIGID_GV", "SGV_SnezhnayaFrigid"),
            ("CONST_VALUE_SNEZHNAYA_ENERGY_GV", "SGV_SnezhnayaEnergy"),
        ];
        let consts = consts.map(|(name, value)| ConstValueRow {
            name: name.to_owned(),
            value: vec![value.to_owned()],
        });

        let mut pack = crate::runtime::testing::fixture_pack();
        pack.set_gadget(GadgetTables {
            gadgets: Table::from_rows("gadgets", [CUBE, PROTOTYPE].map(gadget).into()).unwrap(),
            true_ice: Table::from_rows("true ice", vec![refund]).unwrap(),
            ice_creatures,
            ..GadgetTables::default()
        });
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("consts", consts.into()).unwrap(),
            ..ItemTables::default()
        });

        pack
    }

    #[test]
    fn a_build_stands_where_asked_and_takes_its_cost() {
        let mut harness = Harness::new();

        let rsp = harness.build(true, &[]);

        let info = rsp.gadget_info.expect("built");
        let gadget = gadgets(&mut harness.world, OWNER)[&Guid(info.guid)];
        let id = harness.world.get::<InScene>(gadget).unwrap().id;
        assert_eq!((info.entity_id, info.area_id), (id.raw(), 55));
        assert_eq!(material(&harness.world, harness.player), 80);
        assert_eq!(held_snezhnaya_energy(&harness.world, harness.player), 225.0);
    }

    #[test]
    fn a_full_area_swaps_the_creature_that_gives_way_and_refunds_it() {
        let mut harness = Harness::new();
        let first = harness.build(true, &[]).gadget_info.unwrap().guid;

        let refused = harness.build(true, &[]);
        let second = harness.build(true, &[first]).gadget_info.unwrap().guid;

        let full = Retcode::ICE_CREATURE_AREA_BUILD_LIMIT_EXCEEDED;
        assert_eq!(refused.retcode, full.0);
        assert_eq!(harness.standing(), [Guid(second)]);
        assert_eq!(harness.removed(), [first]);
        assert_eq!(material(&harness.world, harness.player), 80);
    }

    #[test]
    fn a_creature_that_gives_way_is_shown_dead_before_it_leaves() {
        let mut harness = Harness::new();
        let built = harness.build(true, &[]).gadget_info.unwrap();
        let (guid, id) = (Guid(built.guid), built.entity_id);
        let gadget = gadgets(&mut harness.world, OWNER)[&guid];
        let view = PlayerView {
            scene: harness.world.get::<InScene>(gadget).map(|at| at.scene),
            state: ViewState::Active,
            visible: BTreeMap::from([(gadget, EntityId::from_raw(id))]),
            ..PlayerView::default()
        };
        harness.world.register_component::<Peer>();
        harness.world.entity_mut(harness.player).insert(view);

        make_room(&mut harness.world, OWNER, harness.player, guid);

        let sent = testing::sent(&mut harness.world);
        let died = sent.iter().position(|(_, packet)| {
            matches!(packet, Packet::LifeStateChangeNotify(told)
                if told.entity_id == id && told.life_state == LifeState::Dead.code())
        });
        let left = sent.iter().position(|(_, packet)| {
            matches!(packet, Packet::SceneEntityDisappearNotify(gone)
                if gone.entity_list == [id] && gone.disappear_type == VisionType::DIE)
        });
        assert!(died.is_some() && died < left, "{died:?} {left:?}");
    }

    #[test]
    fn a_melted_creature_is_forgotten_and_told_gone_once() {
        let mut harness = Harness::new();
        let guid = Guid(harness.build(true, &[]).gadget_info.unwrap().guid);
        let melted = BuiltIceMelted(PlayerBuilt { owner: OWNER, guid });

        harness.raise(melted);
        harness.raise(melted);

        assert!(built_by(&harness.world, harness.player).is_empty());
        assert_eq!(harness.removed(), [guid.0]);
        // The melting's own event refunds.
        assert_eq!(material(&harness.world, harness.player), 80);
    }

    #[test]
    fn a_persistent_creature_stands_again_as_its_builder_returns() {
        let mut harness = Harness::new();
        let info = harness.build(true, &[]).gadget_info.unwrap();
        assert!(!info.is_temporary);
        let guid = Guid(info.guid);
        let gadget = gadgets(&mut harness.world, OWNER)[&guid];
        harness.raise(LeftScene { uid: OWNER, scene_id: SceneId(3) });
        assert_eq!(harness.standing(), [guid]);
        despawn_entities(&mut harness.world, &[gadget], DIE);

        harness.raise(TransferFinished {
            uid: OWNER,
            scene_id: SceneId(3),
            reason: TransferReason::Login,
        });

        assert_eq!(harness.standing(), [guid]);
    }

    #[test]
    fn a_creature_on_moving_ground_goes_with_its_builder() {
        let mut harness = Harness::new();
        harness.build(false, &[]).gadget_info.unwrap();

        harness.raise(LeftScene { uid: OWNER, scene_id: SceneId(3) });

        assert_eq!(harness.standing(), []);
        assert_eq!(material(&harness.world, harness.player), 100);
    }

    #[test]
    fn a_creature_left_behind_by_an_older_save_goes_for_its_material() {
        let mut harness = Harness::new();
        let guid = harness.build(false, &[]).gadget_info.unwrap().guid;
        let gadget = gadgets(&mut harness.world, OWNER)[&Guid(guid)];
        despawn_entities(&mut harness.world, &[gadget], DIE);

        harness.raise(TransferFinished {
            uid: OWNER,
            scene_id: SceneId(3),
            reason: TransferReason::Login,
        });

        assert_eq!(harness.standing(), []);
        assert!(built_by(&harness.world, harness.player).is_empty());
        assert_eq!(material(&harness.world, harness.player), 100);
    }

    #[test]
    fn a_copied_blueprint_shows_on_the_team_until_its_owner_leaves() {
        let mut harness = Harness::new();
        let scene = harness
            .world
            .get::<ScenePresence>(harness.player)
            .unwrap()
            .scene;
        let team = harness.world.spawn(TeamEntity { owner: OWNER }).id();
        let spawn = GadgetSpawn {
            entity: None,
            scene,
            gadget_id: PROTOTYPE,
            pos: AT,
            rot: Vec3::default(),
            born: GadgetBornType::NONE,
            state: 0,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };
        let prototype = spawn_gadget(&mut harness.world, spawn).unwrap();
        let source_id = harness.world.get::<InScene>(prototype).unwrap().id;
        let shown = |harness: &Harness| {
            let values = harness.world.get::<ServerGlobalValues>(team).unwrap();
            ["0", "1"].map(|half| {
                let key = format!("SGV_TemporaryIceCreature_Unlock_ID_{half}");
                values.get(key_hash(&key)).unwrap()
            })
        };

        harness.raise(UnscriptedLuaCall(AbilityLuaCall {
            call_type: LuaCallType::FromGroup,
            scene,
            src: None,
            source_id,
            target_id: None,
            ability: None,
            source_group: None,
            function: "SLC_IceCreature_UnlockTemp".to_owned(),
            params: [0.0; 3],
            param_num: 0,
            param_table: BTreeMap::new(),
            call_param_list: Vec::new(),
            uid: Some(OWNER),
        }));

        // 73094057 is 1115 * 65536 + 21417.
        assert_eq!(shown(&harness), [21417.0, 1115.0]);
        harness.raise(LeftScene { uid: OWNER, scene_id: SceneId(3) });
        assert_eq!(shown(&harness), [0.0, 0.0]);
    }
}
