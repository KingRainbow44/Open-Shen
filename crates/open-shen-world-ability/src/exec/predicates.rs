//! Stage 1 predicates, as official `config_ability_predicate_impl.cpp` checks them.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::ids::owner_of;
use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_resources::{
    ActionTarget, ConfigPredicate, HasShieldType, MixinKind, PredicateKind, PredicateParams,
    RelationType, RelationalOperator, key_hash,
};
use open_shen_types::EntityCategory;
use open_shen_world_combat::{FightProps, HitCalc, KillHooks};
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::team::entities::{MpLevelEntity, TeamEntity};
use tracing::debug;

use crate::exec::actions::top_owner;
use crate::exec::mixins::MixinStates;
use crate::exec::{ExecCtx, Executors, eval};
use crate::instance::Abilities;
use crate::modifier::{AbilitySwitches, Modifiers};
use crate::state::{AbilityStates, TalentParams};
use crate::values::{GlobalValues, ServerGlobalValues};

/// Official's float `Equal` tolerance in `RelationalOperate`.
const EQUAL_EPSILON: f32 = 1.192_092_9e-7;

/// One predicate check on `ctx.target`, already resolved.
pub type PredicateFn = fn(&World, &PredicateCtx, &ConfigPredicate) -> bool;

/// Official `PredicateParam`: the source is the hook's entity, the target is resolved per entry.
#[derive(Clone, Copy)]
pub struct PredicateCtx<'a> {
    pub exec: &'a ExecCtx<'a>,
    /// `None` is official's null `target_ptr`, which nearly every check reads as false.
    pub target: Option<Entity>,
    /// The attack's `attackee_hit_entity_angle`; `None` outside a hit.
    pub attack_angle: Option<f32>,
    /// The hit a damage mixin checks; every hit predicate is false without one.
    pub hit: Option<&'a HitCalc>,
    /// The heal's tag, `None` outside a heal, where the heal tag check is false.
    pub heal_tag: Option<&'a str>,
}

/// The excel feature tags of an avatar or monster, as official `TxtConfigMgr` keeps them.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct FeatureTags(pub BTreeSet<u32>);

/// A gadget's excel `type`, the name `ByEntityTypes` matches; absent reads `Gadget`.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct GadgetEntityType(pub String);

pub(super) fn register(executors: &mut Executors) {
    let own: [(PredicateKind, PredicateFn); 21] = [
        (PredicateKind::And, by_and),
        (PredicateKind::Any, by_any),
        (PredicateKind::AttackTags, by_attack_tags),
        (PredicateKind::AttackType, by_attack_type),
        (PredicateKind::CompareWithTarget, by_compare_with_target),
        (PredicateKind::ElementReactionType, by_element_reaction_type),
        (PredicateKind::EntityTypes, by_entity_types),
        (PredicateKind::HasAbilityState, by_has_ability_state),
        (PredicateKind::HasElement, by_has_element),
        (PredicateKind::HasFeatureTag, by_has_feature_tag),
        (PredicateKind::HasShield, by_has_shield),
        (PredicateKind::HealTag, by_heal_tag),
        (PredicateKind::HitElement, by_hit_element),
        (PredicateKind::Not, by_not),
        (
            PredicateKind::TargetForwardAndSelfPosition,
            by_target_forward,
        ),
        (PredicateKind::TargetGlobalValue, by_target_global_value),
        (PredicateKind::TargetHpRatio, by_target_hp_ratio),
        (PredicateKind::TargetIsCaster, by_target_is_caster),
        (PredicateKind::TargetIsSelf, by_target_is_self),
        (PredicateKind::TargetLayoutArea, by_target_layout_area),
        (PredicateKind::UnlockTalentParam, by_unlock_talent_param),
    ];
    for (kind, f) in own {
        executors
            .predicate(kind, f)
            .expect("one executor per ability predicate kind");
    }
}

/// Official `evaluatePredicates`: every entry, each on its own target; an empty list passes.
pub fn run_predicates(world: &World, ctx: &PredicateCtx, predicates: &[ConfigPredicate]) -> bool {
    predicates
        .iter()
        .all(|predicate| evaluate(world, ctx, predicate))
}

/// Official `evaluatePredicate`: resolve the entry's `target`, then check.
fn evaluate(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let resolved = PredicateCtx {
        target: resolve_target(world, ctx, predicate.target),
        ..*ctx
    };
    check(world, &resolved, predicate)
}

/// A kind with no check passes, as official's base `ConfigAbilityPredicate::check`.
fn check(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    static UNCHECKED: AtomicU32 = AtomicU32::new(0);

    if let Some(check) = world.resource::<Executors>().predicate_fn(predicate.kind) {
        return check(world, ctx, predicate);
    }
    let count = UNCHECKED.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        debug!(
            "predicate {} not checked on the server, passed ({count} so far)",
            predicate.type_name
        );
    }
    true
}

