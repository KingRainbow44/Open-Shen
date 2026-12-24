//! What Nod-Krai's magnets, carried objects, stands and tied moon plants hold, as `SGV_` values.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_proto::game::{
    ability_mixin_ability_plugin_move_absorber_gadget as absorber, ability_mixin_absorb_throw,
    ability_mixin_absorb_throw_gadget as throw_gadget, ability_mixin_mixed_magnet as mixed,
    ability_mixin_single_magnet as single,
};
use open_shen_resources::{ConfigMixin, HoldSlotParams, MixinParams, key_hash};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::team::entities::TeamEntity;

use crate::exec::mixins::MixinSlot;
use crate::exec::{ExecCtx, ExecError};
use crate::invoke::resolve;
use crate::values::{ServerGlobalValues, dynamic_value, set_server_global_value};

const OCCUPY_TARGET: &str = "SGV_NK_SingleMag_OccupyTarget_";
const OCCUPY_MAGNET_ID: &str = "SGV_NK_SingleMag_OccupyMagnetID_";
const OCCUPY_AUTH: &str = "SGV_NK_SingleMag_OccupyAuth_";
/// On a moon plant's stand, followed by the stand's id.
const STAND_TARGET: &str = "SGV_Occupy_Target";

/// On a moon plant tied into a chain: the plant before it, that one's point and its own.
const LINK_TARGET: &str = "SGV_LunarisLink_LastLinkTarget";
const LINK_TARGET_POINT: &str = "SGV_LunarisLink_LastLinkPoint_Index";
const LINK_OWN_POINT: &str = "SGV_LunarisLink_SelfLinkPoint_Index";
/// More than any chain, whose plants have 20 points at most.
const MAX_LINKS: usize = 64;

const LUNARIS_TAG: &str = "LunarisThrow";
const LUNARIS_CARRY: CarryKeys = CarryKeys {
    team: "SGV_CODE_AbsorbThrow_Interact_Target",
    object: "SGV_CODE_AbsorbThrow_Interact_Target",
};
const MAGNET_CARRY: CarryKeys = CarryKeys {
    team: "SGV_NK_MixMagAbsorbSkillAbsorbInteractTarget",
    object: "SGV_NK_MixMag_AbsorbInteractor",
};

/// The client value naming the magnet a push or pull is aimed at.
const SCANNED_MAGNET: &str = "ScanSingleMagnetID";
const FIRST_MAGNET: u32 = 1;
/// The magnet id of a carried object and of a team, which have none.
const NO_MAGNET: u32 = 0;

/// `team` names what the team carries, `object` which team carries it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CarryKeys {
    team: &'static str,
    object: &'static str,
}

impl CarryKeys {
    fn of(tag: &str) -> Self {
        match tag {
            LUNARIS_TAG => LUNARIS_CARRY,
            _ => MAGNET_CARRY,
        }
    }
}

/// One hold of a gadget, by the id its config gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Magnet {
    entity: Entity,
    id: u32,
}

/// What a magnet holds, all 0 for nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Occupant {
    entity_id: u32,
    magnet_id: u32,
    /// At 1 the holder's client lets go once the other leaves its field.
    auth: f32,
}

impl Occupant {
    /// At auth 1 the client drops these at once, its range check knows only magnets.
    const fn without_magnet(entity_id: u32) -> Self {
        Self { entity_id, magnet_id: NO_MAGNET, auth: 0.0 }
    }
}

impl Magnet {
    fn occupant(self, world: &World) -> Occupant {
        let Self { entity, id } = self;

        Occupant {
            entity_id: read_entity_id(world, entity, &format!("{OCCUPY_TARGET}{id}")),
            magnet_id: read_value(world, entity, &format!("{OCCUPY_MAGNET_ID}{id}")) as u32,
            auth: read_value(world, entity, &format!("{OCCUPY_AUTH}{id}")),
        }
    }

