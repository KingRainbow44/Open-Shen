//! The `GadgetReborn` ability action: a carried or thrown object back at its script's place.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_world_ability::exec::eval;
use open_shen_world_ability::{ExecCtx, ExecError};
use open_shen_world_group::api::spawn_by_config;
use open_shen_world_group::group::{FromGroup, MemberKind};
use open_shen_world_group::spawn::{RemoveMode, remove_member};
use tracing::{debug, warn};

use crate::gadget::death::Dying;

/// On the gadget: its rebirth is under way, as 7.3's distance checks ask again until it is gone.
#[derive(Component)]
pub(crate) struct Reborn;

/// Queued, as the ability that asks still runs on the gadget.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RebornDue(Entity);

impl Event for RebornDue {}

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
    if world.get::<Reborn>(gadget).is_some() {
        return Ok(());
    }

    world.entity_mut(gadget).insert(Reborn);
    let delay = eval(world, ctx, &action.type_name, &params.delay);
    let Some(delay) = Duration::try_from_secs_f32(delay)
        .ok()
        .filter(|delay| !delay.is_zero())
    else {
        emit(world, RebornDue(gadget));
        return Ok(());
    };

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat: Repeat::Once,
        owner: gadget,
        callback: |world, fired| emit(world, RebornDue(fired.owner)),
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("{gadget}: rebirth not scheduled: {error}");
    }

    Ok(())
}

/// No death: its group hears nothing and its one-off record stays open.
pub(crate) fn on_due(world: &mut World, event: &RebornDue) {
    let gadget = event.0;
    if world.get_entity(gadget).is_err() || world.get::<Dying>(gadget).is_some() {
        return;
    }
    let Some(from) = world.get::<FromGroup>(gadget).copied() else {
        return;
    };

    remove_member(world, gadget, RemoveMode::Silent);
    if let Err(error) = spawn_by_config(world, from.group, MemberKind::Gadget, from.config_id) {
        warn!(
            "{:?}: {:?} not reborn: {error}",
            from.group_id, from.config_id
        );
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{
        ActionKind, ActionTarget, ConfigTypeName, DynamicFloat, GadgetRebornParams,
    };
    use open_shen_types::Vec3;
    use open_shen_world_ability::InstancedAbilityId;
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

    fn ask(harness: &mut Harness, gadget: Entity, delay: f32) {
        let action = ConfigAction {
            kind: ActionKind::GadgetReborn,
            type_name: ConfigTypeName("GadgetReborn".into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::GadgetReborn(GadgetRebornParams {
                delay: DynamicFloat::Const(delay),
            }),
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

        ask(&mut harness, gadget, 0.0);
        ask(&mut harness, gadget, 0.0);
        harness.settle();

        let reborn = harness.gadget(group, 1).unwrap();
        assert_ne!(reborn, gadget);
        assert_eq!(harness.world.get::<Transform>(reborn).unwrap().pos, AT);
        assert!(harness.log().is_empty());
    }

    #[test]
    fn a_delayed_rebirth_leaves_the_object_where_it_is_until_then() {
        let (mut harness, group, gadget) = carried_off();

        ask(&mut harness, gadget, 2.0);
        harness.settle();
        assert_eq!(harness.gadget(group, 1), Some(gadget));
        harness.advance(Duration::from_secs(3));

        assert_ne!(harness.gadget(group, 1), Some(gadget));
        assert!(harness.gadget(group, 1).is_some());
    }
}