/// Official `getSelectedPredicateParam`; any other name keeps the target.
fn resolve_target(world: &World, ctx: &PredicateCtx, target: ActionTarget) -> Option<Entity> {
    let source = ctx.exec.entity;
    match target {
        ActionTarget::SelfEntity => Some(source),
        ActionTarget::OriginOwner => top_owner(world, source),
        ActionTarget::Team => team_of(world, source),
        ActionTarget::TargetOriginOwner => ctx.target.and_then(|target| top_owner(world, target)),
        ActionTarget::TargetTeam => ctx.target.and_then(|target| team_of(world, target)),
        ActionTarget::MpLevel => mp_level_of(world, source),
        _ => ctx.target,
    }
}

/// The team entity of the player owning `entity`, in `entity`'s scene.
pub(crate) fn team_of(world: &World, entity: Entity) -> Option<Entity> {
    let (_, uid) = owner_of(world, entity)?;
    let scene = world.get::<InScene>(entity)?.scene;
    let mut teams = world.try_query::<(Entity, &TeamEntity, &InScene)>()?;
    teams
        .iter(world)
        .find(|(_, team, in_scene)| team.owner == uid && in_scene.scene == scene)
        .map(|(team, _, _)| team)
}

fn mp_level_of(world: &World, entity: Entity) -> Option<Entity> {
    let scene = world.get::<InScene>(entity)?.scene;
    let mut levels = world.try_query_filtered::<(Entity, &InScene), With<MpLevelEntity>>()?;
    levels
        .iter(world)
        .find(|(_, in_scene)| in_scene.scene == scene)
        .map(|(level, _)| level)
}

fn nested(predicate: &ConfigPredicate) -> &[ConfigPredicate] {
    match &predicate.params {
        PredicateParams::Nested(children) => children,
        _ => &[],
    }
}

/// Each child resolves its own target.
fn by_and(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    ctx.target.is_some()
        && nested(predicate)
            .iter()
            .all(|child| evaluate(world, ctx, child))
}

/// The children check this target; an empty list is false.
fn by_any(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    ctx.target.is_some()
        && nested(predicate)
            .iter()
            .any(|child| check(world, ctx, child))
}

/// Official is a NOR over the children on this target, not a NOT of their AND.
fn by_not(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    ctx.target.is_some()
        && !nested(predicate)
            .iter()
            .any(|child| check(world, ctx, child))
}

fn by_target_is_self(_: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(target), PredicateParams::Is(is_self)) = (ctx.target, &predicate.params) else {
        return false;
    };
    (target == ctx.exec.entity) == *is_self
}

fn by_target_is_caster(_: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(target), PredicateParams::Is(is_caster)) = (ctx.target, &predicate.params) else {
        return false;
    };
    (target == ctx.exec.caster) == *is_caster
}

/// Official `getClientEntityType`, by its config name.
fn client_type(world: &World, entity: Entity) -> &str {
    if world.get::<Avatar>(entity).is_some() {
        return "Avatar";
    }
    match world.get::<EntityKind>(entity).map(|kind| kind.0) {
        Some(EntityCategory::Monster) => "Monster",
        Some(EntityCategory::Npc) => "NPC",
        Some(EntityCategory::Gadget) => world
            .get::<GadgetEntityType>(entity)
            .map_or("Gadget", |kind| kind.0.as_str()),
        Some(EntityCategory::Team) => "Team",
        Some(EntityCategory::MpLevel) => "MPLevel",
        _ => "None",
    }
}

fn by_entity_types(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(target), PredicateParams::EntityTypes(params)) = (ctx.target, &predicate.params)
    else {
        return false;
    };
    let kind = client_type(world, target);
    let listed = params.entity_types.iter().any(|name| name == kind);
    listed != params.reject
}

fn by_target_global_value(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let PredicateParams::GlobalValue(params) = &predicate.params else {
        return false;
    };
    let entity = if params.force_by_caster {
        Some(ctx.exec.caster)
    } else {
        ctx.target
    };
    let Some(entity) = entity else {
        return false;
    };

    let key = key_hash(&params.key);
    let client = world
        .get::<GlobalValues>(entity)
        .and_then(|values| values.get(key));
    let server = world
        .get::<ServerGlobalValues>(entity)
        .and_then(|values| values.get(key));
    if client.is_none() && server.is_none() {
        return params.compare_type == RelationType::NoneOrEqual;
    }
    let server_first = world
        .get_resource::<AbilitySwitches>()
        .is_some_and(|switches| switches.use_server_dynamic_value);
    let held = server.filter(|_| server_first).or(client).unwrap_or(0.0);
    let kind = &predicate.type_name;
    let value = eval(world, ctx.exec, kind, &params.value);
    let max = eval(world, ctx.exec, kind, &params.max_value);

    match params.compare_type {
        RelationType::Equal | RelationType::NoneOrEqual => (held - value).abs() < EQUAL_EPSILON,
        RelationType::MoreThan => held > value,
        RelationType::LessAndEqual => held <= value,
        RelationType::Between => value < held && held < max,
        RelationType::MoreThanAndEqual => held >= value,
        RelationType::Unknown => false,
    }
}