    fn set_occupant(self, world: &mut World, occupant: Occupant) {
        let Self { entity, id } = self;
        let Occupant { entity_id, magnet_id, auth } = occupant;
        write_entity_id(world, entity, &format!("{OCCUPY_TARGET}{id}"), entity_id);
        write_value(
            world,
            entity,
            &format!("{OCCUPY_MAGNET_ID}{id}"),
            magnet_id as f32,
        );
        write_value(world, entity, &format!("{OCCUPY_AUTH}{id}"), auth);
    }

    /// Holds `occupant`, freeing the magnet that was held before.
    fn take(self, world: &mut World, occupant: Occupant) {
        let former = self.occupant(world);
        if former.entity_id != occupant.entity_id {
            let own_id = id_of(world, self.entity);
            release_far_end(
                world,
                self.entity,
                former.entity_id,
                former.magnet_id,
                own_id,
            );
        }

        self.set_occupant(world, occupant);
    }

    /// Lets go of `entity_id`, if that is what it holds.
    fn release(self, world: &mut World, entity_id: u32) {
        if self.occupant(world).entity_id == entity_id {
            self.set_occupant(world, Occupant::default());
        }
    }
}

/// A magnet's client paired it with another magnet, or let that one go.
pub(super) fn single_magnet(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let slot = hold_slot(mixin)?;
    let AbilityData::AbilityMixinSingleMagnet(payload) = ctx.payload else {
        return Ok(());
    };

    let own = Magnet { entity: ctx.entity, id: slot.id };
    match &payload.op {
        Some(single::Op::PairOp(op)) => {
            if let Some(entity) = neighbour(world, own.entity, op.target_entity_id) {
                pair(world, own, Magnet { entity, id: op.target_magnet_id });
            }
        }
        Some(single::Op::UnpairOp(op)) => {
            let own_id = id_of(world, own.entity);
            let (entity_id, magnet_id) = (op.target_entity_id, op.target_magnet_id);
            own.release(world, entity_id);
            release_far_end(world, own.entity, entity_id, magnet_id, own_id);
        }
        None => {}
    }

    Ok(())
}

/// A carried object stuck to a magnet, or came off it.
pub(super) fn mixed_magnet(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let AbilityData::AbilityMixinMixedMagnet(payload) = ctx.payload else {
        return Ok(());
    };

    let object = ctx.entity;
    let object_id = id_of(world, object);
    match &payload.op {
        Some(mixed::Op::PairOp(op)) => {
            if let Some(entity) = neighbour(world, object, op.target_entity_id) {
                let magnet = Magnet { entity, id: op.target_magnet_id };
                magnet.take(world, Occupant::without_magnet(object_id));
            }
        }
        Some(mixed::Op::UnpairOp(op)) => {
            let (magnet_entity, magnet_id) = (op.target_entity_id, op.target_magnet_id);
            release_far_end(world, object, magnet_entity, magnet_id, object_id);
        }
        None => {}
    }

    Ok(())
}

/// A team picked an object up, or threw it.
pub(super) fn absorb_throw(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let MixinParams::Carry(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };

    let AbilityData::AbilityMixinAbsorbThrow(payload) = ctx.payload else {
        return Ok(());
    };

    let team = ctx.entity;
    match &payload.op {
        Some(ability_mixin_absorb_throw::Op::AbsorbOp(op)) => {
            if let Some(object) = neighbour(world, team, op.entity_id) {
                pick_up(world, team, object, &params.tag);
            }
        }
        Some(ability_mixin_absorb_throw::Op::ThrowOp(_)) => {
            stop_carrying(world, team, &params.tag);
        }
        None => {}
    }

    Ok(())
}

/// A thrown moon plant landed on a stand, or left it.
pub(super) fn absorb_throw_gadget(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let AbilityData::AbilityMixinAbsorbThrowGadget(payload) = ctx.payload else {
        return Ok(());
    };

    let plant = ctx.entity;
    match &payload.op {
        Some(throw_gadget::Op::PairOp(op)) => {
            let plant_id = id_of(world, plant);
            if let Some(stand) = neighbour(world, plant, op.target_entity_id) {
                write_entity_id(world, stand, &stand_key(op.peer_id), plant_id);
            }
        }
        Some(throw_gadget::Op::UnpairOp(op)) => {
            let plant_id = id_of(world, plant);
            if let Some(stand) = neighbour(world, plant, op.target_entity_id) {
                forget_entity_id(world, stand, &stand_key(op.peer_id), plant_id);
            }
        }
        None => {}
    }

    Ok(())
}

