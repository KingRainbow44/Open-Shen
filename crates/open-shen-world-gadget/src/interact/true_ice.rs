//! Snezhnaya's True Ice, which the ice creature skill melts.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::IceCreatureDestroyReq;
use open_shen_resources::{ActionParams, ConfigAction, KillSelfParams};
use open_shen_types::{EntityId, Guid, LifeState, Uid};
use open_shen_world_ability::{ExecCtx, ExecError};
use open_shen_world_combat::Life;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use tracing::debug;

use crate::ability::kill_self::kill_now;
use crate::chest::ChestOpened;
use crate::gadget::Gadget;
use crate::interact::{visible_gadget, within_reach};

/// The ice creature material a player's melting gives back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrueIceRefunded {
    pub player: Entity,
    pub material: u32,
}

impl Event for TrueIceRefunded {}

/// On a gadget a player built from True Ice.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerBuilt {
    pub owner: Uid,
    pub guid: Guid,
}

/// Its builder melted a built gadget. Raised before the gadget dies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltIceMelted(pub PlayerBuilt);

impl Event for BuiltIceMelted {}

/// Does the player hold what melts True Ice?
#[derive(Resource, Clone, Copy)]
pub struct TrueIceSkill(pub fn(&World, Entity) -> bool);

impl Default for TrueIceSkill {
    fn default() -> Self {
        Self(|_, _| true)
    }
}

