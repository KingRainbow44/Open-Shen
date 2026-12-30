use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AbilityInvokeArgument, AbilityInvokeEntry, AbilityInvokeEntryHead, AbilityMetaAddAbility,
    AbilityMetaModifierChange, AbilityMetaModifierDurabilityChange, AbilityMetaSetPoseParameter,
    AbilityMetaSpecialFloatArgument, AbilityMetaTriggerElementReaction, AbilityScalarValueEntry,
    AbilityTpsAmmunitionChange, ModifierAction, PropChangeReason,
    ability_invoke_entry::AbilityData,
};
use open_shen_resources::{AbilityKey, ConfigAbility, ConfigModifier, DynamicFloat};
use open_shen_types::{AbilityHash, EntityId, Uid};
use open_shen_world_combat::{
    ReactionReport, ReactionType, ServerBuffUid, add_special_energy, record_modifier_added,
    record_reaction,
};
use open_shen_world_scene::invoke::InvokeCtx;
use tracing::debug;

use crate::error::AbilityError;
use crate::exec::actions::state_duration_ratio;
use crate::exec::mixins::{attach_ability, detach_ability};
use crate::exec::{ExecError, eval_with, run_lose_hp};
use crate::grant::seed_talent_specials;
use crate::instance::ids::{InstancedAbilityId, InstancedModifierId};
use crate::instance::{
    Abilities, AbilityInstance, DEFAULT_OVERRIDE, Origin, remove_ability, remove_child_modifiers,
};
use crate::invoke::resolve;
use crate::modifier::props::{self, ModifierProperty};
use crate::modifier::reaction_source;
use crate::modifier::{
    AppliedModifier, Durability, ModifierKey, ModifierScope, Modifiers, apply_modifier,
    remove_modifier,
};
use crate::sync::PoseParameters;
use crate::values::{KeyNames, clear_global_value, float_of, key_of, set_global_value};

/// Well past the longest list of the 7.3 configs, so an honest client never meets it.
pub(super) const MAX_BATCH_VALUES: usize = 64;

/// The rounds a shooter's client shot or was given.
///
/// The game seam keeps the player's stock.
#[derive(Clone, Debug, PartialEq)]
pub struct AmmunitionChanged {
    pub uid: Uid,
    pub avatar: Entity,
    pub changes: Vec<AbilityTpsAmmunitionChange>,
    pub is_supply: bool,
}

impl Event for AmmunitionChanged {}

/// Every argument not matched here is relayed only.
pub(crate) fn handle(
    world: &mut World,
    sender: &InvokeCtx,
    entity: Entity,
    entry: &AbilityInvokeEntry,
) -> Result<(), ExecError> {
    if let AbilityData::AbilityMetaLoseHp(lose) = &entry.ability_data {
        return run_lose_hp(world, sender, entity, entry, lose);
    }

    Ok(handle_state(world, sender, entity, entry)?)
}

fn handle_state(
    world: &mut World,
    sender: &InvokeCtx,
    entity: Entity,
    entry: &AbilityInvokeEntry,
) -> Result<(), AbilityError> {
    let head = entry.head.clone().unwrap_or_default();
    match &entry.ability_data {
        AbilityData::AbilityMetaModifierChange(change) => {
            modifier_change(world, sender, entity, &head, change)
        }
        AbilityData::AbilityMetaSpecialFloatArgument(argument) => {
            special_float_argument(world, entity, &head, argument)
        }
        AbilityData::AbilityMetaOverrideParam(value) => override_param(world, entity, &head, value),
        AbilityData::AbilityMetaClearOverrideParam(key) => {
            let (key, _) = key_of(Some(key))?;
            instance_mut(world, entity, &head, |instance| {
                instance.overrides.remove(key);
            })
        }
        AbilityData::AbilityMetaReinitOverridemap(map) => {
            reinit_override_map(world, entity, &head, &map.override_map)
        }
        AbilityData::AbilityMetaGlobalFloatValue(value) => {
            set_global_value(world, entity, value).map(drop)
        }
        AbilityData::AbilityMetaBatchGlobalFloatValue(batch) => {
            set_batch(world, entity, &batch.value_list)
        }
        AbilityData::AbilityMetaClearGlobalFloatValue(key) => {
            clear_global_value(world, entity, key)
        }
        AbilityData::AbilityMetaAddNewAbility(added) => add_new_ability(world, entity, added),
        AbilityData::Raw { argument, .. }
            if *argument == AbilityInvokeArgument::ABILITY_META_ADD_NEW_ABILITY =>
        {
            let mut holder = world.entity_mut(entity);
            holder
                .entry::<Abilities>()
                .or_default()
                .into_mut()
                .unseen_adds = true;
            Ok(())
        }
        AbilityData::Raw { argument, .. }
            if *argument == AbilityInvokeArgument::ABILITY_META_REMOVE_ABILITY =>
        {
            remove_ability_entry(world, entity, &head)
        }
        AbilityData::AbilityMetaSetModifierApplyEntity(apply) => {
            if let Some(modifier) = modifier_mut(world, entity, &head) {
                modifier.apply_entity_id = apply.apply_entity_id;
            }
            Ok(())
        }
        AbilityData::AbilityMetaModifierDurabilityChange(change) => {
            durability_change(world, sender, entity, &head, change)
        }
        AbilityData::AbilityMetaDurabilityIsZero(zero) => {
            if let Some(modifier) = modifier_mut(world, entity, &head) {
                modifier.is_durability_zero = zero.is_zero;
            }
            Ok(())
        }
        AbilityData::AbilityMetaTriggerElementReaction(trigger) => {
            trigger_element_reaction(world, entity, trigger);
            Ok(())
        }
        AbilityData::AbilityMetaAddSpecialEnergyValue(value) => {
            add_special_energy_delta(world, entity, value.special_energy_delta);
            Ok(())
        }
        AbilityData::AbilityMetaSetPoseParameter(pose) => {
            set_pose_parameter(world, entity, pose);
            Ok(())
        }
        AbilityData::AbilityMetaUpdateTpsWeaponAmmunition(update) => {
            let changed = AmmunitionChanged {
                uid: sender.uid,
                avatar: entity,
                changes: update.change_list.clone(),
                is_supply: update.is_stock_change,
            };
            emit(world, changed);
            Ok(())
        }
        _ => Ok(()),
    }
}

/// A list past the cap is dropped whole.
fn set_batch(
    world: &mut World,
    entity: Entity,
    values: &[AbilityScalarValueEntry],
) -> Result<(), AbilityError> {
    if values.len() > MAX_BATCH_VALUES {
        debug!(
            "{entity}: {} global values in one batch, dropped",
            values.len()
        );
        return Ok(());
    }

    values
        .iter()
        .try_for_each(|value| set_global_value(world, entity, value).map(drop))
}

fn special_float_argument(
    world: &mut World,
    entity: Entity,
    head: &AbilityInvokeEntryHead,
    argument: &AbilityMetaSpecialFloatArgument,
) -> Result<(), AbilityError> {
    let value = argument.is_on.then_some(argument.argument_value);
    if value.is_some_and(|value| !value.is_finite()) {
        debug!("{entity}: special float argument is not finite, dropped");
        return Ok(());
    }

    instance_mut(world, entity, head, |instance| {
        instance.special_argument = value
    })
}

fn override_param(
    world: &mut World,
    entity: Entity,
    head: &AbilityInvokeEntryHead,
    entry: &AbilityScalarValueEntry,
) -> Result<(), AbilityError> {
    let (key, name) = key_of(entry.key.as_ref())?;
    world.resource_mut::<KeyNames>().remember(key, name);
    let Some(value) = float_of(entry) else {
        debug!("{entity}: override {key:?} without a finite float, dropped");
        return Ok(());
    };

    instance_mut(world, entity, head, |instance| {
        instance.overrides.set(key, value)
    })
}

/// Replaces the whole override map.
///
/// An entry without a finite float is skipped.
fn reinit_override_map(
    world: &mut World,
    entity: Entity,
    head: &AbilityInvokeEntryHead,
    entries: &[AbilityScalarValueEntry],
) -> Result<(), AbilityError> {
    let mut values = Vec::with_capacity(entries.len());
    for entry in entries {
        let (key, name) = key_of(entry.key.as_ref())?;
        world.resource_mut::<KeyNames>().remember(key, name);
        if let Some(value) = float_of(entry) {
            values.push((key, value));
        }
    }

    instance_mut(world, entity, head, |instance| {
        instance.overrides.clear();
        for (key, value) in values {
            instance.overrides.set(key, value);
        }
    })
}

fn remove_ability_entry(
    world: &mut World,
    entity: Entity,
    head: &AbilityInvokeEntryHead,
) -> Result<(), AbilityError> {
    let id = InstancedAbilityId(head.instanced_ability_id);
    if remove_ability(world, entity, id) {
        return Ok(());
    }

    let error = missing_instance(world, entity, id);
    if matches!(error, AbilityError::Unseen(..)) {
        remove_child_modifiers(world, entity, id);
    }

    Err(error)
}