/// A stand let its moon plant go.
pub(super) fn plugin_move_absorber(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let slot = hold_slot(mixin)?;
    let AbilityData::AbilityMixinAbilityPluginMoveAbsorberGadget(payload) = ctx.payload else {
        return Ok(());
    };

    if let Some(absorber::Op::UnpairOp(op)) = &payload.op {
        forget_entity_id(world, ctx.entity, &stand_key(slot.id), op.target_entity_id);
    }

    Ok(())
}

/// A client tied moon plants into a chain, or cut one: the first and a cut one follow nothing.
pub(super) fn lunaris_link(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let AbilityData::AbilityMixinLunarisLinkManager(payload) = ctx.payload else {
        return Ok(());
    };
    if payload.link_info_list.len() > MAX_LINKS {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    }

    for link in &payload.link_info_list {
        let Some(plant) = neighbour(world, ctx.entity, link.source_entity_id) else {
            continue;
        };
        let (own_point, last_point) = (link.source_point_index, link.last_point_index);
        write_value(world, plant, LINK_OWN_POINT, own_point as f32);
        write_entity_id(world, plant, LINK_TARGET, link.last_entity_id);
        write_value(world, plant, LINK_TARGET_POINT, last_point as f32);
    }

    Ok(())
}

/// Ends a carry from either end: the team's, or the carried object's.
pub(crate) fn stop_carrying(world: &mut World, end: Entity, tag: &str) {
    let keys = CarryKeys::of(tag);
    let (own_key, other_key) = match world.get::<TeamEntity>(end) {
        Some(_) => (keys.team, keys.object),
        None => (keys.object, keys.team),
    };

    let (own_id, held) = (id_of(world, end), read_entity_id(world, end, own_key));
    write_entity_id(world, end, own_key, 0);
    if let Some(other) = neighbour(world, end, held) {
        forget_entity_id(world, other, other_key, own_id);
    }
}

fn pick_up(world: &mut World, team: Entity, object: Entity, tag: &str) {
    let keys = CarryKeys::of(tag);
    let (team_id, object_id) = (id_of(world, team), id_of(world, object));
    if read_entity_id(world, team, keys.team) == object_id {
        return;
    }

    stop_carrying(world, team, tag);
    stop_carrying(world, object, tag);

    write_entity_id(world, team, keys.team, object_id);
    write_entity_id(world, object, keys.object, team_id);
}

/// The player's team pushes or pulls a magnet.
///
/// The magnet's client lets the team go again after about a second.
pub(crate) fn hold_by_team(world: &mut World, team: Entity, gadget: Entity) {
    let key = key_hash(SCANNED_MAGNET);
    let scanned = dynamic_value(world, team, key).or_else(|| dynamic_value(world, gadget, key));
    let id = scanned.map_or(FIRST_MAGNET, |id| id as u32);

    let magnet = Magnet { entity: gadget, id };
    let held = magnet.occupant(world).entity_id;
    if neighbour(world, gadget, held).is_none() {
        let team_id = id_of(world, team);
        magnet.take(world, Occupant::without_magnet(team_id));
    }
}

/// Makes two magnets hold each other.
fn pair(world: &mut World, own: Magnet, other: Magnet) {
    let (own_id, other_id) = (id_of(world, own.entity), id_of(world, other.entity));
    if other.id == NO_MAGNET {
        own.take(world, Occupant::without_magnet(other_id));
        return;
    }

    own.take(
        world,
        Occupant {
            entity_id: other_id,
            magnet_id: other.id,
            auth: 1.0,
        },
    );
    other.take(
        world,
        Occupant { entity_id: own_id, magnet_id: own.id, auth: 0.0 },
    );
}

