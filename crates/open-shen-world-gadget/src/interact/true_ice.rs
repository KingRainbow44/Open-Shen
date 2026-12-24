//! Snezhnaya's True Ice, which the ice creature skill melts.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::IceCreatureDestroyReq;
use open_shen_resources::KillSelfParams;
use open_shen_types::{EntityId, LifeState};
use open_shen_world_combat::Life;
use tracing::debug;

use crate::ability::kill_self::kill_now;
use crate::gadget::Gadget;
use crate::interact::visible_gadget;

/// The ice creature material a player's melting gives back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrueIceRefunded {
    pub player: Entity,
    pub material: u32,
}

impl Event for TrueIceRefunded {}

/// Kills each True Ice gadget the player sees, so its group hears it die.
pub(crate) fn on_destroy(world: &mut World, ctx: &HandlerCtx, req: IceCreatureDestroyReq) {
    let player = ctx.player;
    // One listed twice melts once: its death can still be queued when we reach it again.
    let ids: BTreeSet<u32> = req.entity_id_list.into_iter().collect();
    for id in ids {
        let Some((ice, material)) = true_ice(world, player, EntityId::from_raw(id)) else {
            debug!("{}: {id} is no True Ice in sight, not melted", ctx.uid);
            continue;
        };

        kill_now(world, ice, &KillSelfParams::default());
        if req.is_refund_material && material > 0 {
            emit(world, TrueIceRefunded { player, material });
        }
    }
}

/// The gadget and the material it gives back, for True Ice the player sees.
fn true_ice(world: &World, player: Entity, id: EntityId) -> Option<(Entity, u32)> {
    let gadget = visible_gadget(world, player, id)?;
    let gadget_id = world.get::<Gadget>(gadget)?.gadget_id;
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

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::testing::{CRATE, Harness, ICE_MATERIAL, OWNER, PLAIN};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn melt(harness: &mut Harness, gadgets: &[Entity], is_refund_material: bool) {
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

        melt(&mut harness, &[ice, other], true);

        assert_eq!(harness.log(), ["7 died 1"]);
        assert_eq!(harness.gadget(group, 1), None);
        assert_eq!(harness.gadget(group, 2), Some(other));
    }

    #[test]
    fn ice_listed_twice_refunds_its_material_once() {
        let (mut harness, _, ice, other) = loaded();
        let player = harness.player(OWNER);

        melt(&mut harness, &[ice, ice, other], true);

        let refunded = TrueIceRefunded { player, material: ICE_MATERIAL };
        assert_eq!(harness.events::<TrueIceRefunded>(), [refunded]);
    }

    #[test]
    fn ice_that_refunds_nothing_still_melts() {
        let (mut harness, group, ice, _) = loaded();

        melt(&mut harness, &[ice], false);

        assert_eq!(harness.gadget(group, 1), None);
        assert_eq!(harness.events::<TrueIceRefunded>(), []);
    }
}
