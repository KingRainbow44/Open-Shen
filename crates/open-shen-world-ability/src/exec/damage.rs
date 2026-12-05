//! S4: the hit's attack site and the damage mixins world-combat's recompute runs.

use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_proto::game::{AbilityIdentifier, AttackResult};
use open_shen_resources::{
    ActionParams, AttackInfo, ConfigEntity, ConfigMixin, ConfigPredicate, DynamicFloat,
    EliteShieldTable, MixinKind, MixinParams, ModifyDamageParams, PredicateParams, ResourcePack,
    ShieldParams, Site, is_unnamed, key_hash,
};
use open_shen_types::{AbilityHash, ElementType, EntityId, FightProp, LifeState};
use open_shen_world_combat::{
    AttackConfig, CombatLimits, DamageClamp, DamageHooks, DeadModifier, DieRecords, HitCalc,
    HitSource, HpGuards, KillHooks, Life, MixinHook, ShieldAbsorbed, notify_being_healed,
    original_player,
};
use open_shen_world_scene::ids::InScene;
use tracing::debug;

use crate::exec::actions::{land_heal, top_owner};
use crate::exec::lua::LuaCallHooks;
use crate::exec::mixins::{
    MixinSlot, MixinSource, MixinState, MixinStates, hook_ctx, hook_eval, mixin_slots,
    modifier_config, set_state, slot_config, slot_ctx,
};
use crate::exec::predicates::{GadgetEntityType, PredicateCtx, run_predicates, team_of};
use crate::exec::{ExecCtx, prop};
use crate::grant::MonsterConfigId;
use crate::ids::{InstancedAbilityId, InstancedModifierId};
use crate::instance::Abilities;
use crate::invoke::resolve;
use crate::modifier::{AppliedModifier, ModifierKey, ModifierScope, Modifiers};

/// Hit predicates whose input 7.2 leaves unmapped (`hit_pos_type`).
const UNREAD_PREDICATES: [&str; 1] = ["ByHitBoxType"];

/// 7.2 damage mixins with no 3.4 hook, on the defender's `onBeingHit`.
const DEFENDER_7_2: [&str; 10] = [
    "DamageLoanLendMixin",
    "DamageLoanPayMixin",
    "DamageShareMixin",
    "DamageShieldBarMixin",
    "FrequencyShieldBarMixin",
    "HPMapToShieldMixin",
    "ModifyBeHitDamageCountMixin",
    "ModifyBeHitNewElementReactionDamageCountMixin",
    "ModifyBeHitNewElementReactionDamageMixin",
    "RejectArkheHitMixin",
];

/// 7.2 damage mixins with no 3.4 hook, on the attacker's `onHittingOther`.
const ATTACKER_7_2: [&str; 4] = [
    "ModifyDamageCountAfterAmplifyReactionMixin",
    "ModifyNewElementReactionDamageCountMixin",
    "ModifyNewElementReactionDamageMixin",
    "StarSuperconductorAddHurtDeltaMixin",
];

/// 7.2 only: sets the area level the 7.2 client's override map values read.
const AREA_LEVEL_OVERRIDE: &str = "AreaLevelOverrideMixin";

/// The excel `type` of official `EntityType` 3, the only attacker `bulletWane` applies to.
const BULLET_TYPE: &str = "Bullet";

/// Official `AbilityMonsterDefendMixin`: a client number under this was a blocked hit.
const BLOCKED_DAMAGE: f32 = 0.01;

/// Official `tryCostEliteShield`'s floors for the cost minus ratio and the shield ratio.
const MIN_SHIELD_COST_MINUS: f32 = -0.999;
const MIN_SHIELD_RATIO: f32 = 0.001;

/// Official `checkConditionAndPredicates`, or `Unread` when a listed mixin hides a field.
enum Check {
    Skip,
    Apply,
    Unread,
}

pub(crate) fn install(world: &mut World) {
    let mut hooks = world.get_resource_or_init::<DamageHooks>();
    hooks.attack = Some(attack_site);
    hooks.mixins = Some(run_mixins);
    hooks.hit_source = Some(hit_source);
    world.get_resource_or_init::<KillHooks>().dead_modifiers = Some(dead_modifiers);
}

/// Official `AttackResult::fromClient`'s lookups: the caster's ability, then the modifier.
fn hit_source(world: &World, scene: Entity, id: &AbilityIdentifier) -> HitSource {
    let ability = InstancedAbilityId(id.instanced_ability_id);
    let config = resolve(world, scene, id.ability_caster_id)
        .and_then(|caster| world.get::<Abilities>(caster))
        .and_then(|abilities| abilities.get(ability))
        .map(|instance| instance.config.clone());
    let Some(config) = config else {
        return HitSource::default();
    };

    HitSource {
        ability: Some(config),
        local_id: id.local_id,
        applier: modifier_applier(world, scene, id),
        ..HitSource::default()
    }
}

fn modifier_applier(world: &World, scene: Entity, id: &AbilityIdentifier) -> Option<EntityId> {
    let scope = ModifierScope::from(id.is_serverbuff_modifier);
    let key = (scope, InstancedModifierId(id.instanced_modifier_id));
    let living = resolve(world, scene, id.modifier_owner_id).and_then(|owner| {
        let applied = world.get::<Modifiers>(owner)?.get(key)?;
        applier_of(world, owner, applied)
    });

    living.or_else(|| recorded_applier(world, scene, id.modifier_owner_id, key))
}

/// Official `ActorModifier::getApplyEntityId`, else the owner.
fn applier_of(world: &World, owner: Entity, applied: &AppliedModifier) -> Option<EntityId> {
    match applied.apply_entity_id {
        0 => world.get::<InScene>(owner).map(|in_scene| in_scene.id),
        raw => Some(EntityId::from_raw(raw)),
    }
}

/// The 7.2 client keeps naming a chain's modifier after an earlier hit killed its owner.
fn recorded_applier(
    world: &World,
    scene: Entity,
    owner: u32,
    (scope, id): ModifierKey,
) -> Option<EntityId> {
    let now = world.resource::<WallClock>().now();
    let record = world
        .resource::<DieRecords>()
        .find(scene, EntityId::from_raw(owner), now)?;

    record.modifier_applier(scope == ModifierScope::ServerBuff, id.0)
}

/// World-combat's `KillHooks::dead_modifiers`.
fn dead_modifiers(world: &World, entity: Entity) -> Vec<DeadModifier> {
    let Some(modifiers) = world.get::<Modifiers>(entity) else {
        return Vec::new();
    };

    modifiers
        .iter()
        .filter_map(|applied| {
            Some(DeadModifier {
                server_buff: applied.scope == ModifierScope::ServerBuff,
                instanced_modifier_id: applied.id.0,
                applier: applier_of(world, entity, applied)?,
            })
        })
        .collect()
}

fn recompute_on(world: &World) -> bool {
    world
        .get_resource::<CombatLimits>()
        .is_some_and(|limits| limits.recompute_damage)
}

/// Official `AttackResult::fromClient`'s attack; None keeps the client's number.
fn attack_site(world: &mut World, attack: &AttackResult, attacker: Entity) -> Option<AttackConfig> {
    let world = &*world;
    if !recompute_on(world) {
        return None;
    }
    if attack.hashed_anim_event_id != 0 {
        return anim_event_attack(world, attack, attacker);
    }
    if !attack.anim_event_id.is_empty() {
        return kept(
            &attack.anim_event_id,
            "an anim event attack without its hash",
        );
    }
    if attack.use_gadget_damage_action {
        return gadget_damage_attack(world, attack, attacker);
    }
    let Some(id) = attack.ability_identifier.as_ref() else {
        return kept("an attack", "it names no ability identifier");
    };
    if id.instanced_ability_id == 0 {
        return kept("a modifier attack", "official finds no ability for it");
    }
    let Some(&InScene { scene, .. }) = world.get::<InScene>(attacker) else {
        return kept("an attack", "the attacker is not in a scene");
    };
    let Some(caster) = resolve(world, scene, id.ability_caster_id) else {
        return kept("an attack", "its caster does not resolve");
    };
    let ability = InstancedAbilityId(id.instanced_ability_id);
    let instance = world
        .get::<Abilities>(caster)
        .and_then(|abilities| abilities.get(ability));
    let Some(config) = instance.map(|instance| instance.config.clone()) else {
        return kept("an attack", "its caster holds no such ability");
    };
    let data = world.resource::<GameData>().0.clone();
    let defaults = &data.ability().defaults;
    if defaults.is_level_element_ability(&config.name) {
        return kept(&config.name, "a level element ability");
    }
    let Some(Site::Action(action)) = config.sites.get(id.local_id) else {
        return kept(&config.name, "its hit site is no action");
    };
    let info = match &action.params {
        ActionParams::Attack(info) => &**info,
        ActionParams::AttackTargetMap(map) => match map.get(&attack.target_type) {
            Some(info) => info,
            None => {
                return kept(
                    &config.name,
                    "its target map has no attack for the target type",
                );
            }
        },
        _ => return kept(&config.name, "its hit site is no attack"),
    };

    let ctx = hook_ctx(caster, caster, ability, None);
    let float =
        |value: &DynamicFloat| Some(crate::exec::eval(world, &ctx, &action.type_name, value));
    fill(world, attack, attacker, (&config.name, ""), info, float)
}

/// Official `findAttackEventConfig`: the attacker config's anim event of the hit's hash.
fn anim_event_attack(
    world: &World,
    attack: &AttackResult,
    attacker: Entity,
) -> Option<AttackConfig> {
    let data = world.resource::<GameData>().0.clone();
    let hash = AbilityHash(attack.hashed_anim_event_id);
    let event = entity_config(world, &data, attacker).and_then(|config| {
        let mut events = config.combat.anim_events.iter();
        events.find(|(name, _)| AbilityHash::of(name) == hash)
    });
    let Some((name, info)) = event else {
        return kept(
            "an anim event attack",
            "the attacker's config has no such event",
        );
    };

    fill(world, attack, attacker, (name, name), info, fixed)
}

/// Official `Gadget::getTriggerAction`, read only for a `ConfigGadgetDamageByAttackValue`.
fn gadget_damage_attack(
    world: &World,
    attack: &AttackResult,
    attacker: Entity,
) -> Option<AttackConfig> {
    let data = world.resource::<GameData>().0.clone();
    let index = attack.gadget_damage_action_idx as usize;
    let action = entity_config(world, &data, attacker)
        .and_then(|config| config.damage_actions.get(index))
        .and_then(Option::as_ref);
    let name = "a gadget damage action";
    let Some(info) = action else {
        return kept(name, "the attacker has no damage action at its index");
    };

    fill(world, attack, attacker, (name, ""), info, fixed)
}