/// The `KillTrueIceGadget` ability action, how the 7.3 skill melts one gadget it aims at.
pub(crate) fn kill_true_ice(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::KillTrueIceGadget(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let player = ctx
        .sender
        .and_then(|uid| world.resource::<PlayerIndex>().get(uid));
    let (Some(player), Some(id)) = (player, world.get::<InScene>(ctx.target).map(|at| at.id))
    else {
        return Ok(());
    };
    if within_reach(world, player, ctx.target).is_ok() {
        melt(world, player, id, params.is_refund_material);
    }

    Ok(())
}

/// `IceCreatureDestroyReq`, sent by `TryDestoryIceCreature` and by the map page.
pub(crate) fn on_destroy(world: &mut World, ctx: &HandlerCtx, req: IceCreatureDestroyReq) {
    let player = ctx.player;
    // One listed twice melts once: its death can still be queued when we reach it again.
    let ids: BTreeSet<u32> = req.entity_id_list.into_iter().collect();
    for id in ids {
        melt(
            world,
            player,
            EntityId::from_raw(id),
            req.is_refund_material,
        );
    }
}

/// Kills the True Ice gadget, so its group hears it die, and refunds it once.
fn melt(world: &mut World, player: Entity, id: EntityId, is_refund_material: bool) {
    let TrueIceSkill(has_skill) = *world.resource::<TrueIceSkill>();
    let ice = true_ice(world, player, id).filter(|_| has_skill(world, player));
    let Some((ice, material)) = ice else {
        return debug!("{player}: {id:?} is no True Ice they can melt");
    };

    if let Some(built) = world.get::<PlayerBuilt>(ice).copied() {
        emit(world, BuiltIceMelted(built));
    }

    kill_now(world, ice, &KillSelfParams::default());
    if is_refund_material && material > 0 {
        emit(world, TrueIceRefunded { player, material });
    }
}

/// A frozen chest is opened, not melted, and refunds its row to whoever opened it.
pub(crate) fn on_chest_opened(world: &mut World, event: &ChestOpened) {
    let data = &world.resource::<GameData>().0;
    let material = data
        .gadget()
        .true_ice
        .get(event.gadget_id)
        .map_or(0, |row| row.material);
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    if material > 0 {
        emit(world, TrueIceRefunded { player, material });
    }
}

/// The gadget and the material it gives back, for True Ice the player sees.
fn true_ice(world: &World, player: Entity, id: EntityId) -> Option<(Entity, u32)> {
    let gadget = visible_gadget(world, player, id).or_else(|| own_built(world, player, id))?;
    let gadget_id = world.get::<Gadget>(gadget)?.gadget_id;
    let built = world.get::<PlayerBuilt>(gadget);
    if built
        .is_some_and(|built| world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(built.owner))
    {
        return None;
    }
    let life = world.get::<Life>(gadget);
    if life.is_some_and(|life| life.state != LifeState::Alive) {
        return None;
    }

    let row = world
        .resource::<GameData>()
        .0
        .gadget()
        .true_ice
        .get(gadget_id)?;

    Some((gadget, row.material))
}

/// The map melts what its player built anywhere in the scene.
fn own_built(world: &World, player: Entity, id: EntityId) -> Option<Entity> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    let uid = world.get::<PlayerUid>(player)?.0;
    let gadget = entity_by_id(world, scene, id)?;
    let built = world.get::<PlayerBuilt>(gadget)?;

    (built.owner == uid).then_some(gadget)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, ActionTarget, ConfigTypeName, KillTrueIceGadgetParams};
    use open_shen_types::{ConfigId, GroupId, Vec3};
    use open_shen_world_ability::InstancedAbilityId;

    use super::*;
    use crate::testing::{CRATE, Harness, ICE_MATERIAL, OWNER, PLAIN};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn melt_by_request(harness: &mut Harness, gadgets: &[Entity], is_refund_material: bool) {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            client_seq: Default::default(),
            sent_ms: None,
        };
        let req = IceCreatureDestroyReq {
            entity_id_list: gadgets
                .iter()
                .map(|&gadget| harness.entity_id(gadget).raw())
                .collect(),
            is_refund_material,
            ..IceCreatureDestroyReq::default()
        };

        on_destroy(&mut harness.world, &ctx, req);
        harness.settle();
    }

    /// A `CRATE`, True Ice in the test pack, and a gadget that isn't.
    fn loaded() -> (Harness, Entity, Entity, Entity) {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {CRATE}, \
               pos = {{ x = 150, y = 0, z = 152 }}, level = 1 }}, \
               {{ config_id = 2, gadget_id = {PLAIN}, \
               pos = {{ x = 152, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"died\", \
               event = EventType.EVENT_ANY_GADGET_DIE, source = \"\", \
               action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2 }}, triggers = {{ \"died\" }}, rand_weight = 100 }} }}\n\
             function action_died(context, evt) Record(context, \"died \" .. evt.param1) end\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let ice = harness.gadget(group, 1).unwrap();
        let other = harness.gadget(group, 2).unwrap();

        (harness, group, ice, other)
    }

    #[test]
    fn melting_kills_true_ice_and_nothing_else() {
        let (mut harness, group, ice, other) = loaded();

        melt_by_request(&mut harness, &[ice, other], true);

        assert_eq!(harness.log(), ["7 died 1"]);
        assert_eq!(harness.gadget(group, 1), None);
        assert_eq!(harness.gadget(group, 2), Some(other));
    }

    #[test]
    fn opening_a_chest_of_true_ice_refunds_its_material() {
        let mut harness = Harness::new(&[]);
        let player = harness.player(OWNER);
        let opened = |gadget_id| ChestOpened {
            uid: OWNER,
            gadget_id,
            group_id: GroupId(7),
            config_id: ConfigId(1),
        };

        emit(&mut harness.world, opened(CRATE));
        emit(&mut harness.world, opened(PLAIN));
        harness.settle();

        let refunded = TrueIceRefunded { player, material: ICE_MATERIAL };
        assert_eq!(harness.events::<TrueIceRefunded>(), [refunded]);
    }

    #[test]
    fn ice_listed_twice_refunds_its_material_once() {
        let (mut harness, _, ice, other) = loaded();
        let player = harness.player(OWNER);

        melt_by_request(&mut harness, &[ice, ice, other], true);

        let refunded = TrueIceRefunded { player, material: ICE_MATERIAL };
        assert_eq!(harness.events::<TrueIceRefunded>(), [refunded]);
    }

    #[test]
    fn ice_that_refunds_nothing_still_melts() {
        let (mut harness, group, ice, _) = loaded();

        melt_by_request(&mut harness, &[ice], false);

        assert_eq!(harness.gadget(group, 1), None);
        assert_eq!(harness.events::<TrueIceRefunded>(), []);
    }

    /// The skill's action as `OWNER` sends it, the aimed gadget its holder and its target.
    fn melt_by_skill(harness: &mut Harness, gadget: Entity, is_refund_material: bool) {
        let action = ConfigAction {
            kind: ActionKind::KillTrueIceGadget,
            type_name: ConfigTypeName("KillTrueIceGadget".into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::KillTrueIceGadget(KillTrueIceGadgetParams { is_refund_material }),
        };
        let payload = AbilityData::default();
        let ctx = ExecCtx {
            entity: gadget,
            caster: gadget,
            target: gadget,
            ability: InstancedAbilityId(1),
            modifier: None,
            payload: &payload,
            sender: Some(OWNER),
        };

        kill_true_ice(&mut harness.world, &ctx, &action).unwrap();
    }

    #[test]
    fn the_skill_melts_its_target_and_refunds_it_once() {
        let (mut harness, group, ice, other) = loaded();
        let player = harness.player(OWNER);

        melt_by_skill(&mut harness, ice, true);
        melt_by_skill(&mut harness, ice, true);
        melt_by_skill(&mut harness, other, true);
        harness.settle();

        assert_eq!(harness.log(), ["7 died 1"]);
        assert_eq!(harness.gadget(group, 2), Some(other));
        let refunded = TrueIceRefunded { player, material: ICE_MATERIAL };
        assert_eq!(harness.events::<TrueIceRefunded>(), [refunded]);
    }

    #[test]
    fn the_skill_s_no_refund_variant_only_melts() {
        let (mut harness, group, ice, _) = loaded();

        melt_by_skill(&mut harness, ice, false);
        harness.settle();

        assert_eq!(harness.gadget(group, 1), None);
        assert_eq!(harness.events::<TrueIceRefunded>(), []);
    }

    #[test]
    fn a_player_without_the_skill_melts_nothing() {
        let (mut harness, group, ice, _) = loaded();
        harness.world.insert_resource(TrueIceSkill(|_, _| false));

        melt_by_skill(&mut harness, ice, true);
        melt_by_request(&mut harness, &[ice], true);

        assert_eq!(harness.gadget(group, 1), Some(ice));
    }

    #[test]
    fn built_ice_melts_for_its_builder_alone() {
        let (mut harness, group, ice, other) = loaded();
        let built = |owner| PlayerBuilt { owner, guid: Guid(1) };
        harness.world.entity_mut(ice).insert(built(OWNER));
        harness
            .world
            .entity_mut(other)
            .insert(built(Uid(OWNER.0 + 1)));

        melt_by_request(&mut harness, &[ice, other], true);

        assert_eq!(
            harness.events::<BuiltIceMelted>(),
            [BuiltIceMelted(built(OWNER))]
        );
        assert_eq!(harness.gadget(group, 2), Some(other));
    }
}
