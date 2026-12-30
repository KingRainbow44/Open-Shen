//! Ability runtime: instances, modifiers, values, the invoke stream and ability sync.

pub mod commands;
pub mod error;
pub mod exec;
pub mod grant;
pub mod instance;
pub mod invoke;
pub mod level_bank;
pub mod modifier;
pub mod sync;
pub mod values;

#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AbilityInvocationFixedNotify, AbilityInvocationsNotify, ClientAbilitiesInitFinishCombineNotify,
    ClientAbilityChangeNotify, ClientAbilityInitFinishNotify,
};
use open_shen_world_combat::CombatSet;
use open_shen_world_scene::info::{EntityInfoFn, InfoHooks, ResonanceResend};

pub use error::AbilityError;
pub use exec::actions::{
    AbilityCookRequested, AvatarCaptureRequested, AvatarSkillStarted, HpDebtHooks,
    PlayerTrainCalled, RegionalPlayVarHooks, UseItemFromAbility, add_magnet_power,
    equip_affix_list, modifier_applier, notify_affix_cooldowns, set_server_override,
};
pub use exec::mixins::{
    BlessedGroundChanged, HeldAreaLevel, MixinSlot, MixinSource, MixinState, MixinStates,
    PaintBoard, PhlogistonChange, PhlogistonChanged, PhlogistonOverflow, ShieldSourceNumUpdated,
    VehiclePhlogistonChanged, add_energy as add_snezhnaya_energy, held_area_level,
    held_energy as held_snezhnaya_energy, on_blessed_ground, synced_paint,
};
pub use exec::predicates::{
    FeatureTags, GadgetEntityType, PredicateCtx, PredicateFn, run_predicates,
};
pub use exec::{ActionFn, ExecCtx, ExecError, Executors, MixinFn, MixinHooks, UnimplementedStats};
pub use grant::group::{
    AbilityGroups, GroupTarget, SkillLock, ability_source_group, attach_ability_groups,
    attach_avatar_ability_groups, detach_ability_groups, detach_avatar_ability_groups,
    set_allow_use_skill, with_group_source,
};
pub use grant::lent::{lend_ability, take_back_ability};
pub use grant::team::init_server_entity_abilities;
pub use grant::{
    MonsterEmbryos, init_gadget_abilities, init_monster_abilities, init_play_team_abilities,
    sync_field_grants,
};
pub use instance::ids::{InstancedAbilityId, InstancedModifierId};
pub use instance::{
    Abilities, AbilityInstance, DEFAULT_OVERRIDE, InitState, Origin, add_ability, find_by_hash,
    remove_ability,
};
pub use invoke::meta::AmmunitionChanged;
pub use modifier::props::ModifierProperty;
pub use modifier::state::{
    AbilityStateChanged, AbilityStatePassed, AbilityStates, StateChange, StateTimerHooks,
    first_source,
};
pub use modifier::{
    AbilityConfig, AbilitySwitches, AppliedModifier, ModifierScope, Modifiers, apply_modifier,
    remove_modifier,
};
pub use open_shen_resources::{AbilityKey, key_hash};
pub use sync::{PoseParameters, ability_control_block, ability_sync_state, send_ability_change};
pub use values::{
    GlobalValueUpdate, GlobalValueUpdated, GlobalValues, OverrideMap, ServerDynamicValues,
    ServerGlobalValues, TeamServerGlobalValueChanged, add_server_global_value, dynamic_value,
    seed_server_global_values, send_global_value_update, server_value_write,
    set_server_dynamic_value, set_server_global_value,
};

pub const PLUGIN: Plugin = Plugin { name: "world-ability", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_world_combat::PLUGIN);
    r.add(open_shen_world_scene::PLUGIN);
    r.init_world(init_world);
    r.tick(|schedule| {
        schedule.add_systems(modifier::tick_modifiers.in_set(Phase::World));
    });

    r.react(|schedule| {
        schedule.add_systems(
            grant::sync_granted_abilities
                .in_set(Phase::World)
                .before(CombatSet::Recalc)
                .before(ResonanceResend),
        );
        schedule.add_systems(
            grant::area::sync_area_groups
                .in_set(Phase::World)
                .before(CombatSet::Recalc)
                .before(ResonanceResend),
        );
        schedule.add_systems(
            grant::zone::sync_zone_abilities
                .in_set(Phase::World)
                .before(grant::area::sync_area_groups),
        );
        schedule.add_systems(
            grant::zone::refresh_zone_abilities
                .in_set(Phase::World)
                .after(grant::area::sync_area_groups)
                .before(CombatSet::Recalc)
                .before(ResonanceResend),
        );
    });

    r.on_notify::<AbilityInvocationsNotify>(invoke::on_ability_invocations);
    r.on_notify::<AbilityInvocationFixedNotify>(invoke::on_ability_invocation_fixed);
    r.on_notify::<ClientAbilityInitFinishNotify>(invoke::init::on_init_finish);
    r.on_notify::<ClientAbilitiesInitFinishCombineNotify>(invoke::init::on_init_finish_combine);
    r.on_notify::<ClientAbilityChangeNotify>(invoke::init::on_ability_change);
    r.on_event(sync::on_transfer_finished);
    commands::register(r);
}

fn init_world(world: &mut World, _: &WorldInit) {
    world.init_resource::<AbilityConfig>();
    world.init_resource::<AbilitySwitches>();
    world.init_resource::<modifier::state::StateTimerHooks>();
    world.init_resource::<grant::MissingConfigs>();
    world.init_resource::<values::KeyNames>();
    exec::init(world);
    let mut hooks = world.resource_mut::<InfoHooks>();
    hooks.entity.push(sync::entity_info as EntityInfoFn);
    hooks.avatar_enter.push(sync::avatar_enter);
    hooks.team_avatar.push(sync::team_avatar);
    hooks.team_enter.push(sync::team_enter);
    hooks.mp_level_enter.push(sync::mp_level_enter);
    // Before the abilities, so the frigid ability's arrival finds the values already held.
    hooks.spawned.push(exec::mixins::seed_team_meter);
    hooks.spawned.push(exec::actions::seed_team_power);
    hooks
        .spawned
        .push(grant::team::init_server_entity_abilities);
    hooks
        .level_configs_changed
        .push(grant::team::level_configs_changed);
    hooks.avatar_entered.push(invoke::init::rebuild_abilities);
    hooks.avatar_left.push(invoke::init::clear_abilities);
    hooks.joining.push(grant::area::drop_on_scene_change);
    hooks.joining.push(grant::zone::drop_on_scene_change);
    hooks.joining.push(grant::lent::drop_on_scene_change);
    hooks.joining.push(level_bank::drop_on_scene_change);
    hooks.team_updated.push(grant::tell_field_grants);
}