/// The avatar, monster or gadget config official's attack lookups read.
fn entity_config<'a>(
    world: &World,
    data: &'a ResourcePack,
    entity: Entity,
) -> Option<&'a ConfigEntity> {
    let entities = &data.ability().entities;
    let by_path = |hash| entities.get(data.path_hashes().path(hash)?);
    if let Some(avatar) = world.get::<Avatar>(entity) {
        return by_path(
            data.avatar()
                .avatars
                .get(avatar.avatar_id)?
                .combat_config_hash,
        );
    }
    if let Some(MonsterConfigId(id)) = world.get::<MonsterConfigId>(entity) {
        return by_path(data.monster().monsters.get(*id)?.combat_config_hash);
    }

    let gadget_id = (world.get_resource::<LuaCallHooks>()?.gadget_id?)(world, entity)?;
    let row = data.gadget().gadgets.get(gadget_id)?;
    data.ability().gadgets.get(&row.json_name)
}

/// Official `fillByAttackInfo`; a float `float` cannot evaluate keeps the client number.
fn fill(
    world: &World,
    attack: &AttackResult,
    attacker: Entity,
    (name, anim_event_id): (&str, &str),
    info: &AttackInfo,
    float: impl Fn(&DynamicFloat) -> Option<f32>,
) -> Option<AttackConfig> {
    // `canHitHead` reads `hit_pos_type`, which 7.2 does not map.
    if info.can_hit_head {
        return kept(name, "a canHitHead attack");
    }
    let bullet_wane = match bullet_wane(world, attack, attacker, info) {
        Ok(wane) => wane,
        Err(reason) => return kept(name, reason),
    };
    let property = &info.attack_property;
    let floats = [
        &property.damage_percentage,
        &property.damage_percentage_ratio,
        &property.damage_extra,
        &property.bonus_critical,
        &property.bonus_critical_hurt,
    ]
    .map(float);
    let [
        Some(percentage),
        Some(ratio),
        Some(extra),
        Some(critical),
        Some(critical_hurt),
    ] = floats
    else {
        return kept(name, "a keyed float outside an ability");
    };

    Some(AttackConfig {
        ability: name.to_owned(),
        anim_event_id: anim_event_id.to_owned(),
        damage_percentage: percentage,
        damage_percentage_ratio: ratio,
        damage_extra: extra,
        bonus_critical: critical,
        bonus_critical_hurt: critical_hurt,
        defense_ignore_ratio: 0.0,
        defense_ignore_delta: 0.0,
        true_damage: property.true_damage,
        ignore_attacker_property: property.ignore_attacker_property,
        ignore_level_diff: property.ignore_level_diff,
        ignore_modify_damage: property.ignore_modify_damage,
        attack_type: property.attack_type.clone(),
        attack_tag: info.attack_tag.clone(),
        attenuation_group: info.attenuation_group.clone(),
        modified_by: info.can_be_modified_by,
        bullet_wane,
    })
}

/// Official reads `bulletWane` only for an attacker of excel type `Bullet`.
fn bullet_wane(
    world: &World,
    attack: &AttackResult,
    attacker: Entity,
    info: &AttackInfo,
) -> Result<Option<f32>, &'static str> {
    let Some(wane) = &info.bullet_wane else {
        return Ok(None);
    };
    let kind = world.get::<GadgetEntityType>(attacker);
    if kind.is_none_or(|kind| kind.0 != BULLET_TYPE) {
        return Ok(None);
    }

    let ratio = wane.damage_ratio(attack.bullet_fly_time_ms);
    ratio
        .map(Some)
        .ok_or("a bulletWane whose 7.2 damage keys are unnamed")
}

/// Official's `fixed_value`: outside an ability only a constant has one the server knows.
fn fixed(value: &DynamicFloat) -> Option<f32> {
    match value {
        DynamicFloat::Const(value) => Some(*value),
        _ => None,
    }
}

fn kept(attack: &str, reason: &str) -> Option<AttackConfig> {
    debug!("{attack} keeps the client damage: {reason}");
    None
}

/// One actor's damage mixins at `hook`, in official `foreachMixin` order.
fn run_mixins(world: &mut World, actor: Entity, hook: MixinHook, calc: &mut HitCalc) {
    if !recompute_on(world) {
        return;
    }
    let sided = matches!(hook, MixinHook::HittingOther | MixinHook::BeingHit);
    if sided && team_overrides_area_level(world, actor) {
        calc.unresolved = Some("the team's area level override is not modelled");
        return;
    }
    let ori_damage = calc.damage;
    let mut pending = Vec::new();
    for slot in mixin_slots(world, actor) {
        let Some(config) = slot_config(world, actor, slot) else {
            continue;
        };
        let Some(Site::Mixin(mixin)) = config.sites.get(slot.local_id) else {
            continue;
        };
        let Some(ctx) = slot_ctx(world, actor, slot) else {
            continue;
        };
        match (mixin.kind, hook, &mixin.params) {
            (
                MixinKind::ModifyDamage,
                MixinHook::HittingOther,
                MixinParams::ModifyDamage(params),
            ) => match check(world, &ctx, mixin, params, calc, calc.defender) {
                Check::Apply => modify(world, &ctx, mixin, params, &mut calc.attack, hook),
                Check::Unread => calc.unresolved = Some("a damage mixin hides a field"),
                Check::Skip => {}
            },
            (
                MixinKind::ModifyBeHitDamage,
                MixinHook::BeHittingOther,
                MixinParams::ModifyDamage(params),
            ) => match check(world, &ctx, mixin, params, calc, calc.attacker) {
                Check::Apply => modify(world, &ctx, mixin, params, &mut calc.attack, hook),
                Check::Unread => calc.unresolved = Some("a damage mixin hides a field"),
                Check::Skip => {}
            },
            (MixinKind::ModifyDamageCount, MixinHook::HittingOther, _) => {
                calc.unresolved = Some("ModifyDamageCountMixin is not modelled");
            }
            (MixinKind::ElementShield, MixinHook::BeingHit, MixinParams::ElementShield(params)) => {
                if calc.force_angle <= hook_eval(world, &ctx, mixin, &params.shield_angle) {
                    calc.damage = calc.damage.min(0.0);
                }
            }
            (
                MixinKind::EliteShield | MixinKind::GlobalMainShield,
                MixinHook::BeingHit,
                MixinParams::Shield(params),
            ) => {
                let shield = HeldShield {
                    holder: actor,
                    slot,
                    mixin,
                    params,
                    ctx: &ctx,
                };
                pending.extend(shield_hit(world, &shield, ori_damage, calc));
            }
            (MixinKind::GlobalSubShield, MixinHook::BeingHit, _) => {
                pending.extend(sub_shield_hit(world, actor, slot, ori_damage, calc));
            }
            (
                MixinKind::ElementShield | MixinKind::EliteShield | MixinKind::GlobalMainShield,
                MixinHook::BeingHit,
                _,
            ) => calc.unresolved = Some("the shield damage side is not built"),
            (MixinKind::Other, MixinHook::HittingOther, _)
                if ATTACKER_7_2.contains(&&*mixin.type_name.0) =>
            {
                calc.unresolved = Some("a 7.2 damage mixin has no 3.4 hook");
            }
            (MixinKind::Other, MixinHook::BeingHit, _)
                if DEFENDER_7_2.contains(&&*mixin.type_name.0) =>
            {
                calc.unresolved = Some("a 7.2 damage mixin has no 3.4 hook");
            }
            (MixinKind::MonsterDefend, MixinHook::BeingHit, _) => {
                if calc.client_damage < BLOCKED_DAMAGE {
                    calc.damage = 0.0;
                }
            }
            (
                MixinKind::ClampDamageReceived,
                MixinHook::BeingHit,
                MixinParams::ClampDamage(params),
            ) => {
                calc.clamp = Some(DamageClamp {
                    kind: params.clamp_type,
                    min: hook_eval(world, &ctx, mixin, &params.min_value),
                    max: hook_eval(world, &ctx, mixin, &params.max_value),
                });
            }
            _ => {}
        }
    }
    if calc.unresolved.is_none() {
        for absorb in pending {
            land(world, absorb);
        }
    }
}

/// Walks the player's team entity, as official `AbilityGlobalSubShieldMixin::onBeingHit` does.
fn team_overrides_area_level(world: &World, actor: Entity) -> bool {
    let Some(team) = team_of(world, actor) else {
        return false;
    };
    mixin_slots(world, team).into_iter().any(|slot| {
        let config = slot_config(world, team, slot);
        let site = config
            .as_ref()
            .and_then(|config| config.sites.get(slot.local_id));
        matches!(site, Some(Site::Mixin(mixin)) if &*mixin.type_name.0 == AREA_LEVEL_OVERRIDE)
    })
}

/// Official `ModifyDamageMixin::checkConditionAndPredicates`, predicates on `target`.
fn check(
    world: &World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    params: &ModifyDamageParams,
    calc: &HitCalc,
    target: Entity,
) -> Check {
    let attack = &calc.attack;
    if attack.ignore_modify_damage {
        return Check::Skip;
    }
    let listed = params.ignore_event_info
        || params.anim_event_names.contains(&calc.anim_event_id)
        || params.attack_tags.contains(&attack.attack_tag)
        || (params.attack_type != "None" && params.attack_type == attack.attack_type);
    if !listed {
        return Check::Skip;
    }
    if params.unread || holds_unread(&mixin.predicates) {
        return Check::Unread;
    }

    let exec = ExecCtx {
        entity: ctx.entity,
        caster: ctx.caster,
        target,
        ability: ctx.ability,
        modifier: ctx.modifier,
        payload: ctx.payload,
        sender: ctx.sender,
    };
    let predicate_ctx = PredicateCtx {
        exec: &exec,
        target: Some(target),
        attack_angle: Some(calc.entity_angle),
        hit: Some(calc),
        heal_tag: None,
    };
    if run_predicates(world, &predicate_ctx, &mixin.predicates) {
        Check::Apply
    } else {
        Check::Skip
    }
}

/// Official `applyModifiedAttackPropertyByMixin`; `onBeHittingOther` skips the two it never reads.
fn modify(
    world: &World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    params: &ModifyDamageParams,
    attack: &mut AttackConfig,
    hook: MixinHook,
) {
    let float = |value: &Option<DynamicFloat>| {
        value
            .as_ref()
            .map(|value| hook_eval(world, ctx, mixin, value))
    };
    let hitting = hook == MixinHook::HittingOther;
    if hitting && let Some(value) = float(&params.damage_percentage) {
        attack.damage_percentage = value;
    }
    let added = [
        (
            &params.damage_percentage_ratio,
            &mut attack.damage_percentage_ratio,
        ),
        (&params.damage_extra, &mut attack.damage_extra),
        (&params.bonus_critical, &mut attack.bonus_critical),
        (&params.bonus_critical_hurt, &mut attack.bonus_critical_hurt),
        (
            &params.defense_ignore_ratio,
            &mut attack.defense_ignore_ratio,
        ),
        (
            &params.defense_ignore_delta,
            &mut attack.defense_ignore_delta,
        ),
    ];
    for (value, field) in added {
        if let Some(value) = float(value) {
            *field += value;
        }
    }
    if hitting && params.true_damage {
        attack.true_damage = true;
    }
}