/// Official `RelationalOperate`.
fn relate(logic: RelationalOperator, value: f32, config: f32) -> bool {
    match logic {
        RelationalOperator::Greater => value > config,
        RelationalOperator::GreaterOrEqual => value >= config,
        RelationalOperator::Equal => (value - config).abs() < EQUAL_EPSILON,
        RelationalOperator::Lesser => value < config,
        RelationalOperator::LesserOrEqual => value <= config,
    }
}

fn hp_ratio(world: &World, entity: Entity) -> Option<f32> {
    let props = world.get::<FightProps>(entity)?;
    let max = props.max_hp();
    Some(if max > EQUAL_EPSILON {
        props.cur_hp() / max
    } else {
        0.0
    })
}

/// `Equal` is false here, as official logs it an invalid logic type.
fn by_target_hp_ratio(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(target), PredicateParams::HpRatio(params)) = (ctx.target, &predicate.params) else {
        return false;
    };
    if params.logic == RelationalOperator::Equal {
        return false;
    }
    let ratio = eval(world, ctx.exec, &predicate.type_name, &params.hp_ratio);
    hp_ratio(world, target).is_some_and(|held| relate(params.logic, held, ratio))
}

fn by_has_ability_state(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(target), PredicateParams::AbilityState(state)) = (ctx.target, &predicate.params)
    else {
        return false;
    };
    world
        .get::<AbilityStates>(target)
        .is_some_and(|states| states.has(*state))
}

/// Official `hasElementTypeModifiers(element, true)` reads only the durability-zero flag.
fn by_has_element(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(target), PredicateParams::Element(element)) = (ctx.target, &predicate.params) else {
        return false;
    };
    let Some(modifiers) = world.get::<Modifiers>(target) else {
        return false;
    };
    modifiers.iter().any(|modifier| {
        modifier
            .element
            .is_some_and(|(held, _)| held == *element && !modifier.is_durability_zero)
    })
}

fn by_has_feature_tag(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(target), PredicateParams::FeatureTags(wanted)) = (ctx.target, &predicate.params)
    else {
        return false;
    };
    world
        .get::<FeatureTags>(target)
        .is_some_and(|tags| wanted.iter().any(|tag| tags.0.contains(tag)))
}

/// Official checks the shield mixin is held, not what is left of it.
fn by_has_shield(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(target), PredicateParams::Shield(kind)) = (ctx.target, &predicate.params) else {
        return false;
    };
    let Some(states) = world.get::<MixinStates>(target) else {
        return false;
    };
    let elite = states.holds(MixinKind::EliteShield);
    let element = states.holds(MixinKind::ElementShield);
    let global = states.holds(MixinKind::GlobalSubShield);
    match kind {
        HasShieldType::EliteShield => elite,
        HasShieldType::ElementShield => element,
        HasShieldType::GlobalShield => global,
        HasShieldType::All => elite || element || global,
        HasShieldType::Unknown => false,
    }
}

/// Reads the caster's avatar, never the target.
fn by_unlock_talent_param(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let PredicateParams::TalentParam(param) = &predicate.params else {
        return false;
    };
    let caster = ctx.exec.caster;
    let Some(ability) = world
        .get::<Abilities>(caster)
        .and_then(|abilities| abilities.get(ctx.exec.ability))
        .map(|instance| instance.config.hash)
    else {
        return false;
    };
    let avatar = if world.get::<Avatar>(caster).is_some() {
        Some(caster)
    } else {
        top_owner(world, caster).filter(|owner| world.get::<Avatar>(*owner).is_some())
    };
    avatar
        .and_then(|avatar| world.get::<TalentParams>(avatar))
        .is_some_and(|params| params.has(ability, key_hash(param)))
}

/// `Equal` is exact here, and only official's one `property`, `HPRatio`, compares.
fn by_compare_with_target(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(target), PredicateParams::CompareWithTarget(params)) =
        (ctx.target, &predicate.params)
    else {
        return false;
    };
    let source = if params.use_owner {
        let owner = world
            .get_resource::<KillHooks>()
            .and_then(|hooks| hooks.gadget_owner);
        owner.and_then(|owner| owner(world, ctx.exec.entity))
    } else {
        Some(ctx.exec.entity)
    };
    let (Some(source), true) = (source, params.property == "HPRatio") else {
        return false;
    };
    let ratio = |entity: Entity| {
        world
            .get::<FightProps>(entity)
            .map(|props| props.cur_hp() / (props.max_hp() + 1e-7))
    };
    let (Some(own), Some(other)) = (ratio(source), ratio(target)) else {
        return false;
    };
    match params.logic {
        RelationalOperator::Equal => own == other,
        logic => relate(logic, own, other),
    }
}

