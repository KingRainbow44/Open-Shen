use std::mem;

use open_shen_ecs::prelude::*;
use open_shen_resources::{AbilityState, ActionParams, ConfigAction};
use tracing::debug;

use crate::exec::{ExecCtx, ExecError};
use crate::ids::InstancedAbilityId;
use crate::modifier::ModifierKey;

/// The action context a resistance hangs on, official `BaseActorActionContext`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResistanceContext {
    Ability(InstancedAbilityId),
    Modifier(ModifierKey),
}

/// Official `ConfigBuffDebuffResistance`, attached by `holder`'s `context`.
#[derive(Clone, Debug, PartialEq)]
struct Resistance {
    holder: Entity,
    context: ResistanceContext,
    states: Vec<AbilityState>,
    duration_ratio: f32,
}

/// Official `resistance_buff_debuff_set_`, on the creature that resists.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct StateResistances(Vec<Resistance>);

/// Official `attached_resistance_buff_debuff_vec_`: who each of this holder's contexts shields.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct ResistanceTargets(Vec<(ResistanceContext, Entity)>);

/// Official `AttachAbilityStateResistanceImpl::doAction`: the action's states, then its list row's.
pub(super) fn attach_ability_state_resistance(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::StateResistance(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let data = world.resource::<GameData>().0.clone();
    let mut states = params.resistance_buff_debuffs.clone();
    if let Some(row) = data
        .ability()
        .state_resistances
        .get(params.resistance_list_id)
    {
        for state in &row.ability_states {
            if !states.contains(state) {
                states.push(*state);
            }
        }
    }

    let (holder, context) = match ctx.modifier {
        Some(key) => (ctx.entity, ResistanceContext::Modifier(key)),
        None => (ctx.caster, ResistanceContext::Ability(ctx.ability)),
    };
    debug!(
        "{}: resists {states:?} at duration ratio {}",
        ctx.target, params.duration_ratio
    );
    attach_resistance(
        world,
        holder,
        context,
        ctx.target,
        states,
        params.duration_ratio,
    );
    Ok(())
}

/// Shields `target` from `states` until `holder`'s `context` detaches.
pub(crate) fn attach_resistance(
    world: &mut World,
    holder: Entity,
    context: ResistanceContext,
    target: Entity,
    states: Vec<AbilityState>,
    duration_ratio: f32,
) {
    let resistance = Resistance {
        holder,
        context,
        states,
        duration_ratio,
    };
    let mut resisting = world.entity_mut(target);
    let mut resistances = resisting
        .entry::<StateResistances>()
        .or_default()
        .into_mut();
    resistances.0.push(resistance);

    let mut attaching = world.entity_mut(holder);
    let mut targets = attaching
        .entry::<ResistanceTargets>()
        .or_default()
        .into_mut();
    targets.0.push((context, target));
}

/// Official `detachBuffDebuffResistance`, run when a modifier or ability leaves its holder.
pub(crate) fn detach_resistances(world: &mut World, holder: Entity, context: ResistanceContext) {
    let Some(mut targets) = world.get_mut::<ResistanceTargets>(holder) else {
        return;
    };
    let (detached, kept): (Vec<_>, Vec<_>) = mem::take(&mut targets.0)
        .into_iter()
        .partition(|(attached, _)| *attached == context);
    targets.0 = kept;

    for (_, target) in detached {
        if let Some(mut resistances) = world.get_mut::<StateResistances>(target) {
            resistances
                .0
                .retain(|resistance| (resistance.holder, resistance.context) != (holder, context));
        }
    }
}

/// Official `getAbilityStateDurationRatio`: each live resistance naming `state` keeps 1 - ratio.
pub(crate) fn state_duration_ratio(world: &World, entity: Entity, state: AbilityState) -> f32 {
    let Some(resistances) = world.get::<StateResistances>(entity) else {
        return 1.0;
    };
    resistances
        .0
        .iter()
        .filter(|resistance| resistance.states.contains(&state))
        .filter(|resistance| world.get_entity(resistance.holder).is_ok())
        .map(|resistance| 1.0 - resistance.duration_ratio)
        .product()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::AbilityInvokeEntryHead;
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, LocalId, Site, StateResistanceParams};

    use super::*;
    use crate::exec::testing::{Stage, action, on_added};
    use crate::instance::remove_ability;
    use crate::modifier::remove_modifier;

    const LISTED: u32 = 14002;

    fn resist(list: u32, states: &[AbilityState], duration_ratio: f32) -> Site {
        let params = StateResistanceParams {
            resistance_list_id: list,
            resistance_buff_debuffs: states.to_vec(),
            duration_ratio,
        };
        action(
            ActionKind::AttachAbilityStateResistance,
            ActionParams::StateResistance(params),
        )
    }

    fn ratio(stage: &Stage, entity: Entity, state: AbilityState) -> f32 {
        state_duration_ratio(&stage.harness.world, entity, state)
    }

    fn close(left: f32, right: f32) -> bool {
        (left - right).abs() < 1e-6
    }

    #[test]
    fn a_resistance_joins_its_list_row_to_its_own_states_on_the_target() {
        let mut stage = Stage::new(&[]);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let site = resist(LISTED, &[AbilityState::ElementFrozen], 0.4);
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        assert!(close(
            ratio(&stage, monster, AbilityState::ElementFrozen),
            0.6
        ));
        assert!(close(
            ratio(&stage, monster, AbilityState::ElementFreeze),
            0.6
        ));
        assert_eq!(ratio(&stage, monster, AbilityState::ElementBurning), 1.0);
        assert_eq!(ratio(&stage, avatar, AbilityState::ElementFreeze), 1.0);
    }

    #[test]
    fn an_unknown_list_keeps_the_action_s_own_states_and_full_immunity_is_zero() {
        let mut stage = Stage::new(&[]);
        let avatar = stage.avatar;
        let site = resist(999, &[AbilityState::Struggle], 1.0);
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(ratio(&stage, avatar, AbilityState::Struggle), 0.0);
        assert_eq!(ratio(&stage, avatar, AbilityState::ElementFreeze), 1.0);
    }

    #[test]
    fn two_resistances_on_one_state_multiply() {
        let mut stage = Stage::new(&[]);
        let avatar = stage.avatar;
        let site = resist(999, &[AbilityState::ElementFrozen], 0.5);
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert!(close(
            ratio(&stage, avatar, AbilityState::ElementFrozen),
            0.25
        ));
    }

    #[test]
    fn removing_the_modifier_that_attached_it_drops_the_resistance() {
        let mut stage = Stage::new(&[]);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let site = LocalId::ModifierAction {
            modifier: 0,
            config: 0,
            action: 1,
        };
        let sites = vec![
            (on_added(1), resist(999, &[AbilityState::Struggle], 0.5)),
            (site, resist(999, &[AbilityState::ElementFrozen], 0.5)),
        ];
        let id = stage.ability_with(avatar, sites, &[], 1);
        let key = stage.apply(avatar, id, 0, 7);
        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );
        let head = AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            instanced_modifier_id: 7,
            local_id: site.encode(),
            target_id: stage.harness.entity_id(monster),
            ..AbilityInvokeEntryHead::default()
        };
        stage.invoke_head(avatar, head, AbilityData::default());
        assert!(close(
            ratio(&stage, monster, AbilityState::ElementFrozen),
            0.5
        ));

        remove_modifier(&mut stage.harness.world, avatar, key);

        assert_eq!(ratio(&stage, monster, AbilityState::ElementFrozen), 1.0);
        assert!(close(ratio(&stage, monster, AbilityState::Struggle), 0.5));

        remove_ability(&mut stage.harness.world, avatar, id);

        assert_eq!(ratio(&stage, monster, AbilityState::Struggle), 1.0);
    }

    #[test]
    fn a_resistance_whose_holder_is_gone_no_longer_counts() {
        let mut stage = Stage::new(&[]);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let site = resist(999, &[AbilityState::ElementFrozen], 0.5);
        let id = stage.ability(monster, vec![(on_added(1), site)], &[]);
        stage.invoke(
            monster,
            id,
            on_added(1),
            Some(avatar),
            AbilityData::default(),
        );

        stage.harness.world.despawn(monster);

        assert_eq!(ratio(&stage, avatar, AbilityState::ElementFrozen), 1.0);
    }
}
