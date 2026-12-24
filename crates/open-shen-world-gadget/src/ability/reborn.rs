//! The `GadgetReborn` ability action: a carried, thrown or used object back at its script's place.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ActionParams, ConfigAction, DynamicFloat};
use open_shen_types::ConfigId;
use open_shen_world_ability::exec::eval;
use open_shen_world_ability::{ExecCtx, ExecError, dynamic_value};
use open_shen_world_group::api::spawn_by_config;
use open_shen_world_group::group::{FromGroup, MemberKind};
use open_shen_world_group::spawn::{RemoveMode, remove_member};
use tracing::{debug, warn};

use crate::gadget::death::Dying;

/// Queued, as the ability that asks still runs on the gadget.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RebornAsked {
    gadget: Entity,
    delay: Duration,
}

impl Event for RebornAsked {}

pub(crate) fn gadget_reborn(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::GadgetReborn(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let gadget = ctx.target;
    if world.get::<FromGroup>(gadget).is_none() {
        debug!("{gadget}: no script places it, so it isn't reborn");
        return Ok(());
    }

    // `eval` reads a server value as 0, and the healing balls keep their delay in one.
    let held = match &params.delay {
        DynamicFloat::Key(key) => dynamic_value(world, gadget, *key),
        _ => None,
    };
    let seconds = held.unwrap_or_else(|| eval(world, ctx, &action.type_name, &params.delay));
    let delay = Duration::try_from_secs_f32(seconds).unwrap_or_default();
    emit(world, RebornAsked { gadget, delay });

    Ok(())
}

/// No death: its group hears nothing and its one-off record stays open.
///
/// It is gone for the delay, so a used healing ball doesn't heal twice.
pub(crate) fn on_asked(world: &mut World, event: &RebornAsked) {
    let RebornAsked { gadget, delay } = *event;
    if world.get_entity(gadget).is_err() || world.get::<Dying>(gadget).is_some() {
        return;
    }
    let Some(from) = world.get::<FromGroup>(gadget).copied() else {
        return;
    };

    remove_member(world, gadget, RemoveMode::Silent);
    if delay.is_zero() {
        return place(world, from.group, from.config_id);
    }

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat: Repeat::Once,
        owner: from.group,
        callback: on_timer,
        payload: from.config_id.0.into(),
    };
    if let Err(error) = schedule(world, spec) {
        warn!("{:?}: rebirth not scheduled: {error}", from.config_id);
        place(world, from.group, from.config_id);
    }
}

fn on_timer(world: &mut World, fired: Fired) {
    if let Ok(config) = u32::try_from(fired.payload) {
        place(world, fired.owner, ConfigId(config));
    }
}

/// One a suite brought back meanwhile stays as it is.
fn place(world: &mut World, group: Entity, config: ConfigId) {
    if let Err(error) = spawn_by_config(world, group, MemberKind::Gadget, config) {
        warn!("{group}: {config:?} not reborn: {error}");
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{
        ActionKind, ActionTarget, ConfigTypeName, GadgetRebornParams, key_hash,
    };
    use open_shen_types::Vec3;
    use open_shen_world_ability::{InstancedAbilityId, set_server_global_value};
    use open_shen_world_scene::entity::Transform;

    use super::*;
    use crate::testing::{CRATE, Harness, OWNER};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const FAR: Vec3 = Vec3::new(170.0, 0.0, 150.0);

    /// A `CRATE` carried off to `FAR`, its group recording any death.
    fn carried_off() -> (Harness, Entity, Entity) {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {CRATE}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"died\", \
               event = EventType.EVENT_ANY_GADGET_DIE, source = \"\", \
               action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"died\" }}, rand_weight = 100 }} }}\n\
             function action_died(context, evt) Record(context, \"died \" .. evt.param1) end\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let gadget = harness.gadget(group, 1).unwrap();
        harness.world.get_mut::<Transform>(gadget).unwrap().pos = FAR;

        (harness, group, gadget)
    }

    fn ask(harness: &mut Harness, gadget: Entity, delay: DynamicFloat) {
        let action = ConfigAction {
            kind: ActionKind::GadgetReborn,
            type_name: ConfigTypeName("GadgetReborn".into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::GadgetReborn(GadgetRebornParams { delay }),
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

        gadget_reborn(&mut harness.world, &ctx, &action).unwrap();
    }

    #[test]
    fn an_object_carried_off_is_back_at_its_place_without_dying() {
        let (mut harness, group, gadget) = carried_off();

        ask(&mut harness, gadget, DynamicFloat::Const(0.0));
        ask(&mut harness, gadget, DynamicFloat::Const(0.0));
        harness.settle();

        let reborn = harness.gadget(group, 1).unwrap();
        assert_ne!(reborn, gadget);
        assert_eq!(harness.world.get::<Transform>(reborn).unwrap().pos, AT);
        assert!(harness.log().is_empty());
    }

    #[test]
    fn a_used_object_is_gone_for_the_delay_its_server_value_holds() {
        const DELAY: &str = "SGV_GadgetRebornCtrl_Delay";
        let (mut harness, group, gadget) = carried_off();
        set_server_global_value(&mut harness.world, gadget, DELAY, 10.0);

        ask(&mut harness, gadget, DynamicFloat::Key(key_hash(DELAY)));
        harness.settle();
        harness.advance(Duration::from_secs(9));
        assert_eq!(harness.gadget(group, 1), None);
        harness.advance(Duration::from_secs(2));

        let reborn = harness.gadget(group, 1).unwrap();
        assert_eq!(harness.world.get::<Transform>(reborn).unwrap().pos, AT);
        assert!(harness.log().is_empty());
    }
}