/// Has the other end of a hold let go of `own_id`.
///
/// It may be gone already, or have no magnet.
fn release_far_end(world: &mut World, near: Entity, entity_id: u32, magnet_id: u32, own_id: u32) {
    if magnet_id == NO_MAGNET {
        return;
    }

    if let Some(entity) = neighbour(world, near, entity_id) {
        Magnet { entity, id: magnet_id }.release(world, own_id);
    }
}

fn hold_slot(mixin: &ConfigMixin) -> Result<HoldSlotParams, ExecError> {
    match mixin.params {
        MixinParams::HoldSlot(params) => Ok(params),
        _ => Err(ExecError::Invalid(mixin.type_name.clone())),
    }
}

fn stand_key(id: u32) -> String {
    format!("{STAND_TARGET}{id}")
}

fn id_of(world: &World, entity: Entity) -> u32 {
    world.get::<InScene>(entity).map_or(0, |at| at.id.raw())
}

fn neighbour(world: &World, of: Entity, entity_id: u32) -> Option<Entity> {
    let scene = world.get::<InScene>(of)?.scene;

    resolve(world, scene, entity_id)
}

fn read_value(world: &World, entity: Entity, key: &str) -> f32 {
    world
        .get::<ServerGlobalValues>(entity)
        .and_then(|values| values.get(key_hash(key)))
        .unwrap_or(0.0)
}

/// Sends nothing for a value the clients already have.
fn write_value(world: &mut World, entity: Entity, key: &str, value: f32) {
    if read_value(world, entity, key) != value {
        set_server_global_value(world, entity, key, value);
    }
}

fn read_entity_id(world: &World, entity: Entity, key: &str) -> u32 {
    let half = |index: u32| read_value(world, entity, &format!("{key}_{index}")) as u32;

    half(0) | half(1) << 16
}

/// `<key>_0` is the id's low 16 bits, `<key>_1` its high 16.
fn write_entity_id(world: &mut World, entity: Entity, key: &str, entity_id: u32) {
    // Order matters: the client's abilities wait for '_1' and then read both.
    for (index, half) in [(0, entity_id & 0xFFFF), (1, entity_id >> 16)] {
        write_value(world, entity, &format!("{key}_{index}"), half as f32);
    }
}