fn durability_change(
    world: &mut World,
    sender: &InvokeCtx,
    entity: Entity,
    head: &AbilityInvokeEntryHead,
    change: &AbilityMetaModifierDurabilityChange,
) -> Result<(), AbilityError> {
    let key = modifier_key(head);
    let finite = change.remain_durability.is_finite() && change.reduce_durability.is_finite();
    let parent = parent_of(world, sender, entity, head);
    let Some(modifier) = modifier_mut(world, entity, head) else {
        return Err(missing_modifier(world, entity, parent, head));
    };

    if !finite {
        debug!("{entity}: modifier {key:?} durability is not finite, dropped");
        return Ok(());
    }

    // 7.2 names neither float, so its values arrive as unknown fields 5 and 9.
    if change.remain_durability == 0.0 && change.reduce_durability == 0.0 {
        debug!("{entity}: modifier {key:?} durability without named values, kept");
        return Ok(());
    }

    modifier.durability = Some(Durability {
        remaining: change.remain_durability,
        reduce_ratio: change.reduce_durability,
    });

    Ok(())
}

fn trigger_element_reaction(
    world: &mut World,
    entity: Entity,
    trigger: &AbilityMetaTriggerElementReaction,
) {
    let report = ReactionReport {
        target: entity,
        trigger: EntityId::from_raw(trigger.trigger_entity_id),
        reaction: ReactionType(trigger.element_reaction_type),
    };

    record_reaction(world, report);
}

fn add_special_energy_delta(world: &mut World, entity: Entity, delta: f32) {
    if !delta.is_finite() {
        debug!("{entity}: special energy delta is not finite, dropped");
        return;
    }
    // The 7.2 client runs `ReviveSpecialEnergy` itself and sends only this delta.
    add_special_energy(world, entity, delta, PropChangeReason::ABILITY);
}

fn set_pose_parameter(world: &mut World, entity: Entity, pose: &AbilityMetaSetPoseParameter) {
    let Some(value) = &pose.value else {
        return;
    };

    world
        .entity_mut(entity)
        .entry::<PoseParameters>()
        .or_default()
        .into_mut()
        .0
        .insert(value.name_id, value.clone());
}

fn instance_mut(
    world: &mut World,
    entity: Entity,
    head: &AbilityInvokeEntryHead,
    change: impl FnOnce(&mut AbilityInstance),
) -> Result<(), AbilityError> {
    let id = InstancedAbilityId(head.instanced_ability_id);
    let instance = world
        .get_mut::<Abilities>(entity)
        .and_then(|abilities| abilities.into_inner().get_mut(id));
    match instance {
        Some(instance) => {
            change(instance);
            Ok(())
        }
        None => Err(missing_instance(world, entity, id)),
    }
}

pub(crate) fn missing_instance(
    world: &World,
    entity: Entity,
    id: InstancedAbilityId,
) -> AbilityError {
    if has_unseen_adds(world, entity) {
        AbilityError::Unseen(entity, id)
    } else {
        AbilityError::NoInstance(entity, id)
    }
}

/// `Unseen` when the parent holder has `unseen_adds`: its modifier may never have been stored.
pub(crate) fn missing_modifier(
    world: &World,
    entity: Entity,
    parent: Option<Entity>,
    head: &AbilityInvokeEntryHead,
) -> AbilityError {
    match parent.filter(|&parent| has_unseen_adds(world, parent)) {
        Some(parent) => AbilityError::Unseen(parent, InstancedAbilityId(head.instanced_ability_id)),
        None => AbilityError::NoModifier(entity, modifier_key(head).1),
    }
}

pub(crate) fn has_unseen_adds(world: &World, entity: Entity) -> bool {
    world
        .get::<Abilities>(entity)
        .is_some_and(|abilities| abilities.unseen_adds)
}

/// Owner of the parent ability: the head's `target_id`, else the entry's entity.
pub(crate) fn parent_of(
    world: &World,
    sender: &InvokeCtx,
    entity: Entity,
    head: &AbilityInvokeEntryHead,
) -> Option<Entity> {
    match head.target_id {
        0 => Some(entity),
        target => resolve(world, sender.scene, target),
    }
}

pub(crate) fn modifier_key(head: &AbilityInvokeEntryHead) -> ModifierKey {
    let scope = ModifierScope::from(head.is_serverbuff_modifier);
    (scope, InstancedModifierId(head.instanced_modifier_id))
}

fn modifier_mut<'w>(
    world: &'w mut World,
    entity: Entity,
    head: &AbilityInvokeEntryHead,
) -> Option<&'w mut AppliedModifier> {
    world
        .get_mut::<Modifiers>(entity)?
        .into_inner()
        .get_mut(modifier_key(head))
}

/// Adds, changes or removes a modifier on the entry entity.
///
/// The parent ability is held by the entity on `target_id`.
fn modifier_change(
    world: &mut World,
    sender: &InvokeCtx,
    entity: Entity,
    head: &AbilityInvokeEntryHead,
    change: &AbilityMetaModifierChange,
) -> Result<(), AbilityError> {
    let key = modifier_key(head);
    let parent = parent_of(world, sender, entity, head);
    if change.action == ModifierAction::REMOVED {
        return match remove_modifier(world, entity, key) {
            Some(_) => Ok(()),
            None => Err(missing_modifier(world, entity, parent, head)),
        };
    }

    let parent_ability = InstancedAbilityId(head.instanced_ability_id);
    let (config, parent_override) = parent_config(world, change, parent, parent_ability)?;
    let local_id = change.modifier_local_id;
    let modifier_config = u32::try_from(local_id)
        .ok()
        .and_then(|index| config.modifier(index))
        .ok_or(AbilityError::NoModifierConfig(config.hash, local_id))?;

    // Step 1: Evaluate the modifier's config against the parent ability.
    let evaluated = evaluate_modifier(
        world,
        entity,
        parent,
        parent_ability,
        &config,
        modifier_config,
    );

    // Step 2: Apply the modifier.
    let modifier = AppliedModifier {
        id: key.1,
        scope: key.0,
        parent_entity: parent,
        parent_ability,
        parent_name: config.hash,
        parent_override,
        config_index: local_id.unsigned_abs(),
        state: modifier_config.state,
        apply_entity_id: change.apply_entity_id,
        attached: change.attached_instanced_modifier.clone(),
        is_attached_parent_ability: change.is_attached_parent_ability,
        is_mute_remote: change.is_mute_remote,
        durability: None,
        is_durability_zero: change.is_durability_zero,
        server_buff_uid: head.server_buff_uid,
        properties: sent_properties(change),
        hp_threshold_ratio: evaluated.hp_threshold_ratio,
        ability_properties: evaluated.ability_properties,
        duration: evaluated.duration,
        element: evaluated.element,
        applied_at: world.resource::<WallClock>().now(),
        added_by: Some(sender.uid),
    };

    apply_modifier(world, entity, modifier)?;

    // Step 3: Record the reaction source and the server buff.
    reaction_source::record(
        world,
        entity,
        parent,
        config.hash,
        &modifier_config.name,
        change.apply_entity_id,
    );
    if head.server_buff_uid != 0 {
        record_modifier_added(world, entity, ServerBuffUid(head.server_buff_uid));
    }

    Ok(())
}

/// The values of a modifier config that depend on the world when it is applied.
struct EvaluatedModifier {
    hp_threshold_ratio: Option<f32>,
    ability_properties: Vec<ModifierProperty>,
    duration: Option<Duration>,
    element: Option<(AbilityHash, f32)>,
}

fn evaluate_modifier(
    world: &World,
    entity: Entity,
    parent: Option<Entity>,
    parent_ability: InstancedAbilityId,
    config: &ConfigAbility,
    modifier_config: &ConfigModifier,
) -> EvaluatedModifier {
    let caster = parent.unwrap_or(entity);
    let instance = parent
        .and_then(|parent| world.get::<Abilities>(parent))
        .and_then(|abilities| abilities.get(parent_ability));
    let data = world.resource::<GameData>().0.clone();
    let holder = data
        .ability()
        .defaults
        .is_level_element_ability(&config.name)
        .then_some(entity);
    let eval_from = |source: Option<Entity>, what: &str, value: &DynamicFloat| {
        eval_with(world, caster, source, instance, Some(config), what, value)
    };

    let eval = |what: &str, value: &DynamicFloat| eval_from(None, what, value);
    let hp_threshold_ratio = modifier_config
        .hp_threshold_ratio
        .as_ref()
        .map(|ratio| eval("Actor_HpThresholdRatio", ratio));
    let ability_properties = props::evaluate(modifier_config, &eval);
    let resisted = modifier_config
        .state
        .map_or(1.0, |state| state_duration_ratio(world, entity, state));
    let duration = modifier_config
        .duration
        .as_ref()
        .map(|duration| eval_from(holder, "duration", duration))
        .filter(|seconds| *seconds > 0.0)
        .and_then(|seconds| Duration::try_from_secs_f32(seconds * resisted).ok());
    let element = modifier_config.element.as_ref().map(|element| {
        (
            element.element,
            eval_from(holder, "elementDurability", &element.durability),
        )
    });

    EvaluatedModifier {
        hp_threshold_ratio,
        ability_properties,
        duration,
        element,
    }
}