/// Official `tryCostEliteShield`: the shield it costs and the damage that cost absorbs.
fn shield_cost(
    table: &EliteShieldTable,
    shield_type: &str,
    element: ElementType,
    minus_ratio: f32,
    ori_damage: f32,
    shield: f32,
) -> (f32, f32) {
    let minus_ratio = if minus_ratio + 1.0 < 0.0 {
        MIN_SHIELD_COST_MINUS
    } else {
        minus_ratio
    };
    let mut ratio = 1.0 / (minus_ratio + 1.0);
    let mut suffer = 1.0;
    let row = table
        .row
        .iter()
        .position(|name| name == element.excel_name());
    if let (Some(row), Some(ratios)) = (row, table.ratios.get(shield_type)) {
        ratio *= ratios.damage_ratio.get(row).copied().unwrap_or(1.0);
        suffer = ratios
            .damage_suffer_ratio
            .get(row)
            .copied()
            .unwrap_or(suffer);
    }

    let delta_damage = ori_damage * suffer;
    let delta_shield = delta_damage * ratio;
    if delta_shield <= shield {
        return (delta_shield, delta_damage);
    }
    let ratio = if ratio.abs() <= MIN_SHIELD_RATIO {
        MIN_SHIELD_RATIO
    } else {
        ratio
    };

    (shield, shield / ratio)
}

/// An elite or global main shield as its holder keeps it.
struct HeldShield<'a> {
    holder: Entity,
    slot: MixinSlot,
    mixin: &'a ConfigMixin,
    params: &'a ShieldParams,
    ctx: &'a ExecCtx<'a>,
}

/// What one absorb took: the hit damage it absorbed and the shield's new cost ratio.
struct Absorbed {
    damage: f32,
    cost_ratio: Option<f32>,
}

/// An absorb's challenge count and heal, held until the hit's mixins all resolved it.
struct PendingAbsorb {
    event: ShieldAbsorbed,
    caster: Entity,
    heal: f32,
    /// Official sends the heal entry from a global main shield only, never an elite one.
    global_main: bool,
}

/// Official `onBeingHit` of an elite or global main shield; the count and heal wait.
fn shield_hit(
    world: &mut World,
    shield: &HeldShield,
    ori_damage: f32,
    calc: &mut HitCalc,
) -> Option<PendingAbsorb> {
    let HeldShield {
        mixin, params, ctx, ..
    } = shield;
    if calc.force_angle > hook_eval(world, ctx, mixin, &params.shield_angle) {
        return None;
    }
    let absorbed = absorb(world, shield, ori_damage, calc)?;

    if let Some(ratio) = absorbed.cost_ratio {
        set_cost_ratio(world, ctx, params, ratio);
    }

    let attacker = top_owner(world, calc.attacker).unwrap_or(calc.attacker);
    let event = ShieldAbsorbed {
        defender: calc.defender,
        attacker,
        amount: absorbed.damage,
    };
    let heal = absorb_heal(world, shield, calc.defender, absorbed.damage);

    Some(PendingAbsorb {
        event,
        caster: ctx.caster,
        heal,
        global_main: mixin.kind == MixinKind::GlobalMainShield,
    })
}

/// Official `AbilityGlobalSubShieldMixin::onBeingHit`: the team's main shield of its modifier.
fn sub_shield_hit(
    world: &mut World,
    actor: Entity,
    slot: MixinSlot,
    ori_damage: f32,
    calc: &mut HitCalc,
) -> Option<PendingAbsorb> {
    world.get::<Avatar>(actor)?;
    let MixinSource::Modifier(key) = slot.source else {
        return None;
    };
    let name = modifier_name(world, actor, key)?;
    let team = team_of(world, actor)?;

    for team_slot in mixin_slots(world, team) {
        let Some(config) = slot_config(world, team, team_slot) else {
            continue;
        };
        let Some(Site::Mixin(mixin)) = config.sites.get(team_slot.local_id) else {
            continue;
        };
        let MixinParams::Shield(params) = &mixin.params else {
            continue;
        };
        if mixin.kind != MixinKind::GlobalMainShield || params.child_shield_modifier_name != name {
            continue;
        }
        let ctx = slot_ctx(world, team, team_slot)?;
        let shield = HeldShield {
            holder: team,
            slot: team_slot,
            mixin,
            params,
            ctx: &ctx,
        };
        return shield_hit(world, &shield, ori_damage, calc);
    }
    None
}

fn modifier_name(world: &World, holder: Entity, key: ModifierKey) -> Option<String> {
    let modifier = world.get::<Modifiers>(holder)?.get(key)?;
    let config = modifier_config(world, modifier)?;
    Some(config.modifier(modifier.config_index)?.name.clone())
}

/// Official `onBeingHit`'s heal by `amountByGetDamage` of the damage the shield absorbed.
fn absorb_heal(world: &World, shield: &HeldShield, defender: Entity, absorbed: f32) -> f32 {
    let HeldShield {
        mixin, params, ctx, ..
    } = shield;
    let caster = ctx.caster;
    let ratio = |value: &DynamicFloat| hook_eval(world, ctx, mixin, value);

    let mut heal = absorbed * ratio(&params.amount_by_get_damage);
    let caster_limit = ratio(&params.heal_limited_by_caster_max_hp_ratio);
    if caster_limit != 0.0 {
        heal = heal.min(prop(world, caster, FightProp::MaxHp) * caster_limit);
    }
    let local_limit = ratio(&params.heal_limited_by_local_creature_max_hp_ratio);
    if mixin.kind == MixinKind::GlobalMainShield && local_limit != 0.0 {
        heal = heal.min(prop(world, defender, FightProp::MaxHp) * local_limit);
    }
    let bonus =
        1.0 + prop(world, caster, FightProp::HealAdd) + prop(world, defender, FightProp::HealedAdd);

    (heal * bonus).max(0.0)
}

/// Official order: the challenge hears of the absorb, then the defender heals.
fn land(world: &mut World, absorb: PendingAbsorb) {
    let PendingAbsorb {
        event,
        caster,
        heal,
        global_main,
    } = absorb;
    let defender = event.defender;
    emit(world, event);

    let alive = world
        .get::<Life>(defender)
        .is_some_and(|life| life.state == LifeState::Alive);
    let locked = world
        .get::<HpGuards>(defender)
        .is_some_and(|guards| guards.lock_heal.is_set());
    if heal <= 0.0 || !alive || locked {
        return;
    }

    let Some(real) = land_heal(world, caster, defender, heal, "", false) else {
        return;
    };
    if global_main && original_player(world, defender).is_some() {
        notify_being_healed(world, Some(caster), defender, heal, real, "");
    }
}

/// Applies official `tryCostEliteShield` to the hit and the shield.
fn absorb(
    world: &mut World,
    shield: &HeldShield,
    ori_damage: f32,
    calc: &mut HitCalc,
) -> Option<Absorbed> {
    let HeldShield {
        holder,
        slot,
        mixin,
        params,
        ..
    } = *shield;
    let Some(MixinState::Shield { cur, max }) = world.get::<MixinStates>(holder)?.get(slot) else {
        return None;
    };
    let data = world.resource::<GameData>().0.clone();
    let minus_ratio = prop(world, calc.defender, FightProp::ShieldCostMinusRatio);
    let table = &data.ability().elite_shield;
    let (delta_shield, delta_damage) = shield_cost(
        table,
        &params.shield_type,
        calc.element,
        minus_ratio,
        ori_damage,
        cur,
    );

    calc.damage = (ori_damage - delta_damage).min(calc.damage);
    let cur = (cur - delta_shield).min(max).max(0.0);
    set_state(
        world,
        holder,
        slot,
        mixin.kind,
        MixinState::Shield { cur, max },
    );

    Some(Absorbed {
        damage: delta_damage,
        cost_ratio: (max != 0.0).then(|| (max - cur) / max),
    })
}

/// Official `setServerFloatParam(costShieldRatioName)` on the shield's ability.
fn set_cost_ratio(world: &mut World, ctx: &ExecCtx, params: &ShieldParams, ratio: f32) {
    if params.cost_shield_ratio_name.is_empty() {
        return;
    }
    let instance = world
        .get_mut::<Abilities>(ctx.caster)
        .and_then(|abilities| abilities.into_inner().get_mut(ctx.ability));

    if let Some(instance) = instance {
        let key = key_hash(&params.cost_shield_ratio_name);
        instance.server_overrides.set(key, ratio);
    }
}