/// Clears `key` only while it names `entity_id`.
fn forget_entity_id(world: &mut World, entity: Entity, key: &str, entity_id: u32) {
    if read_entity_id(world, entity, key) == entity_id {
        write_entity_id(world, entity, key, 0);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        AbilityInvocationsNotify, AbilityMixinAbilityPluginMoveAbsorberGadget,
        AbilityMixinAbsorbThrow, AbilityMixinAbsorbThrowGadget, AbilityMixinLunarisLinkManager,
        AbilityMixinMixedMagnet, AbilityMixinSingleMagnet, ServerGlobalValueChangeNotify,
        ability_mixin_lunaris_link_manager as lunaris,
    };
    use open_shen_proto::{MessageKind, Version};
    use open_shen_resources::{CarryParams, LocalId, MixinKind, Site};

    use super::*;
    use crate::exec::testing::{Stage, mixin};
    use crate::testing::OWNER;
    use crate::values::set_dynamic_value;

    const SITE: LocalId = LocalId::AbilityMixin { mixin: 0, config: 0, action: 0 };

    struct Holds {
        stage: Stage,
        scene: Entity,
    }

    impl Holds {
        fn new() -> Self {
            let stage = Stage::new(&[]);
            let world = &stage.harness.world;
            let scene = world.get::<InScene>(stage.avatar).unwrap().scene;

            Self { stage, scene }
        }

        fn thing(&mut self) -> Entity {
            self.stage.harness.monster(self.scene, OWNER)
        }

        fn id(&self, entity: Entity) -> u32 {
            self.stage.harness.entity_id(entity)
        }

        fn send(&mut self, from: Entity, site: Site, payload: AbilityData) {
            let ability = self.stage.ability(from, vec![(SITE, site)], &[]);
            self.stage.invoke(from, ability, SITE, None, payload);
        }

        fn magnet_op(&mut self, from: Entity, id: u32, op: single::Op) {
            let payload = AbilityMixinSingleMagnet {
                op: Some(op),
                ..AbilityMixinSingleMagnet::default()
            };
            self.send(
                from,
                slot(MixinKind::SingleMagnet, id),
                AbilityData::AbilityMixinSingleMagnet(payload),
            );
        }

        fn pair(&mut self, from: Entity, id: u32, to: Entity, to_id: u32) {
            let op = single::PairOp {
                target_entity_id: self.id(to),
                target_magnet_id: to_id,
                ..single::PairOp::default()
            };
            self.magnet_op(from, id, single::Op::PairOp(op));
        }

        fn unpair(&mut self, from: Entity, id: u32, entity_id: u32, to_id: u32) {
            let op = single::UnpairOp {
                target_entity_id: entity_id,
                target_magnet_id: to_id,
                ..single::UnpairOp::default()
            };
            self.magnet_op(from, id, single::Op::UnpairOp(op));
        }

        fn object_op(&mut self, object: Entity, op: mixed::Op) {
            let payload =
                AbilityMixinMixedMagnet { op: Some(op), ..AbilityMixinMixedMagnet::default() };
            self.send(
                object,
                mixin(MixinKind::MixedMagnet, MixinParams::None),
                AbilityData::AbilityMixinMixedMagnet(payload),
            );
        }

        fn carry_op(&mut self, team: Entity, tag: &str, op: ability_mixin_absorb_throw::Op) {
            let params = CarryParams { tag: tag.to_owned() };
            let payload =
                AbilityMixinAbsorbThrow { op: Some(op), ..AbilityMixinAbsorbThrow::default() };
            self.send(
                team,
                mixin(MixinKind::AbsorbThrow, MixinParams::Carry(params)),
                AbilityData::AbilityMixinAbsorbThrow(payload),
            );
        }

        fn absorb(&mut self, team: Entity, tag: &str, object: Entity) {
            let op = ability_mixin_absorb_throw::AbsorbOp {
                entity_id: self.id(object),
                ..ability_mixin_absorb_throw::AbsorbOp::default()
            };
            self.carry_op(team, tag, ability_mixin_absorb_throw::Op::AbsorbOp(op));
        }

        fn throw(&mut self, team: Entity, tag: &str, object: Entity) {
            let op = ability_mixin_absorb_throw::ThrowOp {
                entity_id: self.id(object),
                ..ability_mixin_absorb_throw::ThrowOp::default()
            };
            self.carry_op(team, tag, ability_mixin_absorb_throw::Op::ThrowOp(op));
        }

        fn link(&mut self, manager: Entity, links: Vec<lunaris::LinkInfo>) {
            let payload = AbilityMixinLunarisLinkManager {
                link_info_list: links,
                ..AbilityMixinLunarisLinkManager::default()
            };
            self.send(
                manager,
                mixin(MixinKind::LunarisLinkManager, MixinParams::None),
                AbilityData::AbilityMixinLunarisLinkManager(payload),
            );
        }

        /// The plant before `plant` in its chain, that one's point and its own.
        fn linked(&self, plant: Entity) -> (u32, f32, f32) {
            let world = &self.stage.harness.world;

            (
                read_entity_id(world, plant, LINK_TARGET),
                read_value(world, plant, LINK_TARGET_POINT),
                read_value(world, plant, LINK_OWN_POINT),
            )
        }

        fn held(&self, entity: Entity, key: &str) -> u32 {
            read_entity_id(&self.stage.harness.world, entity, key)
        }

        fn occupant(&self, entity: Entity, id: u32) -> Occupant {
            Magnet { entity, id }.occupant(&self.stage.harness.world)
        }
    }

    fn slot(kind: MixinKind, id: u32) -> Site {
        mixin(kind, MixinParams::HoldSlot(HoldSlotParams { id }))
    }

    fn first_link(id: u32) -> lunaris::LinkInfo {
        lunaris::LinkInfo {
            source_entity_id: id,
            source_point_index: 2,
            ..lunaris::LinkInfo::default()
        }
    }

    fn link_after(last_id: u32, id: u32) -> lunaris::LinkInfo {
        lunaris::LinkInfo {
            source_point_index: 16,
            last_entity_id: last_id,
            last_point_index: 8,
            ..first_link(id)
        }
    }

    #[test]
    fn a_tied_moon_plant_names_the_one_before_it_until_it_is_cut() {
        let mut holds = Holds::new();
        let (manager, first, second) = (holds.thing(), holds.thing(), holds.thing());
        let (first_id, second_id) = (holds.id(first), holds.id(second));

        holds.link(
            manager,
            vec![first_link(first_id), link_after(first_id, second_id)],
        );
        assert_eq!(holds.linked(first), (0, 0.0, 2.0));
        assert_eq!(holds.linked(second), (first_id, 8.0, 16.0));

        holds.link(manager, vec![first_link(second_id)]);
        assert_eq!(holds.linked(second), (0, 0.0, 2.0));
    }

    /// One `uint32` field as it stands on the wire.
    fn field(tag: u8, mut value: u32) -> Vec<u8> {
        let mut bytes = vec![tag << 3];
        while value > 0x7F {
            bytes.push(value as u8 | 0x80);
            value >>= 7;
        }
        bytes.push(value as u8);

        bytes
    }

    fn nested(tag: u8, content: &[u8]) -> Vec<u8> {
        let len = u8::try_from(content.len()).unwrap();

        [&[tag << 3 | 2, len], content].concat()
    }

    #[test]
    fn a_7_3_link_names_the_plant_before_it_not_the_one_after() {
        let mut holds = Holds::new();
        let (manager, before) = (holds.thing(), holds.thing());
        let (plant, after) = (holds.thing(), holds.thing());
        let link = [
            field(5, holds.id(plant)),
            field(1, 16),
            field(11, holds.id(before)),
            field(8, 6),
            field(12, holds.id(after)),
            field(15, 4),
        ];
        let links = [nested(9, &link.concat()), field(2, 2)].concat();
        let entry = [field(7, 157), nested(14, &links)].concat();

        let kind = MessageKind::AbilityInvocationsNotify;
        let cmd_id = Version::V73.cmd_id(kind).unwrap();
        let packet = Version::V73.decode(cmd_id, &nested(12, &entry)).unwrap();
        let mut notify = AbilityInvocationsNotify::try_from(packet).unwrap();
        let payload = notify.invokes.remove(0).ability_data;
        let site = mixin(MixinKind::LunarisLinkManager, MixinParams::None);
        holds.send(manager, site, payload);

        assert_eq!(holds.linked(plant), (holds.id(before), 6.0, 16.0));
    }

    #[test]
    fn a_chain_past_the_limit_ties_nothing() {
        let mut holds = Holds::new();
        let (first, second) = (holds.thing(), holds.thing());
        let link = link_after(holds.id(first), holds.id(second));

        holds.link(first, vec![link; MAX_LINKS + 1]);

        assert_eq!(holds.linked(second), (0, 0.0, 0.0));
    }

    #[test]
    fn a_pair_of_magnets_name_each_other_and_only_the_sender_watches_the_range() {
        let mut holds = Holds::new();
        let (own, other) = (holds.thing(), holds.thing());

        holds.pair(own, 2, other, 1);

        let expected = Occupant {
            entity_id: holds.id(other),
            magnet_id: 1,
            auth: 1.0,
        };
        assert_eq!(holds.occupant(own, 2), expected);
        let mirrored = Occupant { entity_id: holds.id(own), magnet_id: 2, auth: 0.0 };
        assert_eq!(holds.occupant(other, 1), mirrored);
    }

    #[test]
    fn a_held_id_goes_out_as_two_halves_with_the_high_one_last() {
        let mut holds = Holds::new();
        let (own, other) = (holds.thing(), holds.thing());
        let (own_id, other_id) = (holds.id(own), holds.id(other));

        holds.pair(own, 1, other, 1);

        let halves = ["_0", "_1"].map(|half| key_hash(&format!("{OCCUPY_TARGET}1{half}")).0.0);
        let sent: Vec<(u32, f32)> = holds
            .stage
            .harness
            .sent::<ServerGlobalValueChangeNotify>()
            .into_iter()
            .map(|(_, notify)| notify)
            .filter(|notify| notify.entity_id == own_id && halves.contains(&notify.key_hash))
            .map(|notify| (notify.key_hash, notify.value))
            .collect();
        let (low, high) = ((other_id & 0xFFFF) as f32, (other_id >> 16) as f32);
        assert_eq!(sent, [(halves[0], low), (halves[1], high)]);
    }

    #[test]
    fn letting_go_empties_both_magnets() {
        let mut holds = Holds::new();
        let (own, other) = (holds.thing(), holds.thing());
        holds.pair(own, 1, other, 3);

        let other_id = holds.id(other);
        holds.unpair(own, 1, other_id, 3);

        assert_eq!(holds.occupant(own, 1), Occupant::default());
        assert_eq!(holds.occupant(other, 3), Occupant::default());
    }

    #[test]
    fn a_magnet_lets_go_of_an_entity_that_is_gone() {
        let mut holds = Holds::new();
        let (own, other) = (holds.thing(), holds.thing());
        let other_id = holds.id(other);
        holds.pair(own, 1, other, 1);

        holds.stage.harness.world.despawn(other);
        holds.unpair(own, 1, other_id, 1);

        assert_eq!(holds.occupant(own, 1), Occupant::default());
    }

    #[test]
    fn a_new_pair_frees_the_former_partner() {
        let mut holds = Holds::new();
        let (own, former, next) = (holds.thing(), holds.thing(), holds.thing());
        holds.pair(own, 1, former, 1);

        holds.pair(own, 1, next, 1);

        assert_eq!(holds.occupant(former, 1), Occupant::default());
        assert_eq!(holds.occupant(own, 1).entity_id, holds.id(next));
        assert_eq!(holds.occupant(next, 1).entity_id, holds.id(own));
    }

    #[test]
    fn a_carried_object_sticks_to_a_magnet_until_it_comes_off() {
        let mut holds = Holds::new();
        let (object, magnet) = (holds.thing(), holds.thing());
        let (object_id, magnet_id) = (holds.id(object), holds.id(magnet));
        let on = mixed::PairOp {
            target_entity_id: magnet_id,
            target_magnet_id: 2,
            ..mixed::PairOp::default()
        };

        holds.object_op(object, mixed::Op::PairOp(on));

        assert_eq!(
            holds.occupant(magnet, 2),
            Occupant::without_magnet(object_id)
        );

        let off = mixed::UnpairOp {
            target_entity_id: magnet_id,
            target_magnet_id: 2,
            ..mixed::UnpairOp::default()
        };
        holds.object_op(object, mixed::Op::UnpairOp(off));

        assert_eq!(holds.occupant(magnet, 2), Occupant::default());
    }

    #[test]
    fn a_push_holds_the_scanned_magnet_until_its_client_lets_go() {
        let mut holds = Holds::new();
        let team = holds.stage.harness.team_entity(OWNER, holds.scene);
        let (stone, team_id) = (holds.thing(), holds.id(team));
        let world = &mut holds.stage.harness.world;
        set_dynamic_value(world, team, key_hash(SCANNED_MAGNET), 3.0);

        hold_by_team(world, team, stone);
        assert_eq!(holds.occupant(stone, 3), Occupant::without_magnet(team_id));

        holds.unpair(stone, 3, team_id, NO_MAGNET);
        assert_eq!(holds.occupant(stone, 3), Occupant::default());
    }

    #[test]
    fn a_push_leaves_a_magnet_that_holds_something_alone() {
        let mut holds = Holds::new();
        let team = holds.stage.harness.team_entity(OWNER, holds.scene);
        let (own, other) = (holds.thing(), holds.thing());
        holds.pair(own, FIRST_MAGNET, other, 1);

        hold_by_team(&mut holds.stage.harness.world, team, own);

        assert_eq!(holds.occupant(own, FIRST_MAGNET).entity_id, holds.id(other));
    }

    #[test]
    fn a_team_and_what_it_carries_name_each_other_until_the_throw() {
        for (tag, keys) in [("", MAGNET_CARRY), (LUNARIS_TAG, LUNARIS_CARRY)] {
            let mut holds = Holds::new();
            let (team, object) = (
                holds.stage.harness.team_entity(OWNER, holds.scene),
                holds.thing(),
            );

            holds.absorb(team, tag, object);
            assert_eq!(holds.held(team, keys.team), holds.id(object));
            assert_eq!(holds.held(object, keys.object), holds.id(team));

            holds.throw(team, tag, object);
            assert_eq!(holds.held(team, keys.team), 0);
            assert_eq!(holds.held(object, keys.object), 0);
        }
    }

    #[test]
    fn picking_up_another_object_drops_the_first() {
        let mut holds = Holds::new();
        let team = holds.stage.harness.team_entity(OWNER, holds.scene);
        let (first, second) = (holds.thing(), holds.thing());
        holds.absorb(team, "", first);

        holds.absorb(team, "", second);

        assert_eq!(holds.held(first, MAGNET_CARRY.object), 0);
        assert_eq!(holds.held(team, MAGNET_CARRY.team), holds.id(second));
    }

    #[test]
    fn a_carry_ends_from_the_object_as_well() {
        let mut holds = Holds::new();
        let team = holds.stage.harness.team_entity(OWNER, holds.scene);
        let object = holds.thing();
        holds.absorb(team, LUNARIS_TAG, object);

        stop_carrying(&mut holds.stage.harness.world, object, LUNARIS_TAG);

        assert_eq!(holds.held(team, LUNARIS_CARRY.team), 0);
        assert_eq!(holds.held(object, LUNARIS_CARRY.object), 0);
    }

    #[test]
    fn a_stand_holds_a_moon_plant_until_either_lets_go() {
        let mut holds = Holds::new();
        let (plant, stand) = (holds.thing(), holds.thing());
        let (plant_id, stand_id) = (holds.id(plant), holds.id(stand));
        let land = |holds: &mut Holds, op: throw_gadget::Op| {
            let payload = AbilityMixinAbsorbThrowGadget {
                op: Some(op),
                ..AbilityMixinAbsorbThrowGadget::default()
            };
            holds.send(
                plant,
                mixin(MixinKind::AbsorbThrowGadget, MixinParams::None),
                AbilityData::AbilityMixinAbsorbThrowGadget(payload),
            );
        };
        let on = throw_gadget::Op::PairOp(throw_gadget::PairOp {
            target_entity_id: stand_id,
            peer_id: 2,
            ..throw_gadget::PairOp::default()
        });
        let off = throw_gadget::Op::UnpairOp(throw_gadget::UnpairOp {
            target_entity_id: stand_id,
            peer_id: 2,
            ..throw_gadget::UnpairOp::default()
        });

        land(&mut holds, on.clone());
        assert_eq!(holds.held(stand, "SGV_Occupy_Target2"), plant_id);
        land(&mut holds, off);
        assert_eq!(holds.held(stand, "SGV_Occupy_Target2"), 0);

        land(&mut holds, on);
        let op = absorber::UnpairOp {
            target_entity_id: plant_id,
            ..absorber::UnpairOp::default()
        };
        let payload = AbilityMixinAbilityPluginMoveAbsorberGadget {
            op: Some(absorber::Op::UnpairOp(op)),
            ..AbilityMixinAbilityPluginMoveAbsorberGadget::default()
        };
        holds.send(
            stand,
            slot(MixinKind::PluginMoveAbsorberGadget, 2),
            AbilityData::AbilityMixinAbilityPluginMoveAbsorberGadget(payload),
        );
        assert_eq!(holds.held(stand, "SGV_Occupy_Target2"), 0);
    }
}
