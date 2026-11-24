//! S4: the hit's attack site and the damage mixins world-combat's recompute runs.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{AbilityIdentifier, AttackResult};
use open_shen_resources::{
    ActionParams, ConfigMixin, ConfigPredicate, DynamicFloat, MixinKind, MixinParams,
    ModifyDamageParams, PredicateParams, Site, is_unnamed,
};
use open_shen_types::EntityId;
use open_shen_world_combat::{
    AttackConfig, CombatLimits, DamageClamp, DamageHooks, HitCalc, HitSource, MixinHook,
};
use open_shen_world_scene::ids::InScene;
use tracing::debug;

use crate::exec::ExecCtx;
use crate::exec::mixins::{hook_ctx, hook_eval, mixin_slots, slot_config, slot_ctx};
use crate::exec::predicates::{PredicateCtx, run_predicates, team_of};
use crate::ids::{InstancedAbilityId, InstancedModifierId};
use crate::instance::Abilities;
use crate::invoke::resolve;
use crate::modifier::{ModifierScope, Modifiers};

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

/// 7.2 only: the 7.2 client swaps its area level for this mixin's; its damage use is unrecovered.
const AREA_LEVEL_OVERRIDE: &str = "AreaLevelOverrideMixin";

/// Official `AbilityMonsterDefendMixin`: a client number under this was a blocked hit.
const BLOCKED_DAMAGE: f32 = 0.01;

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

/// 7.2 maps no `is_serverbuff_modifier`, so only the ability scope is searched.
fn modifier_applier(world: &World, scene: Entity, id: &AbilityIdentifier) -> Option<EntityId> {
    let owner = resolve(world, scene, id.modifier_owner_id)?;
    let key = (
        ModifierScope::Ability,
        InstancedModifierId(id.instanced_modifier_id),
    );
    let applied = world.get::<Modifiers>(owner)?.get(key)?;
    match applied.apply_entity_id {
        0 => world.get::<InScene>(owner).map(|in_scene| in_scene.id),
        raw => Some(EntityId::from_raw(raw)),
    }
}

fn recompute_on(world: &World) -> bool {
    world
        .get_resource::<CombatLimits>()
        .is_some_and(|limits| limits.recompute_damage)
}

/// Official `AttackResult::fromClient`'s ability site; None keeps the client's number.
fn attack_site(world: &mut World, attack: &AttackResult, attacker: Entity) -> Option<AttackConfig> {
    if !recompute_on(world) {
        return None;
    }
    if !attack.anim_event_id.is_empty() {
        return kept(&attack.anim_event_id, "an anim event attack");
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
    let level_element = &data.ability().defaults.level_element_abilities;
    if level_element.contains(&config.name) {
        return kept(&config.name, "a level element ability");
    }
    let Some(Site::Action(action)) = config.sites.get(id.local_id) else {
        return kept(&config.name, "its hit site is no action");
    };
    let ActionParams::Attack(info) = &action.params else {
        return kept(&config.name, "its hit site is no attack");
    };
    // `canHitHead` reads `hit_pos_type` and `bulletWane` `bullet_fly_time_ms`; 7.2 maps neither.
    if info.can_hit_head || info.bullet_wane.is_some() {
        return kept(&config.name, "a canHitHead or bulletWane attack");
    }

    let ctx = hook_ctx(caster, caster, ability, None);
    let float = |value: &DynamicFloat| crate::exec::eval(world, &ctx, &action.type_name, value);
    let property = &info.attack_property;
    Some(AttackConfig {
        ability: config.name.clone(),
        damage_percentage: float(&property.damage_percentage),
        damage_percentage_ratio: float(&property.damage_percentage_ratio),
        damage_extra: float(&property.damage_extra),
        bonus_critical: float(&property.bonus_critical),
        bonus_critical_hurt: float(&property.bonus_critical_hurt),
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
    })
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
    }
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
                MixinKind::ElementShield
                | MixinKind::EliteShield
                | MixinKind::GlobalMainShield
                | MixinKind::GlobalSubShield,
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

    use open_shen_proto::game::HitCollision;
    use open_shen_resources::{
        AbilityTables, ActionKind, ActionTarget, AttackInfo, AttackProperty, ClampDamageParams,
        ConfigTypeName, ConstValueRow, ConstValues, DamageClampType, ElementReactions,
        ElementShieldParams, ForwardParams, ItemTables, LocalId, PredicateKind, RelationalOperator,
        key_hash,
    };
    use open_shen_types::{ElementType, FightProp};
    use open_shen_world_combat::hp::HpReason;
    use open_shen_world_combat::props::init::CreatureLevel;
    use open_shen_world_combat::{AcceptedHit, DamageProps, server_damage};

    use super::*;
    use crate::exec::testing::{Stage, action, mixin, on_added};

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
        pack.set_ability(AbilityTables {
            reactions: ElementReactions {
                amplify: HashMap::from([("Melt".to_owned(), melt)]),
                ..ElementReactions::default()
            },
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
            (MixinKind::GlobalSubShield, MixinParams::None),
            (MixinKind::EliteShield, MixinParams::Shield(Box::default())),
            (
                MixinKind::GlobalMainShield,
                MixinParams::Shield(Box::default()),
            ),
        ];
        for (kind, params) in shields {
            let mut stage = stage();
            let ability = abilities(&mut stage, Vec::new(), vec![mixin(kind, params)]);

            assert_eq!(recompute(&mut stage, ability), None, "{kind:?}");
        }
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

    /// `OWNER`'s team entity in the stage's scene, holding a mixin named `name`.
    fn team_holding(stage: &mut Stage, name: &str) {
        let scene = stage
            .harness
            .world
            .get::<InScene>(stage.avatar)
            .unwrap()
            .scene;
        let team = stage.harness.team_entity(crate::testing::OWNER, scene);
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