fn holds_unread(predicates: &[ConfigPredicate]) -> bool {
    predicates.iter().any(|predicate| match &predicate.params {
        PredicateParams::Nested(children) => holds_unread(children),
        _ => {
            let name: &str = &predicate.type_name.0;
            is_unnamed(name) || UNREAD_PREDICATES.contains(&name)
        }
    })
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};
    use std::sync::Arc;

    use open_shen_proto::game::combat_invoke_entry::CombatData;
    use open_shen_proto::game::{
        CombatInvocationsNotify, EvtBeingHealedNotify, HitCollision, ModifierSource,
    };
    use open_shen_resources::{
        AbilityTables, ActionKind, ActionTarget, AttackProperty, BulletWane, ClampDamageParams,
        ConfigTypeName, ConstValueRow, ConstValues, DamageClampType, DamageWane, DefaultAbilities,
        ElementReactions, ElementShieldParams, EliteShieldRatios, EliteShieldTable, ForwardParams,
        ItemTables, LocalId, PredicateKind, RelationalOperator, ShieldParams, SwitchHealParams,
        key_hash,
    };
    use open_shen_types::{ElementType, EntityCategory, FightProp};
    use open_shen_world_combat::hp::HpReason;
    use open_shen_world_combat::props::init::CreatureLevel;
    use open_shen_world_combat::{
        AcceptedHit, DamageProps, FightProps, HpChange, KillHooks, Layer, PileSlot, change_hp,
        change_hp_debts, server_damage,
    };
    use open_shen_world_scene::entity::EntityKind;

    use super::*;
    use crate::exec::mixins::{MixinState, MixinStates};
    use crate::exec::testing::{Stage, action, mixin, on_added};
    use crate::testing::{AVATAR_CONFIG, MONSTER, MONSTER_CONFIG, ROLLING_GADGET};

    fn close(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.001, "{actual} != {expected}");
    }

    const MIXIN: LocalId = LocalId::AbilityMixin {
        mixin: 0,
        config: 0,
        action: 0,
    };
    const SITE: LocalId = LocalId::AbilityAction {
        config: 0,
        action: 7,
    };

    /// An avatar of 100 attack and a monster of 1000 HP, both level 90, recompute on.
    fn stage() -> Stage {
        stage_listing(DefaultAbilities::default())
    }

    /// `stage` whose pack lists `defaults` as its `ConfigGlobalCombat` default abilities.
    fn stage_listing(defaults: DefaultAbilities) -> Stage {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 1000.0), (FightProp::BaseAttack, 100.0)]);
        let mut pack = crate::testing::pack();
        let row = |name: &str, value: [&str; 3]| ConstValueRow {
            name: name.to_owned(),
            value: value.map(str::to_owned).to_vec(),
        };
        let mastery = ConstValueRow {
            name: "CONST_VALUE_ELEMENT_MASTERY_PARAM".to_owned(),
            value: ["16.00", "2000", "2.78", "1400"]
                .map(str::to_owned)
                .to_vec(),
        };
        let rows = vec![
            row("CONST_VALUE_DEFENSE_RESIST_RATIO", ["5", "500", "99999999"]),
            row("CONST_VALUE_CRITICAL_LIMIT", ["0", "1", ""]),
            mastery,
        ];
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("consts", rows).unwrap(),
            ..ItemTables::default()
        });
        let melt = HashMap::from([("Fire".to_owned(), 1.0), ("Ice".to_owned(), 0.5)]);
        let half = EliteShieldRatios {
            damage_ratio: vec![0.5],
            ..EliteShieldRatios::default()
        };
        pack.set_ability(AbilityTables {
            reactions: ElementReactions {
                amplify: HashMap::from([("Melt".to_owned(), melt)]),
                ..ElementReactions::default()
            },
            elite_shield: EliteShieldTable {
                row: vec!["None".to_owned()],
                ratios: HashMap::from([("Shield_Half".to_owned(), half)]),
            },
            entities: HashMap::from([
                (
                    AVATAR_CONFIG.to_owned(),
                    anim_events(&[("ATK01", 0.28), ("ATK02", -1.0)]),
                ),
                (
                    MONSTER_CONFIG.to_owned(),
                    anim_events(&[("Monster_ATK", 0.5)]),
                ),
            ]),
            gadgets: HashMap::from([("Gadget_Rolling".to_owned(), gadget_config())]),
            defaults,
            ..AbilityTables::default()
        });
        let world = &mut stage.harness.world;
        world.insert_resource(GameData(Arc::new(pack)));
        world.insert_resource(CombatLimits {
            recompute_damage: true,
            ..CombatLimits::default()
        });
        world.entity_mut(stage.avatar).insert(CreatureLevel(90));
        world.entity_mut(stage.monster).insert(CreatureLevel(90));
        stage
    }

    fn tagged(tag: &str, damage_percentage: DynamicFloat) -> AttackInfo {
        AttackInfo {
            attack_property: AttackProperty {
                damage_percentage,
                ..AttackProperty::default()
            },
            attack_tag: tag.to_owned(),
            ..AttackInfo::default()
        }
    }

    /// A config of anim events, each its name as tag; a negative percentage is a keyed float.
    fn anim_events(events: &[(&str, f32)]) -> ConfigEntity {
        let float = |value: f32| match value {
            value if value < 0.0 => DynamicFloat::Key(key_hash("Keyed")),
            value => DynamicFloat::Const(value),
        };
        let mut config = ConfigEntity::default();
        for (name, percentage) in events {
            let info = tagged(name, float(*percentage));
            config.combat.anim_events.insert((*name).to_owned(), info);
        }
        config
    }

    /// Damage actions at 1 (plain), 2 (named wane) and 3 (7.2 unnamed wane); 0 is none.
    fn gadget_config() -> ConfigEntity {
        let lazer = tagged("Lazer", DynamicFloat::Const(1.5));
        let named = BulletWane {
            wane_delay: 0.5,
            damage: Some(DamageWane {
                interval: 0.1,
                ratio: 0.1,
                min_ratio: 0.3,
            }),
            unnamed: Vec::new(),
        };
        let unnamed = BulletWane {
            wane_delay: 0.7,
            damage: None,
            unnamed: vec![0.05, 0.1],
        };
        let waned = |wane: BulletWane| AttackInfo {
            bullet_wane: Some(wane),
            ..lazer.clone()
        };
        ConfigEntity {
            damage_actions: vec![
                None,
                Some(lazer.clone()),
                Some(waned(named)),
                Some(waned(unnamed)),
            ],
            ..ConfigEntity::default()
        }
    }

    fn site(tag: &str) -> Site {
        let info = AttackInfo {
            attack_property: AttackProperty {
                damage_percentage: DynamicFloat::Key(key_hash("Skill_Dmg")),
                ..AttackProperty::default()
            },
            attack_tag: tag.to_owned(),
            attenuation_group: "Test".to_owned(),
            ..AttackInfo::default()
        };
        action(
            ActionKind::DamageByAttackValue,
            ActionParams::Attack(Box::new(info)),
        )
    }

    fn modify(kind: MixinKind, params: ModifyDamageParams) -> Site {
        mixin(kind, MixinParams::ModifyDamage(Box::new(params)))
    }

    fn ratio(tags: &[&str], ratio: f32) -> ModifyDamageParams {
        ModifyDamageParams {
            attack_tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            damage_percentage_ratio: Some(DynamicFloat::Const(ratio)),
            ..ModifyDamageParams::default()
        }
    }

    /// The avatar's site ability with `mixins` beside it; the monster holds `monster_mixins`.
    fn abilities(stage: &mut Stage, mixins: Vec<Site>, monster_mixins: Vec<Site>) -> u32 {
        let mut sites = vec![(SITE, site("Normal"))];
        sites.extend(mixins.into_iter().map(|site| (MIXIN, site)));
        let id = stage.ability(stage.avatar, sites, &[("Skill_Dmg", 1.0)]);
        if !monster_mixins.is_empty() {
            let monster = stage.monster;
            let sites = monster_mixins
                .into_iter()
                .map(|site| (MIXIN, site))
                .collect();
            stage.ability(monster, sites, &[]);
        }
        id.0
    }

    fn attack(stage: &Stage, ability: u32, site: LocalId) -> AttackResult {
        let avatar = stage.harness.entity_id(stage.avatar);
        AttackResult {
            attacker_id: avatar,
            defense_id: stage.harness.entity_id(stage.monster),
            damage: 10.0,
            element_type: ElementType::None.code(),
            ability_identifier: Some(AbilityIdentifier {
                ability_caster_id: avatar,
                instanced_ability_id: ability,
                local_id: site.encode(),
                ..AbilityIdentifier::default()
            }),
            ..AttackResult::default()
        }
    }

    #[test]
    fn a_hit_names_its_caster_s_ability_and_its_modifier_s_applier_or_owner() {
        let mut stage = stage();
        let ability = abilities(&mut stage, Vec::new(), Vec::new());
        let (avatar, monster) = (stage.avatar, stage.monster);
        let applied = crate::modifier::AppliedModifier {
            apply_entity_id: stage.harness.entity_id(avatar),
            ..crate::testing::modifier(monster, InstancedAbilityId(ability), 5)
        };
        let owned = crate::testing::modifier(monster, InstancedAbilityId(ability), 6);
        let world = &mut stage.harness.world;
        crate::modifier::apply_modifier(world, monster, applied).unwrap();
        crate::modifier::apply_modifier(world, monster, owned).unwrap();
        let scene = world.get::<InScene>(avatar).unwrap().scene;
        let id = |modifier: u32| AbilityIdentifier {
            modifier_owner_id: stage.harness.entity_id(monster),
            instanced_modifier_id: modifier,
            ..attack(&stage, ability, SITE).ability_identifier.unwrap()
        };
        let unknown = AbilityIdentifier {
            instanced_ability_id: ability + 1,
            ..id(5)
        };

        let world = &stage.harness.world;
        let by_applier = hit_source(world, scene, &id(5));
        let by_owner = hit_source(world, scene, &id(6));
        let no_modifier = hit_source(world, scene, &id(7));

        let raw = |entity| Some(EntityId::from_raw(stage.harness.entity_id(entity)));
        assert_eq!(by_applier.attack_tag(), Some("Normal"));
        assert_eq!(by_applier.applier, raw(avatar));
        assert_eq!(by_owner.applier, raw(monster));
        assert_eq!(
            (no_modifier.applier, no_modifier.local_id),
            (None, SITE.encode())
        );
        assert_eq!(hit_source(world, scene, &unknown), HitSource::default());
    }

    #[test]
    fn a_server_buff_hit_finds_its_modifier_in_the_server_buff_scope() {
        let mut stage = stage();
        let ability = abilities(&mut stage, Vec::new(), Vec::new());
        let (avatar, monster) = (stage.avatar, stage.monster);
        let buff = crate::modifier::AppliedModifier {
            scope: ModifierScope::ServerBuff,
            apply_entity_id: stage.harness.entity_id(avatar),
            ..crate::testing::modifier(monster, InstancedAbilityId(ability), 8)
        };
        let world = &mut stage.harness.world;
        crate::modifier::apply_modifier(world, monster, buff).unwrap();
        let scene = world.get::<InScene>(avatar).unwrap().scene;
        let id = |is_serverbuff_modifier| AbilityIdentifier {
            modifier_owner_id: stage.harness.entity_id(monster),
            instanced_modifier_id: 8,
            is_serverbuff_modifier,
            ..attack(&stage, ability, SITE).ability_identifier.unwrap()
        };

        let world = &stage.harness.world;
        let raw = Some(EntityId::from_raw(stage.harness.entity_id(avatar)));
        let appliers = [
            ModifierSource::NORMAL,
            ModifierSource::SERVER_BUFF,
            ModifierSource::SERVER,
        ]
        .map(|source| hit_source(world, scene, &id(source)).applier);
        assert_eq!(appliers, [None, raw, raw]);
    }

    #[test]
    fn a_hit_under_a_dead_owner_s_modifier_takes_the_applier_recorded_at_its_death() {
        let mut stage = stage();
        let ability = abilities(&mut stage, Vec::new(), Vec::new());
        let (avatar, monster) = (stage.avatar, stage.monster);
        let applied = crate::modifier::AppliedModifier {
            apply_entity_id: stage.harness.entity_id(avatar),
            ..crate::testing::modifier(monster, InstancedAbilityId(ability), 5)
        };
        let id = |modifier: u32| AbilityIdentifier {
            modifier_owner_id: stage.harness.entity_id(monster),
            instanced_modifier_id: modifier,
            ..attack(&stage, ability, SITE).ability_identifier.unwrap()
        };
        let (recorded, unknown) = (id(5), id(6));
        let raw = Some(EntityId::from_raw(stage.harness.entity_id(avatar)));
        let world = &mut stage.harness.world;
        crate::modifier::apply_modifier(world, monster, applied).unwrap();
        let scene = world.get::<InScene>(avatar).unwrap().scene;

        open_shen_world_combat::kill(world, monster, HpReason::SubAvatar, None);
        world.despawn(monster);

        assert_eq!(hit_source(world, scene, &recorded).applier, raw);
        assert_eq!(hit_source(world, scene, &unknown).applier, None);
    }

    fn recompute(stage: &mut Stage, ability: u32) -> Option<f32> {
        let attack = attack(stage, ability, SITE);
        recompute_attack(stage, &attack)
    }

    fn recompute_attack(stage: &mut Stage, attack: &AttackResult) -> Option<f32> {
        let hit = AcceptedHit {
            defender: stage.monster,
            attacker: Some(stage.avatar),
            attacker_uid: None,
            reason: HpReason::SubAvatar,
            damage: attack.damage,
            element: ElementType::from_code(attack.element_type).unwrap_or(ElementType::None),
            critical: attack.is_crit,
            source: Default::default(),
        };
        server_damage(&mut stage.harness.world, attack, &hit).map(|server| server.damage)
    }

    #[test]
    fn the_attack_resolves_from_the_hit_ability_site() {
        let mut stage = stage();
        let ability = abilities(&mut stage, Vec::new(), Vec::new());
        let avatar = stage.avatar;
        let resolve = |stage: &mut Stage, attack: &AttackResult| {
            let site = stage
                .harness
                .world
                .resource::<DamageHooks>()
                .attack
                .unwrap();
            site(&mut stage.harness.world, attack, avatar)
        };

        let hit = attack(&stage, ability, SITE);
        let config = resolve(&mut stage, &hit).unwrap();
        assert_eq!(config.damage_percentage, 1.0);
        assert_eq!(config.attack_tag, "Normal");
        assert_eq!(config.attenuation_group, "Test");

        let other_site = attack(&stage, ability, on_added(1));
        assert_eq!(resolve(&mut stage, &other_site), None);
        let no_instance = attack(&stage, ability + 9, SITE);
        assert_eq!(resolve(&mut stage, &no_instance), None);
        let anim = AttackResult {
            anim_event_id: "Attack01".to_owned(),
            ..hit
        };
        assert_eq!(resolve(&mut stage, &anim), None);
    }

    fn resolve_site(
        stage: &mut Stage,
        attack: &AttackResult,
        attacker: Entity,
    ) -> Option<AttackConfig> {
        let site = stage
            .harness
            .world
            .resource::<DamageHooks>()
            .attack
            .unwrap();
        site(&mut stage.harness.world, attack, attacker)
    }

    fn anim_hit(name: &str) -> AttackResult {
        AttackResult {
            hashed_anim_event_id: AbilityHash::of(name).0,
            ..AttackResult::default()
        }
    }

    #[test]
    fn an_anim_event_attack_resolves_from_the_attacker_config() {
        let mut stage = stage();
        let (avatar, monster) = (stage.avatar, stage.monster);
        stage
            .harness
            .world
            .entity_mut(monster)
            .insert(MonsterConfigId(MONSTER));

        let config = resolve_site(&mut stage, &anim_hit("ATK01"), avatar).unwrap();
        assert_eq!(config.damage_percentage, 0.28);
        assert_eq!(config.attack_tag, "ATK01");
        assert_eq!(config.anim_event_id, "ATK01");
        let monster_config = resolve_site(&mut stage, &anim_hit("Monster_ATK"), monster);
        assert_eq!(monster_config.unwrap().damage_percentage, 0.5);

        assert_eq!(resolve_site(&mut stage, &anim_hit("ATK02"), avatar), None);
        assert_eq!(resolve_site(&mut stage, &anim_hit("ATK03"), avatar), None);
        assert_eq!(
            resolve_site(&mut stage, &anim_hit("Monster_ATK"), avatar),
            None
        );
    }

    /// A gadget of the rolling row, so its config is `gadget_config`.
    fn gadget(stage: &mut Stage, kind: Option<&str>) -> Entity {
        let world = &mut stage.harness.world;
        world.resource_mut::<LuaCallHooks>().gadget_id = Some(|_, _| Some(ROLLING_GADGET));
        let gadget = world.spawn(EntityKind(EntityCategory::Gadget)).id();
        if let Some(kind) = kind {
            world
                .entity_mut(gadget)
                .insert(GadgetEntityType(kind.to_owned()));
        }
        gadget
    }

    fn gadget_hit(index: u32, fly_ms: u32) -> AttackResult {
        AttackResult {
            use_gadget_damage_action: true,
            gadget_damage_action_idx: index,
            bullet_fly_time_ms: fly_ms,
            ..AttackResult::default()
        }
    }

    #[test]
    fn a_gadget_damage_action_resolves_from_the_gadget_pattern() {
        let mut stage = stage();
        let avatar = stage.avatar;
        let gadget = gadget(&mut stage, None);

        let config = resolve_site(&mut stage, &gadget_hit(1, 0), gadget).unwrap();
        assert_eq!(config.damage_percentage, 1.5);
        assert_eq!(config.attack_tag, "Lazer");
        assert_eq!(config.anim_event_id, "");

        assert_eq!(resolve_site(&mut stage, &gadget_hit(0, 0), gadget), None);
        assert_eq!(resolve_site(&mut stage, &gadget_hit(9, 0), gadget), None);
        assert_eq!(resolve_site(&mut stage, &gadget_hit(1, 0), avatar), None);
    }

    #[test]
    fn a_bullet_wane_applies_only_to_a_bullet_attacker() {
        let mut stage = stage();
        let plain = gadget(&mut stage, Some("Gadget"));
        let bullet = gadget(&mut stage, Some("Bullet"));
        let wane = |stage: &mut Stage, index, fly_ms, attacker| {
            resolve_site(stage, &gadget_hit(index, fly_ms), attacker).map(|c| c.bullet_wane)
        };

        assert_eq!(wane(&mut stage, 1, 750, bullet), Some(None));
        assert_eq!(wane(&mut stage, 2, 750, plain), Some(None));
        assert_eq!(wane(&mut stage, 2, 750, bullet), Some(Some(0.8)));
        assert_eq!(wane(&mut stage, 3, 740, bullet), Some(Some(1.0)));
        assert_eq!(wane(&mut stage, 3, 760, bullet), None);
    }

    #[test]
    fn a_target_map_event_resolves_by_the_hit_target_type() {
        let mut stage = stage();
        let avatar = stage.avatar;
        let map = BTreeMap::from([
            (1, tagged("Ally", DynamicFloat::Const(0.0))),
            (2, tagged("Foe", DynamicFloat::Key(key_hash("Skill_Dmg")))),
        ]);
        let site = action(
            ActionKind::TriggerAttackTargetMapEvent,
            ActionParams::AttackTargetMap(Box::new(map)),
        );
        let ability = stage.ability(avatar, vec![(SITE, site)], &[("Skill_Dmg", 2.0)]);
        let hit = attack(&stage, ability.0, SITE);
        let target = |target_type| AttackResult {
            target_type,
            ..hit.clone()
        };

        let foe = resolve_site(&mut stage, &target(2), avatar).unwrap();
        assert_eq!(
            (foe.attack_tag.as_str(), foe.damage_percentage),
            ("Foe", 2.0)
        );
        let ally = resolve_site(&mut stage, &target(1), avatar).unwrap();
        assert_eq!(ally.attack_tag, "Ally");
        assert_eq!(resolve_site(&mut stage, &target(3), avatar), None);
    }

    #[test]
    fn an_attack_through_a_modifier_keeps_the_client_damage() {
        let mut stage = stage();
        let avatar = stage.avatar;
        let sites = vec![(SITE, site("Normal"))];
        let ability = stage.ability_with(avatar, sites, &[("Skill_Dmg", 1.0)], 1);
        stage.apply(avatar, ability, 0, 1);
        let mut hit = attack(&stage, ability.0, SITE);
        let id = hit.ability_identifier.as_mut().unwrap();
        id.instanced_ability_id = 0;
        id.instanced_modifier_id = 1;

        assert_eq!(recompute_attack(&mut stage, &hit), None);
    }

    #[test]
    fn a_level_element_or_global_value_ability_attack_keeps_the_client_damage() {
        let listed = |defaults: DefaultAbilities| {
            let mut stage = stage_listing(defaults);
            let ability = abilities(&mut stage, Vec::new(), Vec::new());
            recompute(&mut stage, ability)
        };
        let names = || vec!["Test_Exec".to_owned()];

        let level_element = listed(DefaultAbilities {
            level_element_abilities: names(),
            ..DefaultAbilities::default()
        });
        let global_value = listed(DefaultAbilities {
            evaluate_global_value_abilities: names(),
            ..DefaultAbilities::default()
        });
        let level_default = listed(DefaultAbilities {
            level_default_abilities: names(),
            ..DefaultAbilities::default()
        });

        assert_eq!(level_element, None);
        assert_eq!(global_value, None);
        assert!(level_default.is_some());
    }

    #[test]
    fn s4_kinds_return_at_once_with_recompute_off() {
        let mut stage = stage();
        let ability = abilities(
            &mut stage,
            vec![modify(MixinKind::ModifyDamage, ratio(&["Normal"], 0.5))],
            Vec::new(),
        );
        stage.harness.world.insert_resource(CombatLimits::default());
        let hooks = *stage.harness.world.resource::<DamageHooks>();
        let hit = attack(&stage, ability, SITE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let world = &mut stage.harness.world;

        assert_eq!(hooks.attack.unwrap()(world, &hit, avatar), None);
        let mut calc = HitCalc {
            attacker: avatar,
            defender: monster,
            element: ElementType::None,
            anim_event_id: String::new(),
            attack: AttackConfig {
                attack_tag: "Normal".to_owned(),
                ..AttackConfig::default()
            },
            clamp: None,
            client_damage: 0.0,
            damage: 0.0,
            force_angle: 0.0,
            entity_angle: 0.0,
            unresolved: None,
        };
        let before = calc.clone();
        hooks.mixins.unwrap()(world, avatar, MixinHook::HittingOther, &mut calc);
        assert_eq!(calc, before);
    }

    #[test]
    fn modify_damage_mixin_changes_the_recomputed_damage() {
        let mut stage = stage();
        let plain = abilities(&mut stage, Vec::new(), Vec::new());
        assert_eq!(recompute(&mut stage, plain), Some(100.0));

        let mut stage = self::stage();
        let ability = abilities(
            &mut stage,
            vec![modify(MixinKind::ModifyDamage, ratio(&["Normal"], 0.5))],
            Vec::new(),
        );

        assert_eq!(recompute(&mut stage, ability), Some(150.0));
    }

    #[test]
    fn a_modify_damage_mixin_skips_an_attack_tag_it_does_not_list() {
        let mut stage = stage();
        let ability = abilities(
            &mut stage,
            vec![modify(MixinKind::ModifyDamage, ratio(&["Extra"], 0.5))],
            Vec::new(),
        );

        assert_eq!(recompute(&mut stage, ability), Some(100.0));
    }

    #[test]
    fn a_listed_damage_mixin_with_an_unread_key_keeps_the_client_damage() {
        let unread = |tag: &str| ModifyDamageParams {
            unread: true,
            ..ratio(&[tag], 0.5)
        };
        let mut stage = stage();
        let listed = abilities(
            &mut stage,
            vec![modify(MixinKind::ModifyDamage, unread("Normal"))],
            Vec::new(),
        );
        assert_eq!(recompute(&mut stage, listed), None);

        let mut stage = self::stage();
        let other_tag = abilities(
            &mut stage,
            vec![modify(MixinKind::ModifyDamage, unread("Extra"))],
            Vec::new(),
        );
        assert_eq!(recompute(&mut stage, other_tag), Some(100.0));
    }

    /// A hit at `entity_angle` from an avatar whose damage mixin needs the angle under 90.
    fn from_angle(entity_angle: f32) -> Option<f32> {
        let mut stage = stage();
        let forward = ConfigPredicate {
            kind: PredicateKind::TargetForwardAndSelfPosition,
            type_name: ConfigTypeName("ByTargetForwardAndSelfPosition".into()),
            target: ActionTarget::Target,
            params: PredicateParams::Forward(ForwardParams {
                logic: RelationalOperator::Lesser,
                value: DynamicFloat::Const(90.0),
            }),
        };
        let mixin = Site::Mixin(ConfigMixin {
            kind: MixinKind::ModifyDamage,
            type_name: ConfigTypeName("ModifyDamageMixin".into()),
            predicates: vec![forward],
            params: MixinParams::ModifyDamage(Box::new(ratio(&["Normal"], 0.5))),
        });
        let ability = abilities(&mut stage, vec![mixin], Vec::new());
        let collision = HitCollision {
            attackee_hit_entity_angle: entity_angle,
            ..HitCollision::default()
        };
        let hit = AttackResult {
            hit_collision: Some(collision),
            ..attack(&stage, ability, SITE)
        };

        recompute_attack(&mut stage, &hit)
    }

    #[test]
    fn a_forward_predicate_reads_the_hit_entity_angle() {
        assert_eq!(from_angle(30.0), Some(150.0));
        assert_eq!(from_angle(120.0), Some(100.0));
    }

    #[test]
    fn a_modify_damage_count_mixin_keeps_the_client_damage() {
        let mut stage = stage();
        let count = mixin(MixinKind::ModifyDamageCount, MixinParams::None);
        let ability = abilities(&mut stage, vec![count], Vec::new());

        assert_eq!(recompute(&mut stage, ability), None);
    }

    /// A hit from `force_angle` on a monster holding an element shield of `shield_angle`.
    fn shielded(force_angle: f32, shield_angle: f32) -> Option<f32> {
        let mut stage = stage();
        let params = ElementShieldParams {
            shield_angle: DynamicFloat::Const(shield_angle),
        };
        let shield = mixin(MixinKind::ElementShield, MixinParams::ElementShield(params));
        let ability = abilities(&mut stage, Vec::new(), vec![shield]);
        let collision = HitCollision {
            attackee_hit_force_angle: force_angle,
            ..HitCollision::default()
        };
        let hit = AttackResult {
            hit_collision: Some(collision),
            ..attack(&stage, ability, SITE)
        };

        recompute_attack(&mut stage, &hit)
    }

    #[test]
    fn an_element_shield_takes_a_hit_inside_its_angle_to_no_damage() {
        assert_eq!(shielded(30.0, 60.0), Some(0.0));
        assert_eq!(shielded(60.0, 60.0), Some(0.0));
    }

    #[test]
    fn an_element_shield_leaves_a_hit_outside_its_angle_to_the_formula() {
        assert_eq!(shielded(90.0, 60.0), Some(100.0));
    }

    #[test]
    fn a_shielded_defender_keeps_the_client_damage() {
        let shields = [
            (MixinKind::ElementShield, MixinParams::Invalid),
            (MixinKind::EliteShield, MixinParams::Invalid),
        ];
        for (kind, params) in shields {
            let mut stage = stage();
            let ability = abilities(&mut stage, Vec::new(), vec![mixin(kind, params)]);

            assert_eq!(recompute(&mut stage, ability), None, "{kind:?}");
        }
    }

    fn shield_params(angle: f32, heal: f32) -> ShieldParams {
        ShieldParams {
            shield_hp: DynamicFloat::Const(60.0),
            cost_shield_ratio_name: "Cost".to_owned(),
            shield_angle: DynamicFloat::Const(angle),
            shield_type: "Shield_Half".to_owned(),
            amount_by_get_damage: DynamicFloat::Const(heal),
            ..ShieldParams::default()
        }
    }

    /// The monster's shield of 60 at `angle`, taking a half cost of each hit's damage.
    fn shielded_by(kind: MixinKind, angle: f32, heal: f32) -> (Stage, u32) {
        let mut stage = stage();
        let params = MixinParams::Shield(Box::new(shield_params(angle, heal)));
        let ability = abilities(&mut stage, Vec::new(), vec![mixin(kind, params)]);
        (stage, ability)
    }

    fn shield_left(stage: &Stage) -> Option<(f32, f32)> {
        shield_of(stage, stage.monster)
    }

    fn shield_of(stage: &Stage, holder: Entity) -> Option<(f32, f32)> {
        let states = stage.harness.world.get::<MixinStates>(holder)?;
        states.iter().find_map(|(_, _, state)| match state {
            MixinState::Shield { cur, max } => Some((cur, max)),
            _ => None,
        })
    }

    #[test]
    fn an_elite_or_global_main_shield_absorbs_until_it_breaks() {
        for kind in [MixinKind::EliteShield, MixinKind::GlobalMainShield] {
            let (mut stage, ability) = shielded_by(kind, 360.0, 0.0);
            assert_eq!(shield_left(&stage), Some((60.0, 60.0)), "{kind:?}");

            assert_eq!(recompute(&mut stage, ability), Some(0.0), "{kind:?}");
            assert_eq!(shield_left(&stage), Some((10.0, 60.0)), "{kind:?}");
            assert_eq!(recompute(&mut stage, ability), Some(80.0), "{kind:?}");
            assert_eq!(shield_left(&stage), Some((0.0, 60.0)), "{kind:?}");
            assert_eq!(recompute(&mut stage, ability), Some(100.0), "{kind:?}");
        }
    }

    #[test]
    fn an_absorbing_shield_writes_its_cost_ratio_to_the_server_overrides() {
        let (mut stage, ability) = shielded_by(MixinKind::EliteShield, 360.0, 0.0);
        recompute(&mut stage, ability);

        let monster = stage.monster;
        let abilities = stage.harness.world.get::<Abilities>(monster).unwrap();
        let cost = abilities
            .iter()
            .find_map(|instance| instance.server_overrides.get(key_hash("Cost")));
        close(cost.unwrap(), 50.0 / 60.0);
    }

    #[test]
    fn a_shield_leaves_a_hit_outside_its_angle_alone() {
        let (mut stage, ability) = shielded_by(MixinKind::EliteShield, 60.0, 0.0);
        let collision = HitCollision {
            attackee_hit_force_angle: 90.0,
            ..HitCollision::default()
        };
        let hit = AttackResult {
            hit_collision: Some(collision),
            ..attack(&stage, ability, SITE)
        };

        assert_eq!(recompute_attack(&mut stage, &hit), Some(100.0));
        assert_eq!(shield_left(&stage), Some((60.0, 60.0)));
    }

    /// A hit of 100 on `defender` from the other stage creature, through its `onBeingHit` mixins.
    fn hit_on(stage: &mut Stage, defender: Entity) -> HitCalc {
        let attacker = if defender == stage.avatar {
            stage.monster
        } else {
            stage.avatar
        };
        hit_from(stage, attacker, defender)
    }

    /// A hit of 100 on `defender` from `attacker`, through the defender's `onBeingHit` mixins.
    fn hit_from(stage: &mut Stage, attacker: Entity, defender: Entity) -> HitCalc {
        let mut calc = HitCalc {
            attacker,
            defender,
            element: ElementType::None,
            anim_event_id: String::new(),
            attack: AttackConfig::default(),
            clamp: None,
            client_damage: 100.0,
            damage: 100.0,
            force_angle: 0.0,
            entity_angle: 0.0,
            unresolved: None,
        };

        run_mixins(
            &mut stage.harness.world,
            defender,
            MixinHook::BeingHit,
            &mut calc,
        );
        stage.harness.settle();
        calc
    }

    fn shield_site(kind: MixinKind, params: ShieldParams) -> Site {
        mixin(kind, MixinParams::Shield(Box::new(params)))
    }

    fn wound(stage: &mut Stage, entity: Entity, to: f32) {
        let hp = stage.hp(entity);
        let change = HpChange::new(to - hp, HpReason::SubGm);
        change_hp(&mut stage.harness.world, entity, change);
    }

    /// The avatar's sub shield, in modifier `M0` of its ability.
    fn sub_shielded(stage: &mut Stage) {
        let avatar = stage.avatar;
        let site = LocalId::ModifierMixin {
            modifier: 0,
            mixin: 0,
            config: 0,
            action: 0,
        };
        let sub = mixin(MixinKind::GlobalSubShield, MixinParams::None);
        let id = stage.ability_with(avatar, vec![(site, sub)], &[], 1);
        stage.apply(avatar, id, 0, 4);
    }

    #[test]
    fn a_global_sub_shield_hit_costs_the_team_main_shield_of_its_modifier() {
        for (child, damage, left) in [("M0", 0.0, 10.0), ("M1", 100.0, 60.0)] {
            let mut stage = stage();
            sub_shielded(&mut stage);
            let team = team(&mut stage);
            let params = ShieldParams {
                child_shield_modifier_name: child.to_owned(),
                ..shield_params(360.0, 0.0)
            };
            let main = shield_site(MixinKind::GlobalMainShield, params);
            stage.ability(team, vec![(MIXIN, main)], &[]);
            let avatar = stage.avatar;

            let calc = hit_on(&mut stage, avatar);

            assert_eq!(calc.damage, damage, "{child}");
            assert_eq!(calc.unresolved, None, "{child}");
            assert_eq!(shield_of(&stage, team), Some((left, 60.0)), "{child}");
        }
    }

    #[test]
    fn a_shield_heals_its_holder_by_the_absorbed_damage() {
        let mut stage = stage();
        let avatar = stage.avatar;
        let elite = shield_site(MixinKind::EliteShield, shield_params(360.0, 0.1));
        stage.ability(avatar, vec![(MIXIN, elite)], &[]);
        wound(&mut stage, avatar, 500.0);

        let calc = hit_on(&mut stage, avatar);

        assert_eq!(calc.damage, 0.0);
        close(stage.hp(avatar), 510.0);
    }

    #[test]
    fn the_absorb_heal_is_capped_by_the_caster_and_the_hit_creature_max_hp() {
        let cases = [
            (MixinKind::EliteShield, 0.005, 0.001, 505.0),
            (MixinKind::GlobalMainShield, 0.0, 0.003, 503.0),
        ];
        for (kind, caster, local, healed) in cases {
            let mut stage = stage();
            let monster = stage.monster;
            let params = ShieldParams {
                heal_limited_by_caster_max_hp_ratio: DynamicFloat::Const(caster),
                heal_limited_by_local_creature_max_hp_ratio: DynamicFloat::Const(local),
                ..shield_params(360.0, 0.1)
            };
            stage.ability(monster, vec![(MIXIN, shield_site(kind, params))], &[]);
            wound(&mut stage, monster, 500.0);

            hit_on(&mut stage, monster);

            close(stage.hp(monster), healed);
        }
    }

    #[test]
    fn an_absorbing_shield_emits_shield_absorbed_naming_the_attacker() {
        let mut stage = stage();
        let avatar = stage.avatar;
        let elite = shield_site(MixinKind::EliteShield, shield_params(360.0, 0.0));
        stage.ability(avatar, vec![(MIXIN, elite)], &[]);

        hit_on(&mut stage, avatar);

        let absorbed = ShieldAbsorbed {
            defender: avatar,
            attacker: stage.monster,
            amount: 100.0,
        };
        assert_eq!(stage.harness.events::<ShieldAbsorbed>(), [absorbed]);
    }

    #[test]
    fn a_sub_shield_off_an_avatar_or_outside_a_modifier_does_nothing() {
        let mut stage = stage();
        let avatar = stage.avatar;
        let team = team(&mut stage);
        let params = ShieldParams {
            child_shield_modifier_name: "M0".to_owned(),
            ..shield_params(360.0, 0.0)
        };
        let main = shield_site(MixinKind::GlobalMainShield, params);
        stage.ability(team, vec![(MIXIN, main)], &[]);
        let sub = mixin(MixinKind::GlobalSubShield, MixinParams::None);
        stage.ability(avatar, vec![(MIXIN, sub)], &[]);

        let calc = hit_on(&mut stage, avatar);

        assert_eq!((calc.damage, calc.unresolved), (100.0, None));
        assert_eq!(shield_of(&stage, team), Some((60.0, 60.0)));

        let mut stage = self::stage();
        let monster = stage.monster;
        let site = LocalId::ModifierMixin {
            modifier: 0,
            mixin: 0,
            config: 0,
            action: 0,
        };
        let sub = mixin(MixinKind::GlobalSubShield, MixinParams::None);
        let id = stage.ability_with(monster, vec![(site, sub)], &[], 1);
        stage.apply(monster, id, 0, 4);

        let calc = hit_on(&mut stage, monster);

        assert_eq!((calc.damage, calc.unresolved), (100.0, None));
    }

    /// The avatar's sub shield and the team's main shield of `params`, child of `M0`.
    fn team_shielded(stage: &mut Stage, params: ShieldParams) -> Entity {
        sub_shielded(stage);
        let team = team(stage);
        let params = ShieldParams {
            child_shield_modifier_name: "M0".to_owned(),
            ..params
        };
        let main = shield_site(MixinKind::GlobalMainShield, params);
        stage.ability(team, vec![(MIXIN, main)], &[]);
        stage
            .harness
            .world
            .entity_mut(team)
            .insert(FightProps::default());
        team
    }

    #[test]
    fn a_team_main_shield_heals_the_hit_avatar_capped_by_the_caster_and_the_avatar_max_hp() {
        for (caster, local, healed) in [(0.004, 0.0, 508.0), (0.0, 0.006, 506.0)] {
            let mut stage = stage();
            let params = ShieldParams {
                heal_limited_by_caster_max_hp_ratio: DynamicFloat::Const(caster),
                heal_limited_by_local_creature_max_hp_ratio: DynamicFloat::Const(local),
                ..shield_params(360.0, 0.1)
            };
            let team = team_shielded(&mut stage, params);
            stage.props(team, &[(FightProp::BaseHp, 2000.0)]);
            let avatar = stage.avatar;
            wound(&mut stage, avatar, 500.0);

            hit_on(&mut stage, avatar);

            close(stage.hp(avatar), healed);
        }
    }

    fn heal_entries(stage: &mut Stage) -> Vec<EvtBeingHealedNotify> {
        let sent = stage.harness.sent::<CombatInvocationsNotify>();
        sent.into_iter()
            .flat_map(|(_, notify)| notify.invoke_list)
            .filter_map(|entry| match entry.combat_data {
                CombatData::BeingHealedNtf(healed) => Some(healed),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn only_a_team_main_shield_absorb_heal_sends_its_heal_entry() {
        let mut elite_stage = stage();
        let avatar = elite_stage.avatar;
        let elite = shield_site(MixinKind::EliteShield, shield_params(360.0, 0.1));
        elite_stage.ability(avatar, vec![(MIXIN, elite)], &[]);
        wound(&mut elite_stage, avatar, 500.0);
        heal_entries(&mut elite_stage);

        hit_on(&mut elite_stage, avatar);

        close(elite_stage.hp(avatar), 510.0);
        assert_eq!(heal_entries(&mut elite_stage), []);

        let mut stage = stage();
        let team = team_shielded(&mut stage, shield_params(360.0, 0.1));
        let avatar = stage.avatar;
        wound(&mut stage, avatar, 995.0);
        heal_entries(&mut stage);

        hit_on(&mut stage, avatar);

        let ids = (
            stage.harness.entity_id(team),
            stage.harness.entity_id(avatar),
        );
        let [healed] = <[_; 1]>::try_from(heal_entries(&mut stage)).expect("one entry");
        assert_eq!((healed.source_id, healed.target_id), ids);
        close(healed.heal_amount, 10.0);
        close(healed.real_heal_amount, 5.0);
    }

    #[test]
    fn the_absorb_heal_adds_the_caster_heal_bonus_and_the_healed_bonus() {
        let mut stage = stage();
        let team = team_shielded(&mut stage, shield_params(360.0, 0.1));
        let avatar = stage.avatar;
        let caster = [(FightProp::BaseHp, 2000.0), (FightProp::HealAdd, 0.5)];
        stage.props(team, &caster);
        let healed = [
            (FightProp::BaseHp, 1000.0),
            (FightProp::BaseAttack, 100.0),
            (FightProp::HealedAdd, 0.2),
        ];
        stage.props(avatar, &healed);
        wound(&mut stage, avatar, 500.0);

        hit_on(&mut stage, avatar);

        close(stage.hp(avatar), 517.0);
    }

    #[test]
    fn a_dead_or_heal_locked_defender_takes_no_absorb_heal() {
        let lock = |world: &mut World, monster: Entity| {
            let mut guards = world.get_mut::<HpGuards>(monster).unwrap();
            guards.lock_heal.set(PileSlot::Base, true);
        };
        let kill = |world: &mut World, monster: Entity| {
            world.get_mut::<Life>(monster).unwrap().state = LifeState::Dead;
        };
        let guards: [fn(&mut World, Entity); 2] = [lock, kill];
        for guard in guards {
            let (mut stage, _) = shielded_by(MixinKind::EliteShield, 360.0, 0.1);
            let monster = stage.monster;
            wound(&mut stage, monster, 500.0);
            guard(&mut stage.harness.world, monster);

            hit_on(&mut stage, monster);

            close(stage.hp(monster), 500.0);
        }
    }

    fn debt(stage: &Stage) -> f32 {
        let props = stage.harness.world.get::<FightProps>(stage.avatar).unwrap();
        props.get(FightProp::CurHpDebts, Layer::Base)
    }

    #[test]
    fn an_absorb_heal_on_an_avatar_in_debt_pays_the_debt_first() {
        let mut stage = stage();
        let avatar = stage.avatar;
        let elite = shield_site(MixinKind::EliteShield, shield_params(360.0, 0.1));
        stage.ability(avatar, vec![(MIXIN, elite)], &[]);
        wound(&mut stage, avatar, 500.0);
        change_hp_debts(&mut stage.harness.world, avatar, 50.0, "");

        hit_on(&mut stage, avatar);

        close(debt(&stage), 40.0);
        close(stage.hp(avatar), 500.0);
    }

    #[test]
    fn an_absorb_heal_on_an_avatar_holding_a_heal_switch_turns_into_debt() {
        let mut stage = stage();
        let avatar = stage.avatar;
        let elite = shield_site(MixinKind::EliteShield, shield_params(360.0, 0.1));
        stage.ability(avatar, vec![(MIXIN, elite)], &[]);
        let site = LocalId::ModifierMixin {
            modifier: 0,
            mixin: 0,
            config: 0,
            action: 0,
        };
        let params = MixinParams::SwitchHeal(SwitchHealParams {
            ratio: DynamicFloat::Const(2.0),
        });
        let switch = mixin(MixinKind::SwitchHealToHpDebts, params);
        let id = stage.ability_with(avatar, vec![(site, switch)], &[], 1);
        stage.apply(avatar, id, 0, 3);
        wound(&mut stage, avatar, 500.0);

        hit_on(&mut stage, avatar);

        close(debt(&stage), 20.0);
        close(stage.hp(avatar), 500.0);
    }

    #[derive(Component)]
    struct TestOwner(Entity);

    fn test_owner(world: &World, entity: Entity) -> Option<Entity> {
        world.get::<TestOwner>(entity).map(|owner| owner.0)
    }

    #[test]
    fn shield_absorbed_names_the_top_owner_of_a_gadget_attacker() {
        let mut stage = stage();
        let (avatar, monster) = (stage.avatar, stage.monster);
        let elite = shield_site(MixinKind::EliteShield, shield_params(360.0, 0.0));
        stage.ability(avatar, vec![(MIXIN, elite)], &[]);
        let bullet = gadget(&mut stage, Some(BULLET_TYPE));
        let world = &mut stage.harness.world;
        world.resource_mut::<KillHooks>().gadget_owner = Some(test_owner);
        world.entity_mut(bullet).insert(TestOwner(monster));

        hit_from(&mut stage, bullet, avatar);

        let absorbed = ShieldAbsorbed {
            defender: avatar,
            attacker: monster,
            amount: 100.0,
        };
        assert_eq!(stage.harness.events::<ShieldAbsorbed>(), [absorbed]);
    }

    /// The monster's elite shield healing by a tenth of each absorb, its HP at 500.
    fn healing_monster(stage: &mut Stage) {
        let monster = stage.monster;
        let elite = shield_site(MixinKind::EliteShield, shield_params(360.0, 0.1));
        stage.ability(monster, vec![(MIXIN, elite)], &[]);
        wound(stage, monster, 500.0);
    }

    #[test]
    fn a_hit_left_unresolved_before_the_defender_runs_leaves_its_shield_alone() {
        let mut stage = stage();
        let count = mixin(MixinKind::ModifyDamageCount, MixinParams::None);
        let ability = abilities(&mut stage, vec![count], Vec::new());
        healing_monster(&mut stage);

        assert_eq!(recompute(&mut stage, ability), None);
        stage.harness.settle();

        assert_eq!(shield_left(&stage), Some((60.0, 60.0)));
        close(stage.hp(stage.monster), 500.0);
        assert!(stage.harness.events::<ShieldAbsorbed>().is_empty());
    }

    #[test]
    fn an_absorb_on_a_hit_a_later_mixin_leaves_unresolved_neither_heals_nor_emits() {
        let mut stage = stage();
        let ability = abilities(&mut stage, Vec::new(), Vec::new());
        healing_monster(&mut stage);
        let monster = stage.monster;
        stage.ability(monster, vec![(MIXIN, named("DamageLoanLendMixin"))], &[]);

        assert_eq!(recompute(&mut stage, ability), None);
        stage.harness.settle();

        close(stage.hp(monster), 500.0);
        assert!(stage.harness.events::<ShieldAbsorbed>().is_empty());
    }

    #[test]
    fn a_team_area_level_override_leaves_the_defender_shield_alone() {
        let mut stage = stage();
        let avatar = stage.avatar;
        let elite = shield_site(MixinKind::EliteShield, shield_params(360.0, 0.1));
        stage.ability(avatar, vec![(MIXIN, elite)], &[]);
        team_holding(&mut stage, "AreaLevelOverrideMixin");

        let calc = hit_on(&mut stage, avatar);

        assert!(calc.unresolved.is_some());
        assert_eq!(shield_of(&stage, avatar), Some((60.0, 60.0)));
        assert!(stage.harness.events::<ShieldAbsorbed>().is_empty());
    }

    #[test]
    fn the_shield_cost_follows_the_elite_shield_table() {
        let half = EliteShieldRatios {
            damage_ratio: vec![1.0, 0.5],
            damage_suffer_ratio: vec![0.8],
        };
        let table = EliteShieldTable {
            row: vec!["None".to_owned(), "Fire".to_owned()],
            ratios: HashMap::from([("Half".to_owned(), half)]),
        };
        let cost =
            |element, minus, ori, shield| shield_cost(&table, "Half", element, minus, ori, shield);

        assert_eq!(cost(ElementType::None, 0.0, 100.0, 500.0), (80.0, 80.0));
        assert_eq!(cost(ElementType::Fire, 0.0, 100.0, 500.0), (50.0, 100.0));
        assert_eq!(cost(ElementType::Fire, 1.0, 100.0, 500.0), (25.0, 100.0));
        assert_eq!(cost(ElementType::Fire, 0.0, 100.0, 20.0), (20.0, 40.0));
        assert_eq!(cost(ElementType::Ice, 0.0, 100.0, 500.0), (100.0, 100.0));
        let unlisted = shield_cost(&table, "Other", ElementType::Fire, 0.0, 100.0, 500.0);
        assert_eq!(unlisted, (100.0, 100.0));
        let clamped = cost(ElementType::None, -3.0, 1.0, 5000.0).0;
        assert!((clamped - 800.0).abs() < 1.0, "{clamped}");
    }

    fn named(name: &str) -> Site {
        Site::Mixin(ConfigMixin {
            kind: MixinKind::Other,
            type_name: ConfigTypeName(name.into()),
            predicates: Vec::new(),
            params: MixinParams::None,
        })
    }

    #[test]
    fn a_7_2_damage_mixin_without_a_3_4_hook_keeps_the_client_damage() {
        let mut stage = stage();
        let lend = abilities(&mut stage, Vec::new(), vec![named("DamageLoanLendMixin")]);
        assert_eq!(recompute(&mut stage, lend), None);

        let mut stage = self::stage();
        let reaction = named("ModifyNewElementReactionDamageMixin");
        let attacker = abilities(&mut stage, vec![reaction], Vec::new());
        assert_eq!(recompute(&mut stage, attacker), None);

        let mut stage = self::stage();
        let other = abilities(&mut stage, Vec::new(), vec![named("AttachToStateIDMixin")]);
        assert_eq!(recompute(&mut stage, other), Some(100.0));

        let mut stage = self::stage();
        let delay = named("MoonShockDamageDelayMixin");
        let delay = abilities(&mut stage, Vec::new(), vec![delay]);
        assert_eq!(recompute(&mut stage, delay), Some(100.0));

        let mut stage = self::stage();
        let plain = abilities(&mut stage, Vec::new(), Vec::new());
        let monster = stage.monster;
        in_modifier(&mut stage, monster, "AttachToStateIDMixin");
        assert_eq!(recompute(&mut stage, plain), Some(100.0));

        let mut stage = self::stage();
        let plain = abilities(&mut stage, Vec::new(), Vec::new());
        let avatar = stage.avatar;
        in_modifier(&mut stage, avatar, "AttachToStateIDMixin");
        assert_eq!(recompute(&mut stage, plain), Some(100.0));
    }

    /// Gives `holder` a modifier holding mixin `name`, where the 7.2 pack puts these kinds.
    fn in_modifier(stage: &mut Stage, holder: Entity, name: &str) {
        let site = LocalId::ModifierMixin {
            modifier: 0,
            mixin: 0,
            config: 0,
            action: 0,
        };
        let ability = stage.ability_with(holder, vec![(site, named(name))], &[], 1);
        stage.apply(holder, ability, 0, 1);
    }

    #[test]
    fn every_7_2_defender_mixin_without_a_3_4_hook_keeps_the_client_damage() {
        let audited = [
            "DamageLoanLendMixin",
            "DamageLoanPayMixin",
            "DamageShareMixin",
            "DamageShieldBarMixin",
            "FrequencyShieldBarMixin",
            "HPMapToShieldMixin",
            "ModifyBeHitDamageCountMixin",
            "ModifyBeHitNewElementReactionDamageCountMixin",
            "ModifyBeHitNewElementReactionDamageMixin",
            "RejectArkheHitMixin",
        ];
        for name in audited {
            let mut stage = stage();
            let ability = abilities(&mut stage, Vec::new(), vec![named(name)]);
            assert_eq!(recompute(&mut stage, ability), None, "{name}");

            let mut stage = self::stage();
            let ability = abilities(&mut stage, Vec::new(), Vec::new());
            let monster = stage.monster;
            in_modifier(&mut stage, monster, name);
            assert_eq!(recompute(&mut stage, ability), None, "{name} in a modifier");
        }
    }

    #[test]
    fn every_7_2_attacker_mixin_without_a_3_4_hook_keeps_the_client_damage() {
        let audited = [
            "ModifyDamageCountAfterAmplifyReactionMixin",
            "ModifyNewElementReactionDamageCountMixin",
            "ModifyNewElementReactionDamageMixin",
            "StarSuperconductorAddHurtDeltaMixin",
        ];
        for name in audited {
            let mut stage = stage();
            let ability = abilities(&mut stage, vec![named(name)], Vec::new());
            assert_eq!(recompute(&mut stage, ability), None, "{name}");

            let mut stage = self::stage();
            let ability = abilities(&mut stage, Vec::new(), Vec::new());
            let avatar = stage.avatar;
            in_modifier(&mut stage, avatar, name);
            assert_eq!(recompute(&mut stage, ability), None, "{name} in a modifier");
        }
    }

    /// `OWNER`'s team entity in the stage's scene.
    fn team(stage: &mut Stage) -> Entity {
        let scene = stage
            .harness
            .world
            .get::<InScene>(stage.avatar)
            .unwrap()
            .scene;
        stage.harness.team_entity(crate::testing::OWNER, scene)
    }

    /// `OWNER`'s team entity, holding a mixin named `name`.
    fn team_holding(stage: &mut Stage, name: &str) {
        let team = team(stage);
        stage.ability(team, vec![(MIXIN, named(name))], &[]);
    }

    #[test]
    fn a_team_area_level_override_keeps_the_client_damage() {
        let mut stage = stage();
        let ability = abilities(&mut stage, Vec::new(), Vec::new());
        team_holding(&mut stage, "AreaLevelOverrideMixin");
        assert_eq!(recompute(&mut stage, ability), None);

        let mut stage = self::stage();
        let ability = abilities(&mut stage, Vec::new(), Vec::new());
        team_holding(&mut stage, "AttachToStateIDMixin");
        assert_eq!(recompute(&mut stage, ability), Some(100.0));
    }

    #[test]
    fn monster_defend_zeroes_a_hit_the_client_blocked() {
        let mut stage = stage();
        let defend = mixin(MixinKind::MonsterDefend, MixinParams::None);
        let ability = abilities(&mut stage, Vec::new(), vec![defend]);
        let landed = attack(&stage, ability, SITE);
        let blocked = AttackResult {
            damage: 0.0,
            ..landed.clone()
        };

        assert_eq!(recompute_attack(&mut stage, &blocked), Some(0.0));
        assert_eq!(recompute_attack(&mut stage, &landed), Some(100.0));
    }

    #[test]
    fn an_unknown_element_code_keeps_the_client_damage() {
        let mut stage = stage();
        let ability = abilities(&mut stage, Vec::new(), Vec::new());
        let unknown = AttackResult {
            element_type: 9_999,
            ..attack(&stage, ability, SITE)
        };

        assert_eq!(recompute_attack(&mut stage, &unknown), None);
    }

    /// An `element` hit whose amplify and addhurt reactions are `reaction`.
    fn reacting(stage: &mut Stage, element: ElementType, reaction: u32) -> Option<f32> {
        let ability = abilities(stage, Vec::new(), Vec::new());
        let hit = AttackResult {
            element_type: element.code(),
            amplify_reaction_type: reaction,
            addhurt_reaction_type: reaction,
            ..attack(stage, ability, SITE)
        };

        recompute_attack(stage, &hit)
    }

    #[test]
    fn a_melt_hit_scales_by_its_amplify_rate_and_the_attacker_bonus() {
        const MELT: u32 = 7;
        assert_eq!(reacting(&mut stage(), ElementType::Fire, MELT), Some(200.0));
        assert_eq!(reacting(&mut stage(), ElementType::Ice, MELT), Some(150.0));
        assert_eq!(reacting(&mut stage(), ElementType::Fire, 0), Some(100.0));

        let mut stage = stage();
        let bonus = BTreeMap::from([("Actor_ElemReactMeltDelta", 0.5)]);
        let avatar = stage.avatar;
        stage
            .harness
            .world
            .entity_mut(avatar)
            .insert(DamageProps(bonus));
        assert_eq!(reacting(&mut stage, ElementType::Fire, MELT), Some(300.0));
    }

    #[test]
    fn an_overdose_hit_keeps_the_client_damage() {
        const OVERDOSE_ELECTRIC: u32 = 34;
        assert_eq!(
            reacting(&mut stage(), ElementType::Electric, OVERDOSE_ELECTRIC),
            None
        );
        assert_eq!(
            reacting(&mut stage(), ElementType::Electric, 0),
            Some(100.0)
        );
    }

    #[test]
    fn modify_be_hit_damage_adds_to_the_attack() {
        let mut stage = stage();
        let extra = ModifyDamageParams {
            attack_tags: vec!["Normal".to_owned()],
            damage_extra: Some(DynamicFloat::Const(50.0)),
            ..ModifyDamageParams::default()
        };
        let ability = abilities(
            &mut stage,
            Vec::new(),
            vec![modify(MixinKind::ModifyBeHitDamage, extra)],
        );

        assert_eq!(recompute(&mut stage, ability), Some(150.0));
    }

    #[test]
    fn modify_be_hit_damage_reads_neither_damage_percentage_nor_true_damage() {
        let mut stage = stage();
        let ignored = ModifyDamageParams {
            attack_tags: vec!["Normal".to_owned()],
            damage_percentage: Some(DynamicFloat::Const(5.0)),
            true_damage: true,
            ..ModifyDamageParams::default()
        };
        let ability = abilities(
            &mut stage,
            Vec::new(),
            vec![modify(MixinKind::ModifyBeHitDamage, ignored)],
        );

        assert_eq!(recompute(&mut stage, ability), Some(100.0));
    }

    #[test]
    fn clamp_damage_received_caps_at_a_max_hp_ratio() {
        let mut stage = stage();
        let clamp = ClampDamageParams {
            clamp_type: DamageClampType::HpMaxPercent,
            min_value: DynamicFloat::Const(0.0),
            max_value: DynamicFloat::Const(0.05),
        };
        let ability = abilities(
            &mut stage,
            Vec::new(),
            vec![mixin(
                MixinKind::ClampDamageReceived,
                MixinParams::ClampDamage(clamp),
            )],
        );

        assert_eq!(recompute(&mut stage, ability), Some(50.0));
    }
}