/// The finite properties the client sent with the change, by key.
fn sent_properties(change: &AbilityMetaModifierChange) -> Vec<(AbilityKey, f32)> {
    change
        .properties
        .iter()
        .filter_map(|property| {
            let (key, _) = key_of(property.key.as_ref()).ok()?;
            property.value.is_finite().then_some((key, property.value))
        })
        .collect()
}

/// The held parent's config and override name, else the config named in the change.
fn parent_config(
    world: &World,
    change: &AbilityMetaModifierChange,
    parent: Option<Entity>,
    parent_ability: InstancedAbilityId,
) -> Result<(Arc<ConfigAbility>, AbilityKey), AbilityError> {
    // An unresolved `target_id` has no parent instance; only the name is left.
    let held = parent
        .and_then(|parent| world.get::<Abilities>(parent))
        .and_then(|abilities| abilities.get(parent_ability))
        .map(|instance| (instance.config.clone(), instance.override_name));
    if let Some(held) = held {
        return Ok(held);
    }

    let name = match key_of(change.parent_ability_name.as_ref()) {
        Ok((key, _)) => key.0,
        Err(_) => AbilityHash(0),
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(config) = data.ability().configs.by_hash(name).cloned() else {
        if let Some(parent) = parent.filter(|&parent| has_unseen_adds(world, parent)) {
            return Err(AbilityError::Unseen(parent, parent_ability));
        }
        return Err(AbilityError::UnknownAbility(name));
    };

    let parent_override =
        key_of(change.parent_ability_override.as_ref()).map_or(DEFAULT_OVERRIDE, |(key, _)| key);

    Ok((config, parent_override))
}

/// The finite float overrides of an ability, remembering each key's name.
fn float_overrides(
    world: &mut World,
    entries: &[AbilityScalarValueEntry],
) -> Vec<(AbilityKey, f32)> {
    let mut overrides = Vec::with_capacity(entries.len());
    for value in entries {
        let Ok((key, key_name)) = key_of(value.key.as_ref()) else {
            continue;
        };

        world.resource_mut::<KeyNames>().remember(key, key_name);
        if let Some(value) = float_of(value) {
            overrides.push((key, value));
        }
    }

    overrides
}

/// The client's id, or the next free one for 0.
fn add_new_ability(
    world: &mut World,
    entity: Entity,
    added: &AbilityMetaAddAbility,
) -> Result<(), AbilityError> {
    let ability = added.ability.clone().unwrap_or_default();
    let (name, _) = key_of(ability.ability_name.as_ref())?;
    let data = world.resource::<GameData>().0.clone();
    let config = data
        .ability()
        .configs
        .by_hash(name.0)
        .ok_or(AbilityError::UnknownAbility(name.0))?
        .clone();
    let override_name =
        key_of(ability.ability_override.as_ref()).map_or(DEFAULT_OVERRIDE, |(key, _)| key);
    let overrides = float_overrides(world, &ability.override_map);

    let id = (ability.instanced_ability_id != 0)
        .then_some(InstancedAbilityId(ability.instanced_ability_id));
    if let Some(id) = id
        && let Some(abilities) = world.get_mut::<Abilities>(entity)
        && let Some(embryo) = abilities.embryo(id)
        && abilities.get(id).is_some()
    {
        if embryo.name != name.0 || embryo.override_name != override_name {
            return Err(AbilityError::HeldEmbryo(entity, id));
        }

        // The 7.2 client echoes every embryo; for a mid-session grant it is its only override map.
        let instance = abilities.into_inner().get_mut(id).expect("held above");
        instance.overrides.clear();
        for (key, value) in overrides {
            instance.overrides.set(key, value);
        }

        return Ok(());
    }

    if let Some(id) = id {
        detach_ability(world, entity, id);
    }

    let mut holder = world.entity_mut(entity);
    let mut abilities = holder.entry::<Abilities>().or_default().into_mut();
    let id = abilities.insert(id, config, override_name, Origin::Client);
    let instance = abilities.get_mut(id).expect("inserted above");
    for (key, value) in overrides {
        instance.overrides.set(key, value);
    }

    seed_talent_specials(world, entity, &[id]);
    attach_ability(world, entity, id);

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::game::{
        AbilityAppliedAbility, AbilityMetaAddSpecialEnergyValue, AbilityMetaDurabilityIsZero,
        AbilityMetaModifierDurabilityChange, AbilityMetaReInitOverrideMap,
        AbilityMetaSetModifierApplyEntityId, AbilityMetaSetPoseParameter,
        AbilityMetaSpecialFloatArgument, AbilityMetaTriggerElementReaction,
        AbilityMetaUpdateTpsWeaponAmmunition, AbilityScalarValueEntry, AbilityString,
        AnimatorParameterValueInfoPair, ModifierProperty, ModifierSource,
        ability_scalar_value_entry, ability_string,
    };
    use open_shen_resources::{
        AbilityOverrideRow, AbilityState, AbilityTables, Area, DefaultAbilities, ResourcePack,
        ResourcesConfig, SpecialOverrides, key_hash,
    };
    use open_shen_types::{EntityCategory, FightProp, Vec3};
    use open_shen_world_combat::{
        AvatarBuff, ElementReactionTriggered, FightProps, HpGuards, Layer, ServerBuffs,
        add_avatar_buff, set_hp_ratio,
    };

    use super::*;
    use crate::exec::actions::{ResistanceContext, attach_resistance};
    use crate::exec::testing::Stage;
    use crate::instance::add_ability;
    use crate::modifier::state::AbilityStates;
    use crate::sync::ability_control_block;
    use crate::testing::{
        AVATAR_CONFIG_ABILITY, GUARDED, HEAL_BUFF, Harness, OWNER, SHIELD, SeenOnAdd,
        watch_guarded_adds,
    };
    use crate::values::{GlobalValues, set_dynamic_value};

    struct Meta {
        harness: Harness,
        avatar: Entity,
        sender: InvokeCtx,
    }

    impl Meta {
        fn new() -> Self {
            let mut harness = Harness::new();
            let scene = harness.big_world();
            let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
            let ctx = harness.ctx(OWNER);
            let sender = crate::invoke::invoke_ctx(&harness.world, &ctx).unwrap();

            Self { harness, avatar, sender }
        }

        fn run(
            &mut self,
            head: AbilityInvokeEntryHead,
            data: AbilityData,
        ) -> Result<(), AbilityError> {
            let entry = AbilityInvokeEntry {
                head: Some(head),
                ability_data: data,
                entity_id: self.harness.entity_id(self.avatar),
                ..AbilityInvokeEntry::default()
            };
            handle_state(&mut self.harness.world, &self.sender, self.avatar, &entry)
        }

        fn instance(&self, id: u32) -> AbilityInstance {
            let abilities = self.harness.world.get::<Abilities>(self.avatar).unwrap();
            abilities.get(InstancedAbilityId(id)).unwrap().clone()
        }

        fn modifier(&self, id: u32) -> Option<AppliedModifier> {
            let modifiers = self.harness.world.get::<Modifiers>(self.avatar)?;
            modifiers
                .get((ModifierScope::Ability, InstancedModifierId(id)))
                .cloned()
        }
    }

    fn on(id: u32) -> AbilityInvokeEntryHead {
        AbilityInvokeEntryHead {
            instanced_ability_id: id,
            ..AbilityInvokeEntryHead::default()
        }
    }

    fn on_modifier(id: u32) -> AbilityInvokeEntryHead {
        AbilityInvokeEntryHead {
            instanced_modifier_id: id,
            ..AbilityInvokeEntryHead::default()
        }
    }

    fn named(name: &str) -> AbilityString {
        AbilityString {
            r#type: Some(ability_string::Type::Str(name.to_owned())),
            ..AbilityString::default()
        }
    }

    /// What a client told to use ability hashes sends for `name`.
    fn hashed(name: &str) -> AbilityString {
        AbilityString {
            r#type: Some(ability_string::Type::Hash(key_hash(name).0.0)),
            ..AbilityString::default()
        }
    }

    fn scalar(name: &str, value: f32) -> AbilityScalarValueEntry {
        AbilityScalarValueEntry {
            key: Some(named(name)),
            value: Some(ability_scalar_value_entry::Value::FloatValue(value)),
            ..AbilityScalarValueEntry::default()
        }
    }

    fn add_guarded(meta: &mut Meta, modifier_id: u32) -> Result<(), AbilityError> {
        let id = add_ability(
            &mut meta.harness.world,
            meta.avatar,
            GUARDED,
            DEFAULT_OVERRIDE,
            Origin::Client,
        )
        .unwrap();
        let head = AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            instanced_modifier_id: modifier_id,
            ..AbilityInvokeEntryHead::default()
        };
        let change = AbilityMetaModifierChange {
            modifier_local_id: 1,
            apply_entity_id: 9,
            properties: vec![ModifierProperty {
                key: Some(named("Actor_AttackRatio")),
                value: 0.2,
                ..ModifierProperty::default()
            }],
            ..AbilityMetaModifierChange::default()
        };

        meta.run(head, AbilityData::AbilityMetaModifierChange(change))
    }

    #[test]
    fn a_head_from_any_server_source_keys_the_server_buff_space() {
        let sources = [
            ModifierSource::NORMAL,
            ModifierSource::SERVER_BUFF,
            ModifierSource::SERVER,
        ];

        let scopes = sources.map(|source| {
            let head = AbilityInvokeEntryHead {
                instanced_modifier_id: 7,
                is_serverbuff_modifier: source,
                ..AbilityInvokeEntryHead::default()
            };
            modifier_key(&head)
        });

        let expected = [
            ModifierScope::Ability,
            ModifierScope::ServerBuff,
            ModifierScope::ServerBuff,
        ]
        .map(|scope| (scope, InstancedModifierId(7)));
        assert_eq!(scopes, expected);
    }

    #[test]
    fn modifier_change_added_applies_the_modifier() {
        let mut meta = Meta::new();

        add_guarded(&mut meta, 7).unwrap();

        let modifier = meta.modifier(7).unwrap();
        assert_eq!(modifier.parent_name, GUARDED);
        assert_eq!(modifier.config_index, 1);
        assert_eq!(modifier.state, Some(AbilityState::Invincible));
        assert_eq!(modifier.apply_entity_id, 9);
        assert_eq!(modifier.properties, [(key_hash("Actor_AttackRatio"), 0.2)]);
        let states = meta
            .harness
            .world
            .get::<AbilityStates>(meta.avatar)
            .unwrap();
        assert!(states.has(AbilityState::Invincible));
    }

    #[test]
    fn a_client_added_modifier_records_its_sender() {
        let mut meta = Meta::new();

        add_guarded(&mut meta, 7).unwrap();

        assert_eq!(meta.modifier(7).unwrap().added_by, Some(OWNER));
    }

    #[test]
    fn a_threshold_modifier_change_evaluates_on_the_parent_instance() {
        let mut meta = Meta::new();
        let world = &mut meta.harness.world;
        let id = add_ability(
            world,
            meta.avatar,
            GUARDED,
            DEFAULT_OVERRIDE,
            Origin::Client,
        )
        .unwrap();
        let mut abilities = world.get_mut::<Abilities>(meta.avatar).unwrap();
        let instance = abilities.get_mut(id).unwrap();
        instance.overrides.set(key_hash("LimboHPRatio"), 0.4);

        let head = AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            instanced_modifier_id: 7,
            ..AbilityInvokeEntryHead::default()
        };

        let change = AbilityMetaModifierChange {
            modifier_local_id: 2,
            ..AbilityMetaModifierChange::default()
        };

        meta.run(head, AbilityData::AbilityMetaModifierChange(change))
            .unwrap();

        assert_eq!(meta.modifier(7).unwrap().hp_threshold_ratio, Some(0.4));
        let guards = meta.harness.world.get::<HpGuards>(meta.avatar).unwrap();
        assert!(guards.limbo.is_set());
        assert_eq!(guards.hp_threshold_ratio, 0.4);
    }

    #[test]
    fn modifier_change_evaluates_its_config_properties_on_the_parent_instance() {
        let mut meta = Meta::new();
        let world = &mut meta.harness.world;
        let id = add_ability(
            world,
            meta.avatar,
            GUARDED,
            DEFAULT_OVERRIDE,
            Origin::Client,
        )
        .unwrap();
        let mut abilities = world.get_mut::<Abilities>(meta.avatar).unwrap();
        let instance = abilities.get_mut(id).unwrap();
        instance.overrides.set(key_hash("BuffRatio"), 0.35);

        let head = AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            instanced_modifier_id: 7,
            ..AbilityInvokeEntryHead::default()
        };

        let change = AbilityMetaModifierChange {
            modifier_local_id: 3,
            ..AbilityMetaModifierChange::default()
        };

        meta.run(head, AbilityData::AbilityMetaModifierChange(change))
            .unwrap();

        let modifier = meta.modifier(7).unwrap();
        let buff = props::ModifierProperty {
            prop: "Actor_AttackRatio",
            value: 0.35,
            limited: false,
        };

        assert_eq!(modifier.ability_properties, [buff]);
        assert_eq!(modifier.duration, Some(Duration::from_secs(5)));
    }

    #[test]
    fn a_resisted_state_shortens_the_modifier_duration_on_its_holder() {
        let mut meta = Meta::new();
        let world = &mut meta.harness.world;
        let id = add_ability(
            world,
            meta.avatar,
            GUARDED,
            DEFAULT_OVERRIDE,
            Origin::Client,
        )
        .unwrap();
        let context = ResistanceContext::Ability(id);
        let frozen = vec![AbilityState::ElementFrozen];
        attach_resistance(world, meta.avatar, context, meta.avatar, frozen, 0.5);

        for (modifier_id, local_id) in [(7, 5), (8, 3)] {
            let head = AbilityInvokeEntryHead {
                instanced_ability_id: id.0,
                instanced_modifier_id: modifier_id,
                ..AbilityInvokeEntryHead::default()
            };
            let change = AbilityMetaModifierChange {
                modifier_local_id: local_id,
                ..AbilityMetaModifierChange::default()
            };

            meta.run(head, AbilityData::AbilityMetaModifierChange(change))
                .unwrap();
        }

        assert_eq!(
            meta.modifier(7).unwrap().duration,
            Some(Duration::from_millis(2500))
        );
        assert_eq!(
            meta.modifier(8).unwrap().duration,
            Some(Duration::from_secs(5))
        );
    }

    #[test]
    fn modifier_change_removed_removes_the_modifier() {
        let mut meta = Meta::new();
        add_guarded(&mut meta, 7).unwrap();
        let removed = AbilityMetaModifierChange {
            action: ModifierAction::REMOVED,
            ..AbilityMetaModifierChange::default()
        };

        meta.run(
            on_modifier(7),
            AbilityData::AbilityMetaModifierChange(removed.clone()),
        )
        .unwrap();
        let again = meta.run(
            on_modifier(7),
            AbilityData::AbilityMetaModifierChange(removed),
        );

        assert!(meta.modifier(7).is_none());
        assert!(matches!(
            again,
            Err(AbilityError::NoModifier(_, InstancedModifierId(7)))
        ));
    }

    /// The avatar with `HEAL_BUFF` added and still waiting on its modifier, and the buff's uid.
    fn with_pending_heal(meta: &mut Meta) -> u32 {
        let world = &mut meta.harness.world;
        let now = world.resource::<WallClock>().now();
        let player = world.resource::<PlayerIndex>().get(OWNER).unwrap();
        world
            .entity_mut(player)
            .insert(PausableClock::new(1_000_000, now));
        add_avatar_buff(world, meta.avatar, HEAL_BUFF, 0).unwrap();

        let buff = heal_buff(meta);
        assert!(!buff.modifier_added);

        buff.uid.0
    }

    fn heal_buff(meta: &Meta) -> AvatarBuff {
        let buffs = meta.harness.world.get::<ServerBuffs>(meta.avatar).unwrap();
        *buffs.iter().next().unwrap()
    }

    fn buff_change(uid: u32, modifier_id: u32) -> (AbilityInvokeEntryHead, AbilityData) {
        let head = AbilityInvokeEntryHead {
            instanced_modifier_id: modifier_id,
            server_buff_uid: uid,
            ..AbilityInvokeEntryHead::default()
        };
        let change = AbilityMetaModifierChange {
            parent_ability_name: Some(named("Test_Guarded")),
            server_buff_uid: uid,
            ..AbilityMetaModifierChange::default()
        };

        (head, AbilityData::AbilityMetaModifierChange(change))
    }

    #[test]
    fn an_added_server_buff_modifier_records_the_buff_as_added() {
        let mut meta = Meta::new();
        let uid = with_pending_heal(&mut meta);
        let (head, change) = buff_change(uid, 3);

        meta.run(head, change).unwrap();

        assert!(heal_buff(&meta).modifier_added);
        assert_eq!(meta.modifier(3).unwrap().server_buff_uid, uid);
    }

    #[test]
    fn a_server_buff_modifier_that_fails_to_apply_leaves_the_buff_pending() {
        let mut meta = Meta::new();
        let uid = with_pending_heal(&mut meta);
        let (head, change) = buff_change(uid, 0);

        let error = meta.run(head, change).unwrap_err();

        assert!(matches!(error, AbilityError::ModifierIdRange(0)));
        assert!(!heal_buff(&meta).modifier_added);
    }

    #[test]
    fn modifier_change_without_an_instance_falls_back_to_the_named_config() {
        let mut meta = Meta::new();
        let change = AbilityMetaModifierChange {
            parent_ability_name: Some(named("Test_Guarded")),
            modifier_local_id: 0,
            ..AbilityMetaModifierChange::default()
        };

        meta.run(
            on_modifier(3),
            AbilityData::AbilityMetaModifierChange(change),
        )
        .unwrap();

        assert_eq!(meta.modifier(3).unwrap().state, None);
    }

    #[test]
    fn modifier_change_without_an_instance_finds_a_config_named_by_hash() {
        let mut meta = Meta::new();
        let change = AbilityMetaModifierChange {
            parent_ability_name: Some(hashed("Test_Guarded")),
            parent_ability_override: Some(hashed("Default")),
            ..AbilityMetaModifierChange::default()
        };

        meta.run(
            on_modifier(3),
            AbilityData::AbilityMetaModifierChange(change),
        )
        .unwrap();

        let modifier = meta.modifier(3).unwrap();
        assert_eq!(modifier.parent_name, AbilityHash::of("Test_Guarded"));
        assert_eq!(modifier.parent_override, DEFAULT_OVERRIDE);
    }

    #[test]
    fn a_threshold_modifier_change_without_an_instance_reads_the_named_config_specials() {
        let mut meta = Meta::new();
        let change = AbilityMetaModifierChange {
            parent_ability_name: Some(named("Test_Guarded")),
            modifier_local_id: 2,
            ..AbilityMetaModifierChange::default()
        };

        meta.run(
            on_modifier(3),
            AbilityData::AbilityMetaModifierChange(change),
        )
        .unwrap();

        assert_eq!(meta.modifier(3).unwrap().hp_threshold_ratio, Some(0.25));
        let guards = meta.harness.world.get::<HpGuards>(meta.avatar).unwrap();
        assert_eq!(guards.hp_threshold_ratio, 0.25);
    }

    #[test]
    fn a_modifier_change_without_an_instance_reads_the_named_config_with_its_override_row() {
        let mut meta = Meta::new();
        let row = AbilityOverrideRow {
            ability_name: "Test_Guarded".to_owned(),
            param_name_list: vec!["LimboHPRatio".to_owned()],
            param_value_list: vec![0.5],
        };
        let tables = AbilityTables {
            special_overrides: SpecialOverrides::from_rows("test", vec![row]).unwrap(),
            ..crate::testing::ability_tables()
        };
        let mut pack = crate::testing::pack();
        pack.set_ability(tables);
        meta.harness.world.insert_resource(GameData(Arc::new(pack)));

        let change = AbilityMetaModifierChange {
            parent_ability_name: Some(named("Test_Guarded")),
            modifier_local_id: 2,
            ..AbilityMetaModifierChange::default()
        };
        meta.run(
            on_modifier(3),
            AbilityData::AbilityMetaModifierChange(change),
        )
        .unwrap();

        assert_eq!(meta.modifier(3).unwrap().hp_threshold_ratio, Some(0.75));
    }

    /// Max HP, HP and attack of a foe hurt to 400 of 1000 HP once it took the affix's modifier.
    fn foe_after_affix(pack: &Arc<ResourcePack>, ability: &str, modifier: &str) -> [f32; 3] {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 1000.0), (FightProp::BaseAttack, 100.0)]);
        let foe = stage.monster;
        let ctx = stage.harness.ctx(OWNER);
        let sender = crate::invoke::invoke_ctx(&stage.harness.world, &ctx).unwrap();
        let entity_id = stage.harness.entity_id(foe);
        let world = &mut stage.harness.world;
        world.insert_resource(GameData(Arc::clone(pack)));
        set_hp_ratio(world, foe, 0.4);

        let hash = AbilityHash::of(ability);
        let config = pack.ability().configs.by_hash(hash).unwrap();
        let index = config.modifiers.iter().position(|it| it.name == modifier);
        let id = add_ability(world, foe, hash, DEFAULT_OVERRIDE, Origin::Config).unwrap();
        let change = AbilityMetaModifierChange {
            modifier_local_id: i32::try_from(index.unwrap()).unwrap(),
            ..AbilityMetaModifierChange::default()
        };
        let head = AbilityInvokeEntryHead { instanced_modifier_id: 1, ..on(id.0) };
        let entry = AbilityInvokeEntry {
            head: Some(head),
            ability_data: AbilityData::AbilityMetaModifierChange(change),
            entity_id,
            ..AbilityInvokeEntry::default()
        };
        handle_state(world, &sender, foe, &entry).unwrap();
        stage.harness.settle();

        let props = stage.harness.world.get::<FightProps>(foe).unwrap();
        [FightProp::MaxHp, FightProp::CurHp, FightProp::CurAttack]
            .map(|prop| props.get(prop, Layer::WithAbility).round())
    }

    #[test]
    fn the_real_affixes_change_a_foe_by_their_override_rows_and_leave_its_bar_full() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };
        let config = ResourcesConfig { path: path.into() };
        // The area grants read the avatar and scene tables as the stage settles.
        let areas = [Area::Ability, Area::Avatar, Area::Scene];
        let pack = Arc::new(ResourcePack::load(&config, &areas).unwrap());

        // The affix of a lowered dungeon's ordinary foes, then a bounty boss's.
        let lowered = "MonsterAffix_Property_HpDecrease_MainQuestDungeon";
        let bounty = "MonsterAffix_PropertiesUp_ForHunting_Stage1_3";

        let weaker = foe_after_affix(&pack, lowered, &format!("UNIQUE_{lowered}"));
        assert_eq!(weaker, [700.0, 700.0, 60.0]);
        let stronger = foe_after_affix(&pack, bounty, &format!("UNIQUE_{bounty}"));
        assert_eq!(stronger, [2350.0, 2350.0, 100.0]);
    }

    #[test]
    fn modifier_change_with_an_unknown_local_id_fails() {
        let mut meta = Meta::new();
        let change = AbilityMetaModifierChange {
            parent_ability_name: Some(named("Test_Guarded")),
            modifier_local_id: 6,
            ..AbilityMetaModifierChange::default()
        };

        let error = meta
            .run(
                on_modifier(3),
                AbilityData::AbilityMetaModifierChange(change),
            )
            .unwrap_err();

        assert!(matches!(error, AbilityError::NoModifierConfig(hash, 6) if hash == GUARDED));
    }

    #[test]
    fn modifier_change_targets_the_parent_ability_on_target_id() {
        let mut meta = Meta::new();
        let scene = meta.sender.scene;
        let monster = meta.harness.monster(scene, OWNER);
        let parent = add_ability(
            &mut meta.harness.world,
            monster,
            GUARDED,
            DEFAULT_OVERRIDE,
            Origin::Config,
        )
        .unwrap();
        let head = AbilityInvokeEntryHead {
            target_id: meta.harness.entity_id(monster),
            instanced_ability_id: parent.0,
            instanced_modifier_id: 4,
            ..AbilityInvokeEntryHead::default()
        };

        let change = AbilityMetaModifierChange {
            modifier_local_id: 1,
            ..AbilityMetaModifierChange::default()
        };

        meta.run(head, AbilityData::AbilityMetaModifierChange(change))
            .unwrap();

        let modifier = meta.modifier(4).unwrap();
        assert_eq!(modifier.parent_entity, Some(monster));
        assert_eq!(modifier.parent_ability, parent);
    }

    /// The monster's `E_Element` on the avatar.
    ///
    /// Caster `Gauge` 4, `BuffRatio` 7.
    fn holder_element(
        defaults: DefaultAbilities,
        holder: &[(&str, f32)],
        overrides: &[(&str, f32)],
    ) -> AppliedModifier {
        let mut meta = Meta::new();
        let mut pack = crate::testing::pack();
        pack.set_ability(AbilityTables { defaults, ..crate::testing::ability_tables() });
        meta.harness.world.insert_resource(GameData(Arc::new(pack)));

        let scene = meta.sender.scene;
        let monster = meta.harness.monster(scene, OWNER);
        let world = &mut meta.harness.world;
        let parent =
            add_ability(world, monster, GUARDED, DEFAULT_OVERRIDE, Origin::Config).unwrap();
        set_dynamic_value(world, monster, key_hash("Gauge"), 4.0);
        set_dynamic_value(world, monster, key_hash("BuffRatio"), 7.0);
        for (key, value) in holder {
            set_dynamic_value(world, meta.avatar, key_hash(key), *value);
        }

        let mut abilities = world.get_mut::<Abilities>(monster).unwrap();
        let instance = abilities.get_mut(parent).unwrap();
        for (key, value) in overrides {
            instance.overrides.set(key_hash(key), *value);
        }

        let head = AbilityInvokeEntryHead {
            target_id: meta.harness.entity_id(monster),
            instanced_ability_id: parent.0,
            instanced_modifier_id: 5,
            ..AbilityInvokeEntryHead::default()
        };

        let change = AbilityMetaModifierChange {
            modifier_local_id: 4,
            ..AbilityMetaModifierChange::default()
        };

        meta.run(head, AbilityData::AbilityMetaModifierChange(change))
            .unwrap();

        meta.modifier(5).unwrap()
    }

    fn level_element() -> DefaultAbilities {
        DefaultAbilities {
            level_element_abilities: vec!["Test_Guarded".to_owned()],
            ..DefaultAbilities::default()
        }
    }

    const HOLDER: [(&str, f32); 2] = [("Gauge", 2.0), ("BuffRatio", 3.0)];

    #[test]
    fn a_level_element_or_global_value_modifier_reads_the_holder_s_global_values() {
        let level_element = holder_element(level_element(), &HOLDER, &[]);
        let global_value = DefaultAbilities {
            evaluate_global_value_abilities: vec!["Test_Guarded".to_owned()],
            ..DefaultAbilities::default()
        };

        let global_value = holder_element(global_value, &HOLDER, &[]);

        for modifier in [level_element, global_value] {
            assert_eq!(modifier.element, Some((AbilityHash::of("Fire"), 2.0)));
            assert_eq!(modifier.duration, Some(Duration::from_secs(3)));
        }
    }

    #[test]
    fn the_override_map_beats_the_holder_s_global_values() {
        let overrides = [("Gauge", 6.0), ("BuffRatio", 5.0)];
        let modifier = holder_element(level_element(), &HOLDER, &overrides);

        assert_eq!(modifier.element, Some((AbilityHash::of("Fire"), 6.0)));
        assert_eq!(modifier.duration, Some(Duration::from_secs(5)));
    }

    #[test]
    fn a_key_the_holder_lacks_falls_through_to_the_specials_then_the_caster() {
        let modifier = holder_element(level_element(), &[("Range", 1.0)], &[]);

        assert_eq!(modifier.element, Some((AbilityHash::of("Fire"), 4.0)));
        assert_eq!(modifier.duration, Duration::try_from_secs_f32(0.1).ok());
    }

    #[test]
    fn an_ordinary_modifier_reads_the_caster_s_global_values_after_the_specials() {
        let modifier = holder_element(DefaultAbilities::default(), &HOLDER, &[]);

        assert_eq!(modifier.element, Some((AbilityHash::of("Fire"), 4.0)));
        assert_eq!(modifier.duration, Duration::try_from_secs_f32(0.1).ok());
    }

    #[test]
    fn an_ammunition_box_is_told_apart_from_a_shot() {
        let mut meta = Meta::new();
        for (delta, is_supply) in [(-1, false), (75, true)] {
            let changes = vec![AbilityTpsAmmunitionChange {
                ammunition_id: 1001,
                delta,
                ..AbilityTpsAmmunitionChange::default()
            }];
            let update = AbilityMetaUpdateTpsWeaponAmmunition {
                change_list: changes.clone(),
                is_stock_change: is_supply,
                ..AbilityMetaUpdateTpsWeaponAmmunition::default()
            };

            let data = AbilityData::AbilityMetaUpdateTpsWeaponAmmunition(update);
            meta.run(on(1), data).unwrap();
            meta.harness.settle();

            let told = AmmunitionChanged {
                uid: OWNER,
                avatar: meta.avatar,
                changes,
                is_supply,
            };
            assert_eq!(meta.harness.events().last(), Some(&told));
        }
    }

    #[test]
    fn modifier_change_with_an_unknown_target_uses_the_named_config_and_no_parent() {
        let mut meta = Meta::new();
        let unknown = EntityId::new(EntityCategory::Monster, 999);
        let head = AbilityInvokeEntryHead {
            target_id: unknown.unwrap().raw(),
            instanced_ability_id: 1,
            instanced_modifier_id: 4,
            ..AbilityInvokeEntryHead::default()
        };

        let change = AbilityMetaModifierChange {
            parent_ability_name: Some(named("Test_Guarded")),
            modifier_local_id: 1,
            ..AbilityMetaModifierChange::default()
        };

        meta.run(head, AbilityData::AbilityMetaModifierChange(change))
            .unwrap();

        let remove = AbilityData::Raw {
            argument: AbilityInvokeArgument::ABILITY_META_REMOVE_ABILITY,
            origin: 0,
            bytes: Vec::new(),
        };

        meta.run(on(1), remove).unwrap();

        let modifier = meta.modifier(4).unwrap();
        assert_eq!(modifier.parent_name, GUARDED);
        assert_eq!(modifier.parent_entity, None);
        assert_eq!(modifier.state, Some(AbilityState::Invincible));
        let sync = crate::sync::ability_sync_state(&meta.harness.world, meta.avatar);
        assert_eq!(sync.applied_modifiers[0].parent_ability_entity_id, 0);
    }

    #[test]
    fn after_a_raw_added_ability_a_missing_parent_is_unseen_not_unknown() {
        let mut meta = Meta::new();
        let add = AbilityData::Raw {
            argument: AbilityInvokeArgument::ABILITY_META_ADD_NEW_ABILITY,
            origin: 72,
            bytes: Vec::new(),
        };

        let change = AbilityData::AbilityMetaModifierChange(AbilityMetaModifierChange {
            modifier_local_id: 1,
            ..AbilityMetaModifierChange::default()
        });

        let head = AbilityInvokeEntryHead {
            instanced_ability_id: 40,
            instanced_modifier_id: 4,
            ..AbilityInvokeEntryHead::default()
        };

        let before = meta.run(head.clone(), change.clone()).unwrap_err();
        meta.run(on(0), add).unwrap();
        let after = meta.run(head, change).unwrap_err();

        assert!(matches!(before, AbilityError::UnknownAbility(_)));
        assert!(matches!(
            after,
            AbilityError::Unseen(_, InstancedAbilityId(40))
        ));
    }

    #[test]
    fn special_float_argument_sets_the_instance_argument() {
        let mut meta = Meta::new();
        let argument = |is_on| AbilityMetaSpecialFloatArgument {
            argument_value: 3.5,
            is_on,
            ..AbilityMetaSpecialFloatArgument::default()
        };

        meta.run(
            on(1),
            AbilityData::AbilityMetaSpecialFloatArgument(argument(true)),
        )
        .unwrap();
        assert_eq!(meta.instance(1).special_argument, Some(3.5));
        meta.run(
            on(1),
            AbilityData::AbilityMetaSpecialFloatArgument(argument(false)),
        )
        .unwrap();
        assert_eq!(meta.instance(1).special_argument, None);
    }

    #[test]
    fn override_param_sets_and_clear_override_param_removes_one_override() {
        let mut meta = Meta::new();

        meta.run(
            on(1),
            AbilityData::AbilityMetaOverrideParam(scalar("Range", 2.0)),
        )
        .unwrap();
        meta.run(
            on(1),
            AbilityData::AbilityMetaOverrideParam(scalar("Speed", 4.0)),
        )
        .unwrap();
        assert_eq!(meta.instance(1).overrides.get(key_hash("Range")), Some(2.0));
        meta.run(
            on(1),
            AbilityData::AbilityMetaClearOverrideParam(named("Range")),
        )
        .unwrap();

        let overrides = meta.instance(1).overrides;
        assert_eq!(overrides.get(key_hash("Range")), None);
        assert_eq!(overrides.get(key_hash("Speed")), Some(4.0));
    }

    #[test]
    fn an_override_on_a_missing_instance_fails() {
        let mut meta = Meta::new();

        let error = meta
            .run(
                on(99),
                AbilityData::AbilityMetaOverrideParam(scalar("Range", 2.0)),
            )
            .unwrap_err();

        assert!(matches!(
            error,
            AbilityError::NoInstance(_, InstancedAbilityId(99))
        ));
    }

    #[test]
    fn reinit_override_map_replaces_the_map() {
        let mut meta = Meta::new();
        meta.run(
            on(1),
            AbilityData::AbilityMetaOverrideParam(scalar("Range", 2.0)),
        )
        .unwrap();
        let map = AbilityMetaReInitOverrideMap {
            override_map: vec![scalar("Speed", 4.0)],
            ..AbilityMetaReInitOverrideMap::default()
        };

        meta.run(on(1), AbilityData::AbilityMetaReinitOverridemap(map))
            .unwrap();

        let overrides = meta.instance(1).overrides;
        assert_eq!(overrides.get(key_hash("Range")), None);
        assert_eq!(overrides.get(key_hash("Speed")), Some(4.0));
    }

    #[test]
    fn override_keys_sent_by_name_are_remembered_and_hashed_ones_not() {
        let mut meta = Meta::new();
        let hashed = AbilityScalarValueEntry {
            key: Some(AbilityString {
                r#type: Some(ability_string::Type::Hash(key_hash("Hidden").0.0)),
                ..AbilityString::default()
            }),
            ..scalar("Hidden", 1.0)
        };

        let map = AbilityMetaReInitOverrideMap {
            override_map: vec![scalar("Speed", 4.0), hashed],
            ..AbilityMetaReInitOverrideMap::default()
        };

        meta.run(
            on(1),
            AbilityData::AbilityMetaOverrideParam(scalar("Range", 2.0)),
        )
        .unwrap();
        meta.run(on(1), AbilityData::AbilityMetaReinitOverridemap(map))
            .unwrap();

        let names = meta.harness.world.resource::<KeyNames>();
        assert_eq!(names.get(key_hash("Range")), Some("Range"));
        assert_eq!(names.get(key_hash("Speed")), Some("Speed"));
        assert_eq!(names.get(key_hash("Hidden")), None);
    }

    #[test]
    fn global_float_value_sets_and_clear_removes_the_global_value() {
        let mut meta = Meta::new();

        meta.run(
            on(0),
            AbilityData::AbilityMetaGlobalFloatValue(scalar("Charge", 1.0)),
        )
        .unwrap();
        let values = meta.harness.world.get::<GlobalValues>(meta.avatar).unwrap();
        assert_eq!(values.get(key_hash("Charge")), Some(1.0));
        meta.run(
            on(0),
            AbilityData::AbilityMetaClearGlobalFloatValue(named("Charge")),
        )
        .unwrap();

        let values = meta.harness.world.get::<GlobalValues>(meta.avatar).unwrap();
        assert_eq!(values.get(key_hash("Charge")), None);
    }

    #[test]
    fn add_new_ability_adds_a_client_instance_with_its_id_and_overrides() {
        let mut meta = Meta::new();
        let added = |id| AbilityMetaAddAbility {
            ability: Some(AbilityAppliedAbility {
                ability_name: Some(named("Test_Shield")),
                override_map: vec![scalar("Range", 2.0)],
                instanced_ability_id: id,
                ..AbilityAppliedAbility::default()
            }),
            ..AbilityMetaAddAbility::default()
        };

        meta.run(on(0), AbilityData::AbilityMetaAddNewAbility(added(40)))
            .unwrap();
        meta.run(on(0), AbilityData::AbilityMetaAddNewAbility(added(0)))
            .unwrap();

        let instance = meta.instance(40);
        assert_eq!(instance.config.hash, SHIELD);
        assert_eq!(instance.origin, Origin::Client);
        assert_eq!(instance.override_name, DEFAULT_OVERRIDE);
        assert_eq!(instance.overrides.get(key_hash("Range")), Some(2.0));
        assert_eq!(meta.instance(41).config.hash, SHIELD);
        let names = meta.harness.world.resource::<KeyNames>();
        assert_eq!(names.get(key_hash("Range")), Some("Range"));
    }

    #[test]
    fn add_new_ability_reads_its_name_and_overrides_by_hash_too() {
        let mut meta = Meta::new();
        let range = AbilityScalarValueEntry { key: Some(hashed("Range")), ..scalar("Range", 2.0) };
        let added = AbilityMetaAddAbility {
            ability: Some(AbilityAppliedAbility {
                ability_name: Some(hashed("Test_Shield")),
                ability_override: Some(hashed("Default")),
                override_map: vec![range],
                instanced_ability_id: 40,
                ..AbilityAppliedAbility::default()
            }),
            ..AbilityMetaAddAbility::default()
        };

        meta.run(on(0), AbilityData::AbilityMetaAddNewAbility(added))
            .unwrap();

        let instance = meta.instance(40);
        assert_eq!(instance.config.hash, SHIELD);
        assert_eq!(instance.override_name, DEFAULT_OVERRIDE);
        assert_eq!(instance.overrides.get(key_hash("Range")), Some(2.0));
    }

    #[test]
    fn a_client_added_ability_gets_the_override_rows_values_before_its_added_hooks() {
        let mut meta = Meta::new();
        let row = AbilityOverrideRow {
            ability_name: "Test_Guarded".to_owned(),
            param_name_list: vec!["LimboHPRatio".to_owned()],
            param_value_list: vec![0.5],
        };

        let tables = AbilityTables {
            special_overrides: SpecialOverrides::from_rows("test", vec![row]).unwrap(),
            ..crate::testing::ability_tables()
        };

        let mut pack = crate::testing::pack();
        pack.set_ability(watch_guarded_adds(&mut meta.harness.world, tables));
        meta.harness.world.insert_resource(GameData(Arc::new(pack)));
        let added = AbilityMetaAddAbility {
            ability: Some(AbilityAppliedAbility {
                ability_name: Some(named("Test_Guarded")),
                instanced_ability_id: 40,
                ..AbilityAppliedAbility::default()
            }),
            ..AbilityMetaAddAbility::default()
        };

        meta.run(on(0), AbilityData::AbilityMetaAddNewAbility(added))
            .unwrap();

        let instance = meta.instance(40);
        assert_eq!(
            instance.server_overrides.get(key_hash("LimboHPRatio")),
            Some(0.75)
        );
        assert_eq!(instance.overrides.get(key_hash("LimboHPRatio")), None);
        let seen = &meta.harness.world.resource::<SeenOnAdd>().0;
        assert_eq!(seen, &[Some(0.75)]);
    }

    #[test]
    fn the_client_echo_of_an_embryo_keeps_it_in_the_control_block() {
        let mut meta = Meta::new();
        let embryo = meta.instance(1);
        assert_eq!(embryo.config.hash, AVATAR_CONFIG_ABILITY);
        let mut abilities = meta
            .harness
            .world
            .get_mut::<Abilities>(meta.avatar)
            .unwrap();
        let instance = abilities.get_mut(InstancedAbilityId(1)).unwrap();
        instance.server_overrides.set(key_hash("Talent"), 1.0);

        let echo = AbilityMetaAddAbility {
            ability: Some(AbilityAppliedAbility {
                ability_name: Some(named("Avatar_Test_Config")),
                override_map: vec![scalar("Range", 2.0)],
                instanced_ability_id: 1,
                ..AbilityAppliedAbility::default()
            }),
            ..AbilityMetaAddAbility::default()
        };

        meta.run(on(0), AbilityData::AbilityMetaAddNewAbility(echo))
            .unwrap();

        let instance = meta.instance(1);
        assert_eq!(instance.origin, embryo.origin);
        assert_eq!(instance.server_overrides.get(key_hash("Talent")), Some(1.0));
        assert_eq!(instance.overrides.get(key_hash("Range")), Some(2.0));
        let block = ability_control_block(&meta.harness.world, meta.avatar);
        assert_eq!(block.ability_embryo_list[0].ability_id, 1);
    }

    #[test]
    fn the_client_echo_of_an_embryo_sets_the_map_its_modifiers_read() {
        let mut meta = Meta::new();
        let world = &mut meta.harness.world;
        let id = add_ability(
            world,
            meta.avatar,
            GUARDED,
            DEFAULT_OVERRIDE,
            Origin::Granted,
        )
        .unwrap();
        let mut abilities = world.get_mut::<Abilities>(meta.avatar).unwrap();
        let instance = abilities.get_mut(id).unwrap();
        instance.overrides.set(key_hash("Stale"), 1.0);
        let echo = AbilityMetaAddAbility {
            ability: Some(AbilityAppliedAbility {
                ability_name: Some(named("Test_Guarded")),
                override_map: vec![scalar("BuffRatio", 0.25)],
                instanced_ability_id: id.0,
                ..AbilityAppliedAbility::default()
            }),
            ..AbilityMetaAddAbility::default()
        };

        let head = AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            instanced_modifier_id: 7,
            ..AbilityInvokeEntryHead::default()
        };

        let change = AbilityMetaModifierChange {
            modifier_local_id: 3,
            ..AbilityMetaModifierChange::default()
        };

        meta.run(on(0), AbilityData::AbilityMetaAddNewAbility(echo))
            .unwrap();
        meta.run(head, AbilityData::AbilityMetaModifierChange(change))
            .unwrap();

        let instance = meta.instance(id.0);
        assert_eq!(instance.origin, Origin::Granted);
        assert_eq!(instance.overrides.get(key_hash("Stale")), None);
        let buff = props::ModifierProperty {
            prop: "Actor_AttackRatio",
            value: 0.25,
            limited: false,
        };

        assert_eq!(meta.modifier(7).unwrap().ability_properties, [buff]);
    }

    #[test]
    fn a_client_add_of_another_name_at_an_embryo_id_is_refused() {
        let mut meta = Meta::new();
        let before = ability_control_block(&meta.harness.world, meta.avatar);
        let added = AbilityMetaAddAbility {
            ability: Some(AbilityAppliedAbility {
                ability_name: Some(named("Test_Shield")),
                instanced_ability_id: 1,
                ..AbilityAppliedAbility::default()
            }),
            ..AbilityMetaAddAbility::default()
        };

        let error = meta
            .run(on(0), AbilityData::AbilityMetaAddNewAbility(added))
            .unwrap_err();

        assert!(matches!(
            error,
            AbilityError::HeldEmbryo(_, InstancedAbilityId(1))
        ));
        assert_eq!(meta.instance(1).config.hash, AVATAR_CONFIG_ABILITY);
        let block = ability_control_block(&meta.harness.world, meta.avatar);
        assert_eq!(block, before);
    }

    #[test]
    fn a_client_add_at_an_embryo_id_the_client_removed_is_accepted() {
        let mut meta = Meta::new();
        let before = ability_control_block(&meta.harness.world, meta.avatar);
        let remove = AbilityData::Raw {
            argument: AbilityInvokeArgument::ABILITY_META_REMOVE_ABILITY,
            origin: 0,
            bytes: Vec::new(),
        };

        meta.run(on(1), remove).unwrap();
        let added = AbilityMetaAddAbility {
            ability: Some(AbilityAppliedAbility {
                ability_name: Some(named("Test_Shield")),
                instanced_ability_id: 1,
                ..AbilityAppliedAbility::default()
            }),
            ..AbilityMetaAddAbility::default()
        };

        meta.run(on(0), AbilityData::AbilityMetaAddNewAbility(added))
            .unwrap();

        assert_eq!(meta.instance(1).config.hash, SHIELD);
        assert_eq!(meta.instance(1).origin, Origin::Client);
        let block = ability_control_block(&meta.harness.world, meta.avatar);
        assert_eq!(block, before);
    }

    #[test]
    fn a_client_remove_of_an_embryo_leaves_the_control_block_whole() {
        let mut meta = Meta::new();
        let before = ability_control_block(&meta.harness.world, meta.avatar);
        let remove = AbilityData::Raw {
            argument: AbilityInvokeArgument::ABILITY_META_REMOVE_ABILITY,
            origin: 0,
            bytes: Vec::new(),
        };

        meta.run(on(1), remove).unwrap();

        let block = ability_control_block(&meta.harness.world, meta.avatar);
        assert_eq!(before.ability_embryo_list[0].ability_id, 1);
        assert_eq!(block, before);
    }

    #[test]
    fn remove_ability_removes_the_head_instance() {
        let mut meta = Meta::new();
        let remove = AbilityData::Raw {
            argument: AbilityInvokeArgument::ABILITY_META_REMOVE_ABILITY,
            origin: 0,
            bytes: Vec::new(),
        };

        assert_eq!(meta.instance(1).config.hash, AVATAR_CONFIG_ABILITY);

        meta.run(on(1), remove).unwrap();

        let abilities = meta.harness.world.get::<Abilities>(meta.avatar).unwrap();
        assert!(abilities.get(InstancedAbilityId(1)).is_none());
    }

    #[test]
    fn set_modifier_apply_entity_sets_the_apply_entity() {
        let mut meta = Meta::new();
        add_guarded(&mut meta, 7).unwrap();
        let apply = AbilityMetaSetModifierApplyEntityId {
            apply_entity_id: 12,
            ..AbilityMetaSetModifierApplyEntityId::default()
        };

        meta.run(
            on_modifier(7),
            AbilityData::AbilityMetaSetModifierApplyEntity(apply),
        )
        .unwrap();

        assert_eq!(meta.modifier(7).unwrap().apply_entity_id, 12);
    }

    #[test]
    fn modifier_durability_change_updates_the_durability() {
        let mut meta = Meta::new();
        add_guarded(&mut meta, 7).unwrap();
        let change = AbilityMetaModifierDurabilityChange {
            remain_durability: 20.0,
            reduce_durability: 0.5,
            ..AbilityMetaModifierDurabilityChange::default()
        };

        meta.run(
            on_modifier(7),
            AbilityData::AbilityMetaModifierDurabilityChange(change.clone()),
        )
        .unwrap();
        let missing = meta.run(
            on_modifier(8),
            AbilityData::AbilityMetaModifierDurabilityChange(change),
        );

        let durability = meta.modifier(7).unwrap().durability.unwrap();
        assert_eq!((durability.remaining, durability.reduce_ratio), (20.0, 0.5));
        assert!(matches!(missing, Err(AbilityError::NoModifier(..))));
    }

    #[test]
    fn an_empty_7_2_durability_change_keeps_the_stored_durability() {
        let mut meta = Meta::new();
        add_guarded(&mut meta, 7).unwrap();
        let empty = || {
            AbilityData::AbilityMetaModifierDurabilityChange(
                AbilityMetaModifierDurabilityChange::default(),
            )
        };

        let change = AbilityMetaModifierDurabilityChange {
            remain_durability: 20.0,
            reduce_durability: 0.5,
            ..AbilityMetaModifierDurabilityChange::default()
        };

        meta.run(on_modifier(7), empty()).unwrap();
        assert_eq!(meta.modifier(7).unwrap().durability, None);
        meta.run(
            on_modifier(7),
            AbilityData::AbilityMetaModifierDurabilityChange(change),
        )
        .unwrap();
        meta.run(on_modifier(7), empty()).unwrap();

        let durability = meta.modifier(7).unwrap().durability.unwrap();
        assert_eq!((durability.remaining, durability.reduce_ratio), (20.0, 0.5));
    }

    #[test]
    fn durability_is_zero_marks_the_modifier() {
        let mut meta = Meta::new();
        add_guarded(&mut meta, 7).unwrap();
        let zero = AbilityMetaDurabilityIsZero {
            is_zero: true,
            ..AbilityMetaDurabilityIsZero::default()
        };

        meta.run(
            on_modifier(7),
            AbilityData::AbilityMetaDurabilityIsZero(zero),
        )
        .unwrap();

        assert!(meta.modifier(7).unwrap().is_durability_zero);
    }

    #[test]
    fn trigger_element_reaction_records_the_reaction() {
        let mut meta = Meta::new();
        let scene = meta.harness.big_world();
        let monster = meta.harness.monster(scene, OWNER);
        let trigger = AbilityMetaTriggerElementReaction {
            trigger_entity_id: meta.harness.entity_id(meta.avatar),
            element_reaction_type: 3,
            ..AbilityMetaTriggerElementReaction::default()
        };

        let entry = AbilityInvokeEntry {
            head: Some(on(0)),
            ability_data: AbilityData::AbilityMetaTriggerElementReaction(trigger),
            entity_id: meta.harness.entity_id(monster),
            ..AbilityInvokeEntry::default()
        };

        handle_state(&mut meta.harness.world, &meta.sender, monster, &entry).unwrap();
        meta.harness.settle();

        let triggered = ElementReactionTriggered {
            target: monster,
            source: meta.avatar,
            reaction: ReactionType(3),
            source_uid: Some(OWNER),
            by_avatar: true,
        };

        assert_eq!(
            meta.harness.events::<ElementReactionTriggered>(),
            [triggered]
        );
    }

    #[test]
    fn set_pose_parameter_stores_it_for_late_joiners() {
        let mut meta = Meta::new();
        let pose = AbilityMetaSetPoseParameter {
            value: Some(AnimatorParameterValueInfoPair {
                name_id: 33,
                ..AnimatorParameterValueInfoPair::default()
            }),
            ..AbilityMetaSetPoseParameter::default()
        };

        meta.run(on(0), AbilityData::AbilityMetaSetPoseParameter(pose))
            .unwrap();

        let poses = meta
            .harness
            .world
            .get::<PoseParameters>(meta.avatar)
            .unwrap();
        assert!(poses.0.contains_key(&33));
    }

    fn special_energy_delta(delta: f32) -> AbilityData {
        let value = AbilityMetaAddSpecialEnergyValue {
            special_energy_delta: delta,
            ..AbilityMetaAddSpecialEnergyValue::default()
        };
        AbilityData::AbilityMetaAddSpecialEnergyValue(value)
    }

    #[test]
    fn a_special_energy_delta_moves_the_gauge_within_its_size() {
        let mut meta = Meta::new();
        let avatar = meta.avatar;
        let base = vec![
            (FightProp::BaseHp, 100.0),
            (FightProp::MaxSpecialEnergy, 100.0),
        ];
        let world = &mut meta.harness.world;
        world.entity_mut(avatar).entry::<PropSources>().or_default();
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        PropSources::set(&mut sources, PropSource::Base, PropMap(base));
        meta.harness.settle();
        let gauge = |meta: &Meta| {
            let props = meta.harness.world.get::<FightProps>(meta.avatar).unwrap();
            props.special_energy().unwrap().0
        };

        meta.run(on(0), special_energy_delta(45.0)).unwrap();
        assert_eq!(gauge(&meta), 45.0);
        meta.run(on(0), special_energy_delta(80.0)).unwrap();
        assert_eq!(gauge(&meta), 100.0);
        meta.run(on(0), special_energy_delta(-30.0)).unwrap();
        meta.run(on(0), special_energy_delta(f32::NAN)).unwrap();
        assert_eq!(gauge(&meta), 70.0);
    }
}
