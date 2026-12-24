//! Snezhnaya's True Ice, which the ice creature skill melts.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::IceCreatureDestroyReq;
use open_shen_resources::KillSelfParams;
use open_shen_types::EntityId;
use tracing::debug;

use crate::ability::kill_self::kill_now;
use crate::gadget::Gadget;
use crate::interact::visible_gadget;

/// Kills each True Ice gadget the player sees, so its group hears it die.
pub(crate) fn on_destroy(world: &mut World, ctx: &HandlerCtx, req: IceCreatureDestroyReq) {
    for id in req.entity_id_list {
        match true_ice(world, ctx.player, EntityId::from_raw(id)) {
            Some(ice) => kill_now(world, ice, &KillSelfParams::default()),
            None => debug!("{}: {id} is no True Ice in sight, not melted", ctx.uid),
        }
    }
}

fn true_ice(world: &World, player: Entity, id: EntityId) -> Option<Entity> {
    let gadget = visible_gadget(world, player, id)?;
    let gadget_id = world.get::<Gadget>(gadget)?.gadget_id;

    let ice = &world.resource::<GameData>().0.gadget().true_ice;

    ice.contains(gadget_id).then_some(gadget)
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::testing::{CRATE, Harness, OWNER, PLAIN};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn melt(harness: &mut Harness, gadgets: &[Entity]) {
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
            ..IceCreatureDestroyReq::default()
        };

        on_destroy(&mut harness.world, &ctx, req);
        harness.settle();
    }

    #[test]
    fn melting_kills_true_ice_and_nothing_else() {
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

        melt(&mut harness, &[ice, other]);

        assert_eq!(harness.log(), ["7 died 1"]);
        assert_eq!(harness.gadget(group, 1), None);
        assert_eq!(harness.gadget(group, 2), Some(other));
    }
}