/// Climate areas are not loaded, so a monster is in official's default `Normal` climate, area 0.
fn by_target_layout_area(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(target), PredicateParams::LayoutArea(params)) = (ctx.target, &predicate.params)
    else {
        return false;
    };
    let monster = world
        .get::<EntityKind>(target)
        .is_some_and(|kind| kind.0 == EntityCategory::Monster);
    monster && params.climate_type == "Normal" && params.area_id == 0
}

fn by_target_forward(world: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(angle), PredicateParams::Forward(params)) = (ctx.attack_angle, &predicate.params)
    else {
        return false;
    };
    let value = eval(world, ctx.exec, &predicate.type_name, &params.value);
    relate(params.logic, angle, value)
}

fn by_attack_tags(_: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(hit), PredicateParams::Names(tags)) = (ctx.hit, &predicate.params) else {
        return false;
    };
    tags.contains(&hit.attack.attack_tag)
}

/// The 7.2 client's check: false outside a heal, ordinal match on the heal's tag.
fn by_heal_tag(_: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(tag), PredicateParams::Names(tags)) = (ctx.heal_tag, &predicate.params) else {
        return false;
    };
    tags.iter().any(|listed| listed == tag)
}

fn by_attack_type(_: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(hit), PredicateParams::Name(attack_type)) = (ctx.hit, &predicate.params) else {
        return false;
    };
    hit.attack.attack_type == *attack_type
}

fn by_hit_element(_: &World, ctx: &PredicateCtx, predicate: &ConfigPredicate) -> bool {
    let (Some(hit), PredicateParams::Name(element)) = (ctx.hit, &predicate.params) else {
        return false;
    };
    hit.element.excel_name() == element
}

/// The reaction `attacktagToElementreactionDictionary` names for the hit's tag.
fn by_element_reaction_type(
    world: &World,
    ctx: &PredicateCtx,
    predicate: &ConfigPredicate,
) -> bool {
    let (Some(hit), PredicateParams::Name(reaction)) = (ctx.hit, &predicate.params) else {
        return false;
    };
    let data = &world.resource::<GameData>().0;
    let reactions = &data.ability().reactions.by_attack_tag;
    reactions.get(&hit.attack.attack_tag) == Some(reaction)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        AbilityScalarValueEntry, AbilityString, ability_scalar_value_entry, ability_string,
    };
    use open_shen_resources::{
        AbilityState, CompareWithTargetParams, ConfigTypeName, DynamicFloat, EntityTypesParams,
        ForwardParams, GlobalValueParams, HpRatioParams, LayoutAreaParams,
    };
    use open_shen_types::{AbilityHash, ElementType, FightProp};
    use open_shen_world_combat::AttackConfig;

    use super::*;
    use crate::exec::mixins::{MixinSlot, MixinSource, MixinState, hook_ctx, set_state};
    use crate::exec::testing::{Stage, TESTED};
    use crate::ids::InstancedAbilityId;
    use crate::state::push_state;
    use crate::values::set_global_value;

    fn predicate(kind: PredicateKind, params: PredicateParams) -> ConfigPredicate {
        ConfigPredicate {
            kind,
            type_name: ConfigTypeName(kind.type_name().into()),
            target: ActionTarget::Target,
            params,
        }
    }

    fn aimed(target: ActionTarget, predicate: ConfigPredicate) -> ConfigPredicate {
        ConfigPredicate {
            target,
            ..predicate
        }
    }

    fn is_self(is_self: bool) -> ConfigPredicate {
        predicate(PredicateKind::TargetIsSelf, PredicateParams::Is(is_self))
    }

    fn unknown() -> ConfigPredicate {
        ConfigPredicate {
            type_name: ConfigTypeName("ByHasModifier".into()),
            ..predicate(PredicateKind::Other, PredicateParams::None)
        }
    }

    fn stage() -> Stage {
        Stage::new(&[(FightProp::BaseHp, 1000.0)])
    }

    /// The avatar's predicates on `target`, with an ability instance held by the avatar.
    fn holds(stage: &Stage, target: Option<Entity>, list: &[ConfigPredicate]) -> bool {
        holds_at(stage, target, None, list)
    }

    fn holds_at(
        stage: &Stage,
        target: Option<Entity>,
        attack_angle: Option<f32>,
        list: &[ConfigPredicate],
    ) -> bool {
        let world = &stage.harness.world;
        let ability = world
            .get::<Abilities>(stage.avatar)
            .and_then(|abilities| {
                abilities
                    .iter()
                    .find(|instance| instance.config.hash == TESTED)
            })
            .map(|instance| instance.id)
            .unwrap_or(InstancedAbilityId(1));
        let exec = hook_ctx(stage.avatar, stage.avatar, ability, None);
        let ctx = PredicateCtx {
            exec: &exec,
            target,
            attack_angle,
            hit: None,
            heal_tag: None,
        };
        run_predicates(world, &ctx, list)
    }

    fn global(stage: &mut Stage, entity: Entity, name: &str, value: f32) {
        let entry = AbilityScalarValueEntry {
            key: Some(AbilityString {
                r#type: Some(ability_string::Type::Str(name.to_owned())),
                ..AbilityString::default()
            }),
            value: Some(ability_scalar_value_entry::Value::FloatValue(value)),
            ..AbilityScalarValueEntry::default()
        };
        set_global_value(&mut stage.harness.world, entity, &entry).unwrap();
    }

    #[test]
    fn a_predicate_list_stops_at_the_first_false_and_an_empty_one_passes() {
        let stage = stage();
        let (avatar, monster) = (stage.avatar, stage.monster);

        assert!(holds(&stage, Some(monster), &[]));
        assert!(holds(&stage, Some(monster), &[is_self(false)]));
        assert!(!holds(
            &stage,
            Some(monster),
            &[is_self(false), is_self(true)]
        ));
        assert!(holds(&stage, Some(avatar), &[is_self(true)]));
        assert!(!holds(&stage, None, &[is_self(false)]));
    }

    fn on_hit(stage: &Stage, element: ElementType, list: &[ConfigPredicate]) -> bool {
        let exec = hook_ctx(stage.avatar, stage.avatar, InstancedAbilityId(1), None);
        let hit = HitCalc {
            attacker: stage.avatar,
            defender: stage.monster,
            element,
            anim_event_id: String::new(),
            attack: AttackConfig {
                attack_tag: "BurningDamage".to_owned(),
                attack_type: "Melee".to_owned(),
                ..AttackConfig::default()
            },
            clamp: None,
            client_damage: 0.0,
            damage: 0.0,
            force_angle: 0.0,
            entity_angle: 0.0,
            unresolved: None,
        };
        let ctx = PredicateCtx {
            exec: &exec,
            target: Some(stage.monster),
            attack_angle: None,
            hit: Some(&hit),
            heal_tag: None,
        };
        run_predicates(&stage.harness.world, &ctx, list)
    }

    fn names(names: &[&str]) -> PredicateParams {
        PredicateParams::Names(names.iter().map(|name| (*name).to_owned()).collect())
    }

    fn name(name: &str) -> PredicateParams {
        PredicateParams::Name(name.to_owned())
    }

    fn on_heal(stage: &Stage, tag: Option<&str>, list: &[ConfigPredicate]) -> bool {
        let exec = hook_ctx(stage.avatar, stage.avatar, InstancedAbilityId(1), None);
        let ctx = PredicateCtx {
            exec: &exec,
            target: Some(stage.avatar),
            attack_angle: None,
            hit: None,
            heal_tag: tag,
        };
        run_predicates(&stage.harness.world, &ctx, list)
    }

    #[test]
    fn the_heal_tag_check_passes_only_a_listed_heal_tag() {
        let stage = stage();
        let check = [predicate(
            PredicateKind::HealTag,
            names(&["Clorinde_ElementalArt_Heal"]),
        )];

        assert!(on_heal(&stage, Some("Clorinde_ElementalArt_Heal"), &check));
        assert!(!on_heal(&stage, Some("ReHPFoodHeal"), &check));
        assert!(!on_heal(&stage, Some(""), &check));
        assert!(!on_heal(&stage, None, &check));
    }

    #[test]
    fn by_attack_tags_matches_a_listed_hit_tag() {
        let stage = stage();
        let tags = |list| [predicate(PredicateKind::AttackTags, names(list))];

        assert!(on_hit(
            &stage,
            ElementType::None,
            &tags(&["Normal", "BurningDamage"])
        ));
        assert!(!on_hit(&stage, ElementType::None, &tags(&["Normal"])));
        assert!(!holds(
            &stage,
            Some(stage.monster),
            &tags(&["BurningDamage"])
        ));
    }

    #[test]
    fn by_attack_type_matches_the_hit_attack_type() {
        let stage = stage();
        let of_type = |kind| [predicate(PredicateKind::AttackType, name(kind))];

        assert!(on_hit(&stage, ElementType::None, &of_type("Melee")));
        assert!(!on_hit(&stage, ElementType::None, &of_type("Range")));
        assert!(!holds(&stage, Some(stage.monster), &of_type("Melee")));
    }

    #[test]
    fn by_hit_element_matches_the_hit_element_name() {
        let stage = stage();
        let element = |element| [predicate(PredicateKind::HitElement, name(element))];

        assert!(on_hit(&stage, ElementType::Wind, &element("Wind")));
        assert!(on_hit(&stage, ElementType::None, &element("None")));
        assert!(!on_hit(&stage, ElementType::Rock, &element("Wind")));
        assert!(!holds(&stage, Some(stage.monster), &element("None")));
    }

    #[test]
    fn by_element_reaction_type_reads_the_reaction_of_the_hit_tag() {
        let mut stage = stage();
        let mut tables = crate::testing::ability_tables();
        tables.reactions.by_attack_tag =
            [("BurningDamage".to_owned(), "Burning".to_owned())].into();
        let mut pack = crate::testing::pack();
        pack.set_ability(tables);
        stage
            .harness
            .world
            .insert_resource(GameData(std::sync::Arc::new(pack)));
        let reaction = |kind| [predicate(PredicateKind::ElementReactionType, name(kind))];

        assert!(on_hit(&stage, ElementType::None, &reaction("Burning")));
        assert!(!on_hit(&stage, ElementType::None, &reaction("Melt")));
        assert!(!holds(&stage, Some(stage.monster), &reaction("Burning")));
    }

    #[test]
    fn an_unimplemented_predicate_is_true_as_official() {
        let stage = stage();

        assert!(holds(&stage, Some(stage.monster), &[unknown()]));
    }

    #[test]
    fn a_predicate_target_resolves_as_official() {
        let mut stage = stage();
        let (avatar, monster) = (stage.avatar, stage.monster);
        let scene = stage.harness.big_world();
        let team = stage.harness.team_entity(crate::testing::OWNER, scene);

        assert!(holds(
            &stage,
            Some(monster),
            &[aimed(ActionTarget::SelfEntity, is_self(true))]
        ));
        assert!(holds(
            &stage,
            Some(monster),
            &[aimed(ActionTarget::Caster, is_self(false))]
        ));
        let team_is_team = predicate(
            PredicateKind::EntityTypes,
            PredicateParams::EntityTypes(EntityTypesParams {
                entity_types: vec!["Team".to_owned()],
                reject: false,
            }),
        );
        assert!(holds(
            &stage,
            Some(monster),
            &[aimed(ActionTarget::Team, team_is_team.clone())]
        ));
        assert!(holds(
            &stage,
            Some(avatar),
            &[aimed(ActionTarget::TargetTeam, team_is_team)]
        ));
        assert_ne!(team, avatar);
        assert!(!holds(
            &stage,
            Some(avatar),
            &[aimed(ActionTarget::OriginOwner, is_self(false))]
        ));
    }

    #[test]
    fn by_and_resolves_each_child_but_by_any_and_by_not_check_on_their_own_target() {
        let stage = stage();
        let monster = stage.monster;
        let own = aimed(ActionTarget::SelfEntity, is_self(true));
        let nested = |kind| predicate(kind, PredicateParams::Nested(vec![own.clone()]));

        assert!(holds(&stage, Some(monster), &[nested(PredicateKind::And)]));
        assert!(!holds(&stage, Some(monster), &[nested(PredicateKind::Any)]));
        assert!(holds(&stage, Some(monster), &[nested(PredicateKind::Not)]));
        let empty = |kind| predicate(kind, PredicateParams::Nested(Vec::new()));
        assert!(!holds(&stage, Some(monster), &[empty(PredicateKind::Any)]));
        assert!(holds(&stage, Some(monster), &[empty(PredicateKind::Not)]));
    }

    #[test]
    fn by_not_is_false_when_any_child_holds() {
        let stage = stage();
        let not = predicate(
            PredicateKind::Not,
            PredicateParams::Nested(vec![is_self(true), is_self(false)]),
        );

        assert!(!holds(&stage, Some(stage.monster), &[not]));
    }

    #[test]
    fn by_target_is_caster_compares_with_the_ability_caster() {
        let stage = stage();
        let caster = |is| predicate(PredicateKind::TargetIsCaster, PredicateParams::Is(is));

        assert!(holds(&stage, Some(stage.avatar), &[caster(true)]));
        assert!(holds(&stage, Some(stage.monster), &[caster(false)]));
    }

    #[test]
    fn by_entity_types_matches_the_client_type_and_flips_on_reject() {
        let mut stage = stage();
        let types = |names: &[&str], reject| {
            let params = EntityTypesParams {
                entity_types: names.iter().map(|name| (*name).to_owned()).collect(),
                reject,
            };
            predicate(
                PredicateKind::EntityTypes,
                PredicateParams::EntityTypes(params),
            )
        };
        let gadget = stage
            .harness
            .world
            .spawn(EntityKind(EntityCategory::Gadget))
            .id();

        assert!(holds(
            &stage,
            Some(stage.monster),
            &[types(&["Monster"], false)]
        ));
        assert!(holds(
            &stage,
            Some(stage.avatar),
            &[types(&["Monster"], true)]
        ));
        assert!(holds(&stage, Some(gadget), &[types(&["Gadget"], false)]));
        stage
            .harness
            .world
            .entity_mut(gadget)
            .insert(GadgetEntityType("Platform".to_owned()));
        assert!(holds(&stage, Some(gadget), &[types(&["Platform"], false)]));
    }

    #[test]
    fn by_target_global_value_compares_with_the_compare_type() {
        let mut stage = stage();
        let monster = stage.monster;
        global(&mut stage, monster, "_Phase", 2.0);
        let compare = |key: &str, compare_type, value, max| {
            let params = GlobalValueParams {
                key: key.to_owned(),
                value: DynamicFloat::Const(value),
                max_value: DynamicFloat::Const(max),
                force_by_caster: false,
                compare_type,
            };
            predicate(
                PredicateKind::TargetGlobalValue,
                PredicateParams::GlobalValue(Box::new(params)),
            )
        };
        let on = |predicate| holds(&stage, Some(monster), &[predicate]);

        assert!(on(compare("_Phase", RelationType::Equal, 2.0, 0.0)));
        assert!(on(compare("_Phase", RelationType::MoreThan, 1.0, 0.0)));
        assert!(!on(compare("_Phase", RelationType::LessAndEqual, 1.0, 0.0)));
        assert!(on(compare("_Phase", RelationType::Between, 1.0, 3.0)));
        assert!(!on(compare("_Phase", RelationType::Between, 2.0, 3.0)));
        assert!(on(compare(
            "_Phase",
            RelationType::MoreThanAndEqual,
            2.0,
            0.0
        )));
        assert!(on(compare("_None", RelationType::NoneOrEqual, 5.0, 0.0)));
        assert!(!on(compare("_None", RelationType::Equal, 0.0, 0.0)));
    }

    #[test]
    fn by_target_global_value_reads_a_client_only_value_under_the_server_switch() {
        let mut stage = stage();
        let monster = stage.monster;
        global(&mut stage, monster, "_Phase", 2.0);
        stage.harness.world.insert_resource(AbilitySwitches {
            use_server_dynamic_value: true,
            ..AbilitySwitches::default()
        });
        let params = GlobalValueParams {
            key: "_Phase".to_owned(),
            value: DynamicFloat::Const(2.0),
            ..GlobalValueParams::default()
        };
        let equal = predicate(
            PredicateKind::TargetGlobalValue,
            PredicateParams::GlobalValue(Box::new(params)),
        );

        assert!(holds(&stage, Some(monster), &[equal]));
    }

    #[test]
    fn by_target_hp_ratio_compares_the_ratio_and_refuses_equal() {
        let mut stage = stage();
        let monster = stage.monster;
        open_shen_world_combat::set_hp_ratio(&mut stage.harness.world, monster, 0.4);
        let ratio = |logic, value| {
            let params = HpRatioParams {
                logic,
                hp_ratio: DynamicFloat::Const(value),
            };
            predicate(
                PredicateKind::TargetHpRatio,
                PredicateParams::HpRatio(params),
            )
        };

        assert!(holds(
            &stage,
            Some(monster),
            &[ratio(RelationalOperator::Lesser, 0.5)]
        ));
        assert!(!holds(
            &stage,
            Some(monster),
            &[ratio(RelationalOperator::Greater, 0.5)]
        ));
        assert!(!holds(
            &stage,
            Some(monster),
            &[ratio(RelationalOperator::Equal, 0.4)]
        ));
    }

    #[test]
    fn by_has_ability_state_reads_the_ability_states() {
        let mut stage = stage();
        let monster = stage.monster;
        push_state(
            &mut stage.harness.world,
            monster,
            AbilityState::ElementFrozen,
            0,
        );
        let state = |state| {
            predicate(
                PredicateKind::HasAbilityState,
                PredicateParams::AbilityState(state),
            )
        };

        assert!(holds(
            &stage,
            Some(monster),
            &[state(AbilityState::ElementFrozen)]
        ));
        assert!(!holds(
            &stage,
            Some(monster),
            &[state(AbilityState::Invincible)]
        ));
    }

    #[test]
    fn by_has_element_reads_element_modifiers_not_flagged_durability_zero() {
        let mut stage = stage();
        let (avatar, monster) = (stage.avatar, stage.monster);
        let wet = |id: u32, durability, is_durability_zero| crate::modifier::AppliedModifier {
            element: Some((AbilityHash::of("Water"), durability)),
            is_durability_zero,
            ..crate::testing::modifier(avatar, InstancedAbilityId(1), id)
        };
        let has = |stage: &Stage, name: &str| {
            let check = predicate(
                PredicateKind::HasElement,
                PredicateParams::Element(AbilityHash::of(name)),
            );
            holds(stage, Some(monster), &[check])
        };
        let world = &mut stage.harness.world;
        crate::modifier::apply_modifier(world, monster, wet(1, 25.0, true)).unwrap();
        assert!(!has(&stage, "Water"));

        let world = &mut stage.harness.world;
        crate::modifier::apply_modifier(world, monster, wet(2, 0.0, false)).unwrap();
        assert!(has(&stage, "Water"));
        assert!(!has(&stage, "Fire"));
    }

    #[test]
    fn by_has_feature_tag_reads_the_feature_tags() {
        let mut stage = stage();
        let monster = stage.monster;
        let tags = |list: Vec<u32>| {
            predicate(
                PredicateKind::HasFeatureTag,
                PredicateParams::FeatureTags(list),
            )
        };
        assert!(!holds(&stage, Some(monster), &[tags(vec![1051])]));

        stage
            .harness
            .world
            .entity_mut(monster)
            .insert(FeatureTags(BTreeSet::from([1003, 1051])));

        assert!(holds(&stage, Some(monster), &[tags(vec![9, 1051])]));
        assert!(!holds(&stage, Some(monster), &[tags(vec![9])]));
    }

    #[test]
    fn by_has_shield_reads_the_held_shield_mixins_by_type() {
        let mut stage = stage();
        let monster = stage.monster;
        let shield = |kind| predicate(PredicateKind::HasShield, PredicateParams::Shield(kind));
        let slot = MixinSlot {
            source: MixinSource::Ability(InstancedAbilityId(1)),
            local_id: 2,
        };
        assert!(!holds(&stage, Some(monster), &[shield(HasShieldType::All)]));

        let state = MixinState::Shield {
            cur: 0.0,
            max: 10.0,
        };
        set_state(
            &mut stage.harness.world,
            monster,
            slot,
            MixinKind::EliteShield,
            state,
        );

        assert!(holds(
            &stage,
            Some(monster),
            &[shield(HasShieldType::EliteShield)]
        ));
        assert!(holds(&stage, Some(monster), &[shield(HasShieldType::All)]));
        assert!(!holds(
            &stage,
            Some(monster),
            &[shield(HasShieldType::GlobalShield)]
        ));
        assert!(!holds(
            &stage,
            Some(monster),
            &[shield(HasShieldType::Unknown)]
        ));
    }

    #[test]
    fn by_unlock_talent_param_reads_the_casters_talent_params() {
        let mut stage = stage();
        let avatar = stage.avatar;
        stage.ability(avatar, Vec::new(), &[]);
        let talent = predicate(
            PredicateKind::UnlockTalentParam,
            PredicateParams::TalentParam("C4".to_owned()),
        );
        assert!(!holds(
            &stage,
            Some(stage.monster),
            std::slice::from_ref(&talent)
        ));

        let params = TalentParams(BTreeSet::from([(TESTED, key_hash("C4"))]));
        stage.harness.world.entity_mut(avatar).insert(params);

        assert!(holds(&stage, Some(stage.monster), &[talent]));
    }

    #[test]
    fn by_compare_with_target_compares_hp_ratios() {
        let mut stage = stage();
        let monster = stage.monster;
        open_shen_world_combat::set_hp_ratio(&mut stage.harness.world, monster, 0.5);
        let compare = |logic, property: &str| {
            let params = CompareWithTargetParams {
                logic,
                use_owner: false,
                property: property.to_owned(),
            };
            predicate(
                PredicateKind::CompareWithTarget,
                PredicateParams::CompareWithTarget(params),
            )
        };

        assert!(holds(
            &stage,
            Some(monster),
            &[compare(RelationalOperator::Greater, "HPRatio")]
        ));
        assert!(!holds(
            &stage,
            Some(monster),
            &[compare(RelationalOperator::Lesser, "HPRatio")]
        ));
        assert!(!holds(
            &stage,
            Some(monster),
            &[compare(RelationalOperator::Greater, "Other")]
        ));
    }

    #[test]
    fn by_target_layout_area_reads_a_monster_in_the_normal_climate() {
        let stage = stage();
        let area = |climate: &str, area_id| {
            let params = LayoutAreaParams {
                climate_type: climate.to_owned(),
                area_id,
            };
            predicate(
                PredicateKind::TargetLayoutArea,
                PredicateParams::LayoutArea(params),
            )
        };

        assert!(holds(&stage, Some(stage.monster), &[area("Normal", 0)]));
        assert!(!holds(&stage, Some(stage.monster), &[area("Cold", 1)]));
        assert!(!holds(&stage, Some(stage.avatar), &[area("Normal", 0)]));
    }

    #[test]
    fn by_target_forward_reads_the_hit_angle_and_is_false_without_a_hit() {
        let stage = stage();
        let forward = predicate(
            PredicateKind::TargetForwardAndSelfPosition,
            PredicateParams::Forward(ForwardParams {
                logic: RelationalOperator::Lesser,
                value: DynamicFloat::Const(90.0),
            }),
        );

        assert!(!holds_at(
            &stage,
            Some(stage.monster),
            None,
            std::slice::from_ref(&forward)
        ));
        assert!(holds_at(
            &stage,
            Some(stage.monster),
            Some(30.0),
            std::slice::from_ref(&forward)
        ));
        assert!(!holds_at(
            &stage,
            Some(stage.monster),
            Some(120.0),
            &[forward]
        ));
    }
}
