//! The server's own damage for a hit.

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::AttackResult;
use open_shen_resources::{
    AbilityTables, ConstValues, DamageClampType, ElementReactions, LevelSuppress, ModifiedBy,
    ResourcePack,
};
use open_shen_types::{ElementType, EntityCategory, FightProp};
use open_shen_world_scene::entity::EntityKind;
use tracing::debug;

use crate::element::ReactionType;
use crate::hit::{AcceptedHit, HitSourceFn};
use crate::life::kill::gadget_owner;
use crate::props::init::CreatureLevel;
use crate::props::{FightProps, Layer};

/// The ability props only the damage formula reads.
///
/// world-ability keeps their piles.
pub const DAMAGE_PROPS: [&str; 29] = [
    "Actor_PhysicalMuteHurtDelta",
    "Actor_FireMuteHurtDelta",
    "Actor_WaterMuteHurtDelta",
    "Actor_GrassMuteHurtDelta",
    "Actor_ElecMuteHurtDelta",
    "Actor_IceMuteHurtDelta",
    "Actor_WindMuteHurtDelta",
    "Actor_RockMuteHurtDelta",
    ATTACK_BY_ROCK,
    DEFENSE_BY_ROCK,
    "Actor_ElemReactExplodeDelta",
    "Actor_ElemReactSteamDelta",
    "Actor_ElemReactBurnDelta",
    "Actor_ElemReactOvergrowDelta",
    "Actor_ElemReactMeltDelta",
    "Actor_ElemReactFreezeDelta",
    "Actor_ElemReactElectricDelta",
    "Actor_ElemReactSConductDelta",
    "Actor_ElemReactSwirlFireDelta",
    "Actor_ElemReactSwirlWaterDelta",
    "Actor_ElemReactSwirlElectricDelta",
    "Actor_ElemReactSwirlIceDelta",
    "Actor_ElemReactFrozenBrokenDelta",
    "Actor_ElemReactOverdoseElectricDelta",
    "Actor_ElemReactOverdoseGrassDelta",
    "Actor_ElemReactOvergrowFireDelta",
    "Actor_ElemReactOvergrowElectricDelta",
    OVERGROW_VARIATION,
    OVERGROW_VARIATION_EXTRA,
];

/// The overgrow variation delta is the sum of these two.
pub const OVERGROW_VARIATION: &str = "Actor_ElemReactOvergrowVariationDelta";
pub const OVERGROW_VARIATION_EXTRA: &str = "Actor_ElemReactOvergrowVariationExtraDelta";

const ATTACK_BY_ROCK: &str = "Actor_ElemAttackByRockRatio";
const DEFENSE_BY_ROCK: &str = "Actor_ElemDefenseByRockRatio";
const DEFENSE_RESIST: &str = "CONST_VALUE_DEFENSE_RESIST_RATIO";
const CRITICAL_LIMIT: &str = "CONST_VALUE_CRITICAL_LIMIT";
const ELEMENT_MASTERY: &str = "CONST_VALUE_ELEMENT_MASTERY_PARAM";
const MAX_DAMAGE: f32 = 9_999_999.0;
const MAX_LEVEL: u32 = 80;

/// The top owner search gives up past this many owners.
const MAX_OWNER_HOPS: usize = 10;

/// `DAMAGE_PROPS` values of one creature, 0 when absent.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct DamageProps(pub BTreeMap<&'static str, f32>);

impl DamageProps {
    pub fn get(&self, prop: &str) -> f32 {
        self.0.get(prop).copied().unwrap_or(0.0)
    }
}

/// A hit's `ConfigAttackInfo`, floats evaluated, as the damage mixins leave it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttackConfig {
    /// The ability's name, for the keep-the-client log.
    pub ability: String,
    /// The anim event a `ModifyDamage` mixin's `animEventNames` match, empty for other sites.
    pub anim_event_id: String,
    pub damage_percentage: f32,
    pub damage_percentage_ratio: f32,
    pub damage_extra: f32,
    pub bonus_critical: f32,
    pub bonus_critical_hurt: f32,
    /// Seeded from the attacker's `DEFENCE_IGNORE_RATIO` before the mixins run.
    pub defense_ignore_ratio: f32,
    /// Seeded from the attacker's `DEFENCE_IGNORE_DELTA` before the mixins run.
    pub defense_ignore_delta: f32,
    pub true_damage: bool,
    pub ignore_attacker_property: bool,
    pub ignore_level_diff: bool,
    pub ignore_modify_damage: bool,
    pub attack_type: String,
    pub attack_tag: String,
    pub attenuation_group: String,
    pub modified_by: ModifiedBy,
    /// A bullet's `bulletWane` damage percentage wane ratio, read as 1 when `None`.
    pub bullet_wane: Option<f32>,
}

/// `ClampDamageReceivedMixin`'s bounds, set in the defender's `onBeingHit`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageClamp {
    pub kind: DamageClampType,
    pub min: f32,
    pub max: f32,
}

/// One hit being recomputed, as the damage mixins read and change it.
#[derive(Clone, Debug, PartialEq)]
pub struct HitCalc {
    pub attacker: Entity,
    pub defender: Entity,
    pub element: ElementType,
    pub anim_event_id: String,
    pub attack: AttackConfig,
    pub clamp: Option<DamageClamp>,
    pub client_damage: f32,
    /// The damage as the defender's `onBeingHit` mixins see it.
    pub damage: f32,
    /// The hit's `attackee_hit_force_angle`, 0 without a hit collision.
    pub force_angle: f32,
    /// The hit's `attackee_hit_entity_angle`, 0 without a hit collision.
    pub entity_angle: f32,
    /// Set when a mixin the recompute does not model is in play.
    ///
    /// The hit keeps the client number.
    pub unresolved: Option<&'static str>,
}

/// The mixin hooks a hit walks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixinHook {
    HittingOther,
    BeHittingOther,
    BeingHit,
}

pub type AttackFn = fn(&mut World, &AttackResult, Entity) -> Option<AttackConfig>;
pub type DamageMixinsFn = fn(&mut World, Entity, MixinHook, &mut HitCalc);

/// Filled by crates above this one.
///
/// Unset `attack` keeps every client number.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct DamageHooks {
    /// The hit's attack site, given the attacker, or `None` to keep the client number.
    pub attack: Option<AttackFn>,
    /// One actor's mixins at one hook, in the order the data lists them.
    pub mixins: Option<DamageMixinsFn>,
    /// Reads an avatar's level, as avatars carry no `CreatureLevel`.
    ///
    /// player-core holds theirs.
    pub avatar_level: Option<fn(&World, Entity) -> Option<u32>>,
    /// Does a challenge count what shields absorb from this attacker?
    pub counts_absorbs: Option<fn(&World, Entity) -> bool>,
    /// The ability and modifier lookups of the hit, on every hit.
    pub hit_source: Option<HitSourceFn>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recomputed {
    pub damage: f32,
    pub critical: bool,
}

/// `CONST_VALUE_DEFENSE_RESIST_RATIO` and `CONST_VALUE_CRITICAL_LIMIT`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DamageConsts {
    pub a1: f32,
    pub b1: f32,
    pub c: f32,
    pub critical_min: f32,
    pub critical_max: f32,
}

impl DamageConsts {
    fn from_consts(consts: &ConstValues) -> Option<Self> {
        let slot = |name: &str, index: usize| consts.get(name)?.get(index)?.parse().ok();
        Some(Self {
            a1: slot(DEFENSE_RESIST, 0)?,
            b1: slot(DEFENSE_RESIST, 1)?,
            c: slot(DEFENSE_RESIST, 2)?,
            critical_min: slot(CRITICAL_LIMIT, 0)?,
            critical_max: slot(CRITICAL_LIMIT, 1)?,
        })
    }
}

/// Every creature number the formula reads, elements already resolved.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Inputs {
    pub attack: f32,
    pub critical: f32,
    pub critical_hurt: f32,
    pub add_hurt: f32,
    pub defense: f32,
    pub anti_critical: f32,
    pub sub_hurt: f32,
    pub attack_elem: f32,
    /// After `reduce_by_defense_ratio`.
    pub defense_elem: f32,
    /// 1 when the defender's mute prop is set, else 0.
    pub mute: f32,
    /// Both 0 for a Rock hit.
    pub attack_rock: f32,
    pub defense_rock: f32,
    pub attacker_level: u32,
    pub level_factor: f32,
    pub attenuation: f32,
    pub critical_rand: u32,
}

/// Everything a hit needs resolved before its mixins run.
struct HitSetup {
    hooks: DamageHooks,
    data: Arc<ResourcePack>,
    ability: String,
    calc: HitCalc,
    element: ElementType,
    consts: DamageConsts,
    add_prop: FightProp,
    sub_prop: FightProp,
    mute_prop: &'static str,
    attacker_level: u32,
    defender_level: u32,
    amplify: f32,
}

/// Recomputes an accepted hit's damage, or `None` to keep the client's number.
pub fn server_damage(
    world: &mut World,
    attack: &AttackResult,
    hit: &AcceptedHit,
) -> Option<Recomputed> {
    let mut setup = prepare_hit(world, attack, hit)?;
    let hooks = setup.hooks;

    run_hit_mixins(world, &hooks, &mut setup.calc);
    if let Some(reason) = setup.calc.unresolved {
        return kept(&setup.ability, reason);
    }

    let data = setup.data.clone();
    let inputs = damage_inputs(world, data.ability(), &setup, attack);
    let mut result = formula(&setup.calc.attack, &inputs, &setup.consts);
    setup.calc.damage = result.damage;

    let defender = setup.calc.defender;
    if let Some(run) = hooks.mixins {
        run(world, defender, MixinHook::BeingHit, &mut setup.calc);
    }
    if let Some(reason) = setup.calc.unresolved {
        return kept(&setup.ability, reason);
    }

    let props = world.get::<FightProps>(defender);
    let (cur_hp, max_hp) = props.map_or((0.0, 0.0), |props| (props.cur_hp(), props.max_hp()));
    let amplified = (setup.calc.damage * (1.0 + setup.amplify)).min(MAX_DAMAGE);
    result.damage = clamp_received(amplified, setup.calc.clamp, cur_hp, max_hp);

    Some(result)
}

/// The hit's attacker, attack site and hooks, or `None` when the client number stays.
fn attack_site(
    world: &mut World,
    attack: &AttackResult,
    hit: &AcceptedHit,
) -> Option<(Entity, AttackConfig, DamageHooks)> {
    let Some(attacker) = hit.attacker else {
        return kept("a hit", "it has no attacker");
    };
    let category = world.get::<EntityKind>(hit.defender).map(|kind| kind.0);
    if matches!(
        category,
        Some(EntityCategory::Weapon | EntityCategory::MassiveEntity)
    ) {
        return kept("a hit", "a weapon or massive entity defender");
    }

    let hooks = *world.resource::<DamageHooks>();
    let Some(site) = hooks.attack else {
        return kept("a hit", "no crate resolves attack sites");
    };

    // The site hook logs its own reason.
    let config = site(world, attack, attacker)?;

    Some((attacker, config, hooks))
}

/// Runs the guards and lookups of a hit, giving `None` when the client number stays.
fn prepare_hit(world: &mut World, attack: &AttackResult, hit: &AcceptedHit) -> Option<HitSetup> {
    let (attacker, config, hooks) = attack_site(world, attack, hit)?;
    let defender = hit.defender;
    let ability = config.ability.clone();
    let data = world.resource::<GameData>().0.clone();
    let tables = data.ability();
    let reactions = &tables.reactions;
    let const_values = &data.item().const_values;
    let Some(consts) = DamageConsts::from_consts(const_values) else {
        return kept(&ability, "the pack lacks the damage consts");
    };

    let Some(element) = ElementType::from_code(attack.element_type) else {
        return kept(&ability, "an unknown element code");
    };

    let Some((add_prop, sub_prop, mute_prop)) = element_props(element) else {
        return kept(&ability, "an element official reads no props for");
    };

    let amplify_reaction = ReactionType(attack.amplify_reaction_type);
    if !resolvable(element, amplify_reaction, &config, reactions) {
        return kept(
            &ability,
            "an overdose or reaction tag input is not modelled",
        );
    }

    let (Some(attacker_level), Some(defender_level)) = (
        creature_level(world, attacker),
        creature_level(world, defender),
    ) else {
        return kept(&ability, "a side without a level");
    };

    let amplify = match amplify(world, attack, attacker, element, reactions, const_values) {
        Ok(ratio) => ratio,
        Err(reason) => return kept(&ability, reason),
    };

    let collision = attack.hit_collision.as_ref();
    let calc = HitCalc {
        attacker,
        defender,
        element,
        anim_event_id: config.anim_event_id.clone(),
        attack: config,
        clamp: None,
        client_damage: hit.damage,
        damage: 0.0,
        force_angle: collision.map_or(0.0, |collision| collision.attackee_hit_force_angle),
        entity_angle: collision.map_or(0.0, |collision| collision.attackee_hit_entity_angle),
        unresolved: None,
    };

    Some(HitSetup {
        hooks,
        data,
        ability,
        calc,
        element,
        consts,
        add_prop,
        sub_prop,
        mute_prop,
        attacker_level,
        defender_level,
        amplify,
    })
}

/// Seeds the defence ignore props, then runs the owner's, attacker's and defender's mixins.
fn run_hit_mixins(world: &mut World, hooks: &DamageHooks, calc: &mut HitCalc) {
    let (attacker, defender) = (calc.attacker, calc.defender);
    calc.attack.defense_ignore_ratio = prop(world, attacker, FightProp::DefenceIgnoreRatio);
    calc.attack.defense_ignore_delta = prop(world, attacker, FightProp::DefenceIgnoreDelta);

    let Some(run) = hooks.mixins else {
        return;
    };

    if let Some(owner) = modifier_owner(world, attacker, calc.attack.modified_by) {
        run(world, owner, MixinHook::HittingOther, calc);
    }
    run(world, attacker, MixinHook::HittingOther, calc);
    run(world, defender, MixinHook::BeHittingOther, calc);
}

/// Reads every creature number the formula needs.
fn damage_inputs(
    world: &World,
    tables: &AbilityTables,
    setup: &HitSetup,
    attack: &AttackResult,
) -> Inputs {
    let calc = &setup.calc;
    let (attacker, defender) = (calc.attacker, calc.defender);

    let damage_props = |entity: Entity, name: &str| {
        world
            .get::<DamageProps>(entity)
            .map_or(0.0, |props| props.get(name))
    };
    let not_rock = setup.element != ElementType::Rock;
    let level_factor = level_factor(
        &tables.level_suppress,
        (setup.attacker_level, is_avatar_side(world, attacker)),
        (setup.defender_level, is_avatar_side(world, defender)),
        calc.attack.ignore_level_diff,
    );

    Inputs {
        attack: prop(world, attacker, FightProp::CurAttack),
        critical: prop(world, attacker, FightProp::Critical),
        critical_hurt: prop(world, attacker, FightProp::CriticalHurt),
        add_hurt: prop(world, attacker, FightProp::AddHurt),
        defense: prop(world, defender, FightProp::CurDefense),
        anti_critical: prop(world, defender, FightProp::AntiCritical),
        sub_hurt: prop(world, defender, FightProp::SubHurt),
        attack_elem: prop(world, attacker, setup.add_prop),
        defense_elem: reduce_by_defense_ratio(prop(world, defender, setup.sub_prop)),
        mute: if damage_props(defender, setup.mute_prop) > f32::EPSILON {
            1.0
        } else {
            0.0
        },
        attack_rock: if not_rock {
            damage_props(attacker, ATTACK_BY_ROCK)
        } else {
            0.0
        },
        defense_rock: if not_rock {
            damage_props(defender, DEFENSE_BY_ROCK)
        } else {
            0.0
        },
        attacker_level: setup.attacker_level,
        level_factor,
        attenuation: tables
            .attenuations
            .damage(&calc.attack.attenuation_group, attack.attack_count),
        critical_rand: xorshift(critical_hash(attack), 10_000),
    }
}

fn kept<T>(ability: &str, reason: &str) -> Option<T> {
    debug!("{ability} keeps the client damage: {reason}");
    None
}

/// Whether the hit's inputs are all modelled.
///
/// Overdose reads a level coefficient and a reaction tag a server dynamic value.
fn resolvable(
    element: ElementType,
    amplify: ReactionType,
    attack: &AttackConfig,
    reactions: &ElementReactions,
) -> bool {
    let overdose_element = matches!(element, ElementType::Grass | ElementType::Electric);
    let overdose = matches!(
        amplify,
        ReactionType::OVERDOSE_ELECTRIC | ReactionType::OVERDOSE_GRASS
    );
    let reaction_tag = reactions.by_attack_tag.contains_key(&attack.attack_tag);

    !(overdose_element && overdose) && !(attack.ignore_attacker_property && reaction_tag)
}

/// The add, sub and mute props of the hit element.
///
/// Other elements are not modelled.
fn element_props(element: ElementType) -> Option<(FightProp, FightProp, &'static str)> {
    use FightProp as P;

    let props = match element {
        ElementType::None => (P::PhysicalAddHurt, P::PhysicalSubHurt, DAMAGE_PROPS[0]),
        ElementType::Fire => (P::FireAddHurt, P::FireSubHurt, DAMAGE_PROPS[1]),
        ElementType::Water => (P::WaterAddHurt, P::WaterSubHurt, DAMAGE_PROPS[2]),
        ElementType::Grass => (P::GrassAddHurt, P::GrassSubHurt, DAMAGE_PROPS[3]),
        ElementType::Electric => (P::ElecAddHurt, P::ElecSubHurt, DAMAGE_PROPS[4]),
        ElementType::Ice => (P::IceAddHurt, P::IceSubHurt, DAMAGE_PROPS[5]),
        ElementType::Wind => (P::WindAddHurt, P::WindSubHurt, DAMAGE_PROPS[6]),
        ElementType::Rock => (P::RockAddHurt, P::RockSubHurt, DAMAGE_PROPS[7]),
        _ => return None,
    };

    Some(props)
}

/// The hit's amplify ratio, or the input that keeps the client number.
fn amplify(
    world: &World,
    attack: &AttackResult,
    attacker: Entity,
    element: ElementType,
    reactions: &ElementReactions,
    consts: &ConstValues,
) -> Result<f32, &'static str> {
    let rate = amplify_rate(
        reactions,
        ReactionType(attack.amplify_reaction_type),
        element,
    );
    if rate <= 0.0 {
        return Ok(rate);
    }

    // A gadget inherits its owner's reaction bonuses at creation; not modelled.
    if category(world, attacker) == Some(EntityCategory::Gadget) {
        return Err("a gadget's inherited reaction bonus is not modelled");
    }
    let params = mastery_params(consts, MasteryCurve::AddHurt)
        .ok_or("the pack lacks the element mastery params")?;

    let reaction = reaction_add_hurt_prop(ReactionType(attack.addhurt_reaction_type));
    let reaction_bonus = reaction.map_or(0.0, |name| {
        world
            .get::<DamageProps>(attacker)
            .map_or(0.0, |props| props.get(name))
    });
    let mastery = mastery_add_hurt(prop(world, attacker, FightProp::ElementMastery), params);

    Ok(amplify_ratio(rate, reaction_bonus + mastery))
}

/// The mastery const's slot pairs: add hurt, crystal shield HP and reaction add hurt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MasteryCurve {
    AddHurt,
    CrystalShieldHp,
    ReactionAddHurt,
}

impl MasteryCurve {
    const fn slots(self) -> (usize, usize) {
        match self {
            Self::AddHurt => (2, 3),
            Self::CrystalShieldHp => (4, 5),
            Self::ReactionAddHurt => (0, 1),
        }
    }
}

fn mastery_params(consts: &ConstValues, curve: MasteryCurve) -> Option<(f32, f32)> {
    let (scale, offset) = curve.slots();
    let slot = |index: usize| consts.get(ELEMENT_MASTERY)?.get(index)?.parse().ok();

    Some((slot(scale)?, slot(offset)?))
}

/// The curve on the entity's elemental mastery, or `None` when the pack lacks the mastery const.
pub fn mastery_bonus(world: &World, entity: Entity, curve: MasteryCurve) -> Option<f32> {
    let data = world.get_resource::<GameData>()?.0.clone();
    let params = mastery_params(&data.item().const_values, curve)?;

    Some(mastery_add_hurt(
        prop(world, entity, FightProp::ElementMastery),
        params,
    ))
}

/// The amplify reaction's rate for the hit element, else 0.
pub(crate) fn amplify_rate(
    reactions: &ElementReactions,
    reaction: ReactionType,
    element: ElementType,
) -> f32 {
    let name = match reaction {
        ReactionType::MELT => "Melt",
        ReactionType::STREAM => "Stream",
        _ => return 0.0,
    };
    reactions
        .amplify
        .get(name)
        .and_then(|rates| rates.get(element.excel_name()))
        .copied()
        .unwrap_or(0.0)
}

/// The ability prop adding to a reaction's damage.
///
/// Other reactions read none.
pub fn reaction_add_hurt_prop(reaction: ReactionType) -> Option<&'static str> {
    let prop = match reaction {
        ReactionType::EXPLODE => "Actor_ElemReactExplodeDelta",
        ReactionType::STREAM => "Actor_ElemReactSteamDelta",
        ReactionType::BURNING => "Actor_ElemReactBurnDelta",
        ReactionType::OVERGROW => "Actor_ElemReactOvergrowDelta",
        ReactionType::MELT => "Actor_ElemReactMeltDelta",
        ReactionType::FREEZE => "Actor_ElemReactFreezeDelta",
        ReactionType::SHOCK => "Actor_ElemReactElectricDelta",
        ReactionType::SUPERCONDUCTOR => "Actor_ElemReactSConductDelta",
        ReactionType::SWIRL_FIRE => "Actor_ElemReactSwirlFireDelta",
        ReactionType::SWIRL_WATER => "Actor_ElemReactSwirlWaterDelta",
        ReactionType::SWIRL_ELECTRIC => "Actor_ElemReactSwirlElectricDelta",
        ReactionType::SWIRL_ICE => "Actor_ElemReactSwirlIceDelta",
        ReactionType::FROZEN_BROKEN => "Actor_ElemReactFrozenBrokenDelta",
        ReactionType::OVERDOSE_ELECTRIC => "Actor_ElemReactOverdoseElectricDelta",
        ReactionType::OVERDOSE_GRASS => "Actor_ElemReactOverdoseGrassDelta",
        ReactionType::OVERGROW_MUSHROOM_FIRE => "Actor_ElemReactOvergrowFireDelta",
        ReactionType::OVERGROW_MUSHROOM_ELECTRIC => "Actor_ElemReactOvergrowElectricDelta",
        _ => return None,
    };
    Some(prop)
}

/// The add hurt of a mastery value.
///
/// `params` are slots 2 and 3 of the mastery const.
pub(crate) fn mastery_add_hurt(mastery: f32, (scale, offset): (f32, f32)) -> f32 {
    let denominator = (offset + mastery).abs();
    if denominator <= f32::EPSILON {
        return 0.0;
    }

    (scale * mastery / denominator).max(0.0)
}

/// The amplify ratio, given the rate and the attacker's reaction bonus.
pub(crate) fn amplify_ratio(rate: f32, bonus: f32) -> f32 {
    if rate <= 0.0 {
        return rate;
    }

    bonus * rate + rate + bonus
}

fn prop(world: &World, entity: Entity, prop: FightProp) -> f32 {
    world
        .get::<FightProps>(entity)
        .map_or(0.0, |props| props.get(prop, Layer::WithAbility))
}

/// `CreatureLevel`, else an avatar's through `DamageHooks`.
pub fn creature_level(world: &World, entity: Entity) -> Option<u32> {
    if let Some(level) = world.get::<CreatureLevel>(entity) {
        return Some(level.0);
    }

    world.get::<Avatar>(entity)?;
    let hook = world.get_resource::<DamageHooks>()?.avatar_level?;

    hook(world, entity)
}

fn category(world: &World, entity: Entity) -> Option<EntityCategory> {
    world.get::<EntityKind>(entity).map(|kind| kind.0)
}

/// An avatar, or a gadget an avatar owns.
fn is_avatar_side(world: &World, entity: Entity) -> bool {
    let owner = gadget_owner(world, entity);
    category(world, entity) == Some(EntityCategory::Avatar)
        || owner.is_some_and(|owner| category(world, owner) == Some(EntityCategory::Avatar))
}

/// The attacker's owner or top owner, by `canBeModifiedBy`.
fn modifier_owner(world: &World, attacker: Entity, by: ModifiedBy) -> Option<Entity> {
    let mut owner = gadget_owner(world, attacker)?;
    match by {
        ModifiedBy::None => None,
        ModifiedBy::Owner => Some(owner),
        ModifiedBy::OriginOwner => {
            for _ in 0..MAX_OWNER_HOPS {
                match gadget_owner(world, owner) {
                    Some(next) => owner = next,
                    None => return Some(owner),
                }
            }
            None
        }
    }
}

/// Halves a negative defense ratio and damps one past 0.75.
pub(crate) fn reduce_by_defense_ratio(ratio: f32) -> f32 {
    if ratio < 0.0 {
        return 0.5 * ratio;
    }
    if ratio > 0.75 {
        return ratio / (ratio + 0.25);
    }

    ratio
}

/// The defense share of the damage.
///
/// The attacker's level is not capped here.
pub(crate) fn defense_factor(defense: f32, attacker_level: u32, consts: &DamageConsts) -> f32 {
    let level = attacker_level as i32 as f32;
    (defense / (level * consts.a1 + defense + consts.b1)).max(0.0)
}

/// `LevelSuppressExcelConfigData` by level difference.
///
/// A row the sides do not fit reads row 0.
pub(crate) fn level_factor(
    table: &LevelSuppress,
    (attacker_level, attacker_avatar): (u32, bool),
    (defender_level, defender_avatar): (u32, bool),
    ignore_level_diff: bool,
) -> f32 {
    let diff = if ignore_level_diff {
        0
    } else {
        attacker_level.min(MAX_LEVEL) as i32 - defender_level.min(MAX_LEVEL) as i32
    };
    let Some(row) = table.get(diff) else {
        return 1.0;
    };

    let fits = (!attacker_avatar || row.is_attacker_player)
        && (!defender_avatar || row.is_defenser_player);
    if fits {
        return row.level_suppress_damage_co;
    }

    table.get(0).map_or(1.0, |row| row.level_suppress_damage_co)
}

/// Hashes the ids, timestamp, the hit point's nonzero floats and the count.
pub(crate) fn critical_hash(attack: &AttackResult) -> u32 {
    let mut hash = attack.attacker_id ^ attack.defense_id ^ attack.attack_timestamp_ms;
    let point = attack
        .hit_collision
        .as_ref()
        .and_then(|collision| collision.hit_point.as_ref());
    if let Some(point) = point {
        for value in [point.x, point.y, point.z] {
            if value != 0.0 {
                hash ^= value.to_bits();
            }
        }
    }

    hash ^ attack.attack_count
}

/// A 32-bit xorshift roll in `0..range`.
pub(crate) fn xorshift(seed: u32, range: u32) -> u32 {
    let mixed = (((seed << 13) ^ seed) >> 17) ^ (seed << 13) ^ seed;
    ((mixed << 5) ^ mixed) % range
}

/// The damage from the true damage branch down to the 0.01 floor.
pub(crate) fn formula(attack: &AttackConfig, inputs: &Inputs, consts: &DamageConsts) -> Recomputed {
    if attack.true_damage {
        let damage = (1.0 - inputs.mute).max(0.0) * attack.damage_extra;
        return floored(damage, false);
    }

    let kept = (1.0 - attack.defense_ignore_ratio).clamp(0.0, 1.0);
    let defense = (inputs.defense * kept - attack.defense_ignore_delta).max(0.0);
    let (damage, critical, critical_hurt) = if attack.ignore_attacker_property {
        (flat_damage(attack, inputs, consts, defense), false, 0.0)
    } else {
        attacker_damage(attack, inputs, consts, defense)
    };

    let rock = 1.0 - inputs.attack_rock - inputs.defense_rock;

    floored(rock * ((critical_hurt + 1.0) * damage), critical)
}

/// The damage of a hit that ignores the attacker's props.
fn flat_damage(attack: &AttackConfig, inputs: &Inputs, consts: &DamageConsts, defense: f32) -> f32 {
    let factor = (consts.c / (defense + consts.c)).max(0.0);
    let elemental = attack.damage_extra * (1.0 - inputs.defense_elem);

    (factor * ((1.0 - inputs.mute) * elemental * inputs.attenuation)).max(0.0)
}

/// The damage from the attacker's props, whether it crit and the crit hurt applied.
fn attacker_damage(
    attack: &AttackConfig,
    inputs: &Inputs,
    consts: &DamageConsts,
    defense: f32,
) -> (f32, bool, f32) {
    let ratio = defense_factor(defense, inputs.attacker_level, consts);
    let base = attack.damage_extra + inputs.attack * attack.damage_percentage;
    let bonus = inputs.attack_elem + (attack.damage_percentage_ratio + 1.0) + inputs.add_hurt
        - inputs.sub_hurt;
    let raw = bonus.max(0.0) * base;
    let wane = attack.bullet_wane.unwrap_or(1.0);
    let damage = (1.0 - ratio)
        * (((1.0 - inputs.defense_elem).max(0.0) * raw) * wane)
        * inputs.level_factor
        * inputs.attenuation
        * (1.0 - inputs.mute);

    let probability = (inputs.critical + attack.bonus_critical - inputs.anti_critical)
        .min(consts.critical_max)
        .max(consts.critical_min);
    let critical = inputs.critical_rand < (10_000.0 * probability) as i32 as u32;
    let critical_hurt = if critical {
        inputs.critical_hurt + attack.bonus_critical_hurt
    } else {
        0.0
    };

    (damage, critical, critical_hurt)
}

/// Under 0.0001 is no damage, anything above is at least 0.01.
fn floored(damage: f32, critical: bool) -> Recomputed {
    let damage = if damage >= 0.0001 {
        damage.max(0.01)
    } else {
        0.0
    };
    Recomputed { damage, critical }
}

/// `ClampDamageReceivedMixin`'s clamp.
///
/// A ratio of an HP at 0 leaves the damage alone.
fn clamp_received(damage: f32, clamp: Option<DamageClamp>, cur_hp: f32, max_hp: f32) -> f32 {
    let Some(clamp) = clamp else {
        return damage;
    };

    let within = |value: f32| {
        if value < clamp.min {
            clamp.min
        } else if clamp.max < value {
            clamp.max
        } else {
            value
        }
    };

    let hp = match clamp.kind {
        DamageClampType::DamageConstant => return within(damage),
        DamageClampType::HpCurPercent => cur_hp,
        DamageClampType::HpMaxPercent => max_hp,
    };

    if hp.abs() <= f32::EPSILON {
        return damage;
    }

    within(damage / hp) * hp
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use open_shen_proto::game::{HitCollision, Vector};
    use open_shen_resources::{ConstValueRow, LevelSuppressRow};

    use super::*;
    use crate::life::kill::KillHooks;

    /// The 7.2 pack's `CONST_VALUE_DEFENSE_RESIST_RATIO` and `CONST_VALUE_CRITICAL_LIMIT`.
    const CONSTS: DamageConsts = DamageConsts {
        a1: 5.0,
        b1: 500.0,
        c: 99_999_999.0,
        critical_min: 0.0,
        critical_max: 1.0,
    };

    fn close(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.01, "{actual} != {expected}");
    }

    fn physical() -> (AttackConfig, Inputs) {
        let attack = AttackConfig {
            damage_percentage: 1.5,
            damage_percentage_ratio: 0.2,
            damage_extra: 100.0,
            bonus_critical_hurt: 0.5,
            ..AttackConfig::default()
        };
        let inputs = Inputs {
            attack: 1000.0,
            critical: 0.5,
            critical_hurt: 1.0,
            add_hurt: 0.1,
            defense: 500.0,
            sub_hurt: 0.05,
            attack_elem: 0.3,
            defense_elem: 0.1,
            attacker_level: 90,
            level_factor: 1.0,
            attenuation: 0.5,
            critical_rand: 6000,
            ..Inputs::default()
        };

        (attack, inputs)
    }

    #[test]
    fn defense_factor_matches_hand_values() {
        close(defense_factor(500.0, 90, &CONSTS) * 1450.0, 500.0);
        close(defense_factor(100.0, 1, &CONSTS) * 605.0, 100.0);
        assert_eq!(defense_factor(0.0, 90, &CONSTS), 0.0);

        assert_eq!(reduce_by_defense_ratio(-0.2), -0.1);
        assert_eq!(reduce_by_defense_ratio(0.5), 0.5);
        close(reduce_by_defense_ratio(1.0), 0.8);
    }

    #[test]
    fn level_suppression_follows_the_table() {
        let row = |level, attacker, defenser, co| LevelSuppressRow {
            level,
            is_attacker_player: attacker,
            is_defenser_player: defenser,
            level_suppress_damage_co: co,
        };
        let rows = vec![
            row(0, true, true, 1.0),
            row(10, false, true, 1.5),
            row(-10, true, false, 0.5),
        ];
        let table = LevelSuppress::from_rows("suppress", rows).unwrap();

        assert_eq!(level_factor(&table, (100, false), (70, true), false), 1.5);
        assert_eq!(level_factor(&table, (70, true), (80, false), false), 0.5);
        assert_eq!(level_factor(&table, (80, true), (70, false), false), 1.0);
        assert_eq!(level_factor(&table, (100, false), (70, true), true), 1.0);
        assert_eq!(level_factor(&table, (30, false), (70, true), false), 1.0);
        let empty = LevelSuppress::default();
        assert_eq!(level_factor(&empty, (90, false), (1, true), false), 1.0);
    }

    #[test]
    fn the_critical_roll_matches_the_hash() {
        let point = Vector { x: 1.5, y: 0.0, z: -2.25, ..Vector::default() };
        let attack = AttackResult {
            attacker_id: 0x0100_0001,
            defense_id: 0x0200_0002,
            attack_timestamp_ms: 123_456,
            attack_count: 3,
            hit_collision: Some(HitCollision { hit_point: Some(point), ..HitCollision::default() }),
            ..AttackResult::default()
        };

        assert_eq!(critical_hash(&attack), 0xfcd1_e240);
        assert_eq!(xorshift(critical_hash(&attack), 10_000), 8220);
        assert_eq!(xorshift(0, 10_000), 0);
    }

    #[test]
    fn a_normal_hit_follows_the_formula() {
        let (attack, inputs) = physical();

        let plain = formula(&attack, &inputs, &CONSTS);
        close(plain.damage, 731.17);
        assert!(!plain.critical);

        let critical = Inputs { critical_rand: 100, ..inputs };
        let hit = formula(&attack, &critical, &CONSTS);
        close(hit.damage, 1827.93);
        assert!(hit.critical);

        let rock = Inputs { attack_rock: 0.1, defense_rock: 0.05, ..inputs };
        close(formula(&attack, &rock, &CONSTS).damage, 731.17 * 0.85);

        let muted = Inputs { mute: 1.0, ..inputs };
        assert_eq!(formula(&attack, &muted, &CONSTS).damage, 0.0);

        let ignore = AttackConfig { ignore_attacker_property: true, ..attack };
        close(formula(&ignore, &inputs, &CONSTS).damage, 45.0);
    }

    /// A Lv1 avatar with a Lv1 starter weapon on a hilichurl (res 10%), no crit roll.
    fn lv1_hit(base_attack: f32, damage_percentage: f32, defense: f32) -> (AttackConfig, Inputs) {
        let attack = AttackConfig { damage_percentage, ..AttackConfig::default() };
        let inputs = Inputs {
            attack: base_attack,
            critical: 0.05,
            critical_hurt: 0.5,
            defense,
            defense_elem: 0.1,
            attacker_level: 1,
            level_factor: 1.0,
            attenuation: 1.0,
            critical_rand: 9999,
            ..Inputs::default()
        };

        (attack, inputs)
    }

    #[test]
    fn the_observed_hits_differ_only_by_the_pyro_resonance() {
        // Kaeya's E (191.2%) on a Lv1 hilichurl, Zhongli's fourth hit (42.9389%) on a Lv5 one.
        let kaeya = lv1_hit(18.6984 + 23.245, 1.912, 500.0 * 1.01);
        let zhongli = lv1_hit(19.551 + 23.245, 0.429389, 500.0 * 1.05);

        for ((attack, inputs), server, client) in
            [(kaeya, 36.0881, 45.110126), (zhongli, 8.108691, 10.135864)]
        {
            let resonance = Inputs { attack: inputs.attack * 1.25, ..inputs };
            let without = formula(&attack, &inputs, &CONSTS).damage;
            let with = formula(&attack, &resonance, &CONSTS).damage;
            assert!((without - server).abs() < 1e-4, "{without} != {server}");
            assert!((with - client).abs() < 1e-4, "{with} != {client}");
        }
    }

    #[test]
    fn a_bullet_wane_scales_the_normal_hit_before_defense() {
        let (attack, inputs) = physical();
        let waned = AttackConfig { bullet_wane: Some(0.6), ..attack.clone() };
        let critical = Inputs { critical_rand: 100, ..inputs };

        close(formula(&waned, &inputs, &CONSTS).damage, 438.70);
        close(formula(&waned, &critical, &CONSTS).damage, 1096.76);

        let ignore = AttackConfig { ignore_attacker_property: true, ..waned.clone() };
        close(formula(&ignore, &inputs, &CONSTS).damage, 45.0);
        let true_damage = AttackConfig { true_damage: true, damage_extra: 250.0, ..waned };
        assert_eq!(formula(&true_damage, &inputs, &CONSTS).damage, 250.0);
    }

    #[test]
    fn a_true_damage_hit_is_its_damage_extra() {
        let (attack, inputs) = physical();
        let true_damage = AttackConfig { true_damage: true, damage_extra: 250.0, ..attack };

        let hit = formula(&true_damage, &inputs, &CONSTS);
        assert_eq!(hit.damage, 250.0);
        assert!(!hit.critical);

        let tiny = AttackConfig { damage_extra: 0.001, ..true_damage.clone() };
        assert_eq!(formula(&tiny, &inputs, &CONSTS).damage, 0.01);
        let muted = Inputs { mute: 1.0, ..inputs };
        assert_eq!(formula(&true_damage, &muted, &CONSTS).damage, 0.0);
    }

    fn reactions() -> ElementReactions {
        let melt = HashMap::from([("Fire".to_owned(), 1.0), ("Ice".to_owned(), 0.5)]);
        let stream = HashMap::from([("Fire".to_owned(), 0.5), ("Water".to_owned(), 1.0)]);

        ElementReactions {
            by_attack_tag: HashMap::from([("BurningDamage".to_owned(), "Burning".to_owned())]),
            amplify: HashMap::from([("Melt".to_owned(), melt), ("Stream".to_owned(), stream)]),
        }
    }

    #[test]
    fn only_an_overdose_or_a_reaction_tag_keeps_the_client_damage() {
        let reactions = reactions();
        let attack = AttackConfig::default();

        for element in [ElementType::Fire, ElementType::Ice, ElementType::Grass] {
            let resolves = resolvable(element, ReactionType::MELT, &attack, &reactions);
            assert!(resolves, "{element:?}");
        }
        assert!(resolvable(
            ElementType::Electric,
            ReactionType::default(),
            &attack,
            &reactions
        ));
        for overdose in [
            ReactionType::OVERDOSE_ELECTRIC,
            ReactionType::OVERDOSE_GRASS,
        ] {
            assert!(!resolvable(
                ElementType::Grass,
                overdose,
                &attack,
                &reactions
            ));
            assert!(!resolvable(
                ElementType::Electric,
                overdose,
                &attack,
                &reactions
            ));
            assert!(resolvable(ElementType::Fire, overdose, &attack, &reactions));
        }
        let reaction = AttackConfig {
            ignore_attacker_property: true,
            attack_tag: "BurningDamage".to_owned(),
            ..attack
        };
        let none = ReactionType::default();
        assert!(!resolvable(ElementType::Wind, none, &reaction, &reactions));
        assert!(element_props(ElementType::Frozen).is_none());
    }

    #[test]
    fn the_amplify_rate_is_the_table_rate_of_the_reaction_and_element() {
        let reactions = reactions();

        assert_eq!(
            amplify_rate(&reactions, ReactionType::MELT, ElementType::Fire),
            1.0
        );
        assert_eq!(
            amplify_rate(&reactions, ReactionType::MELT, ElementType::Ice),
            0.5
        );
        assert_eq!(
            amplify_rate(&reactions, ReactionType::STREAM, ElementType::Water),
            1.0
        );
        assert_eq!(
            amplify_rate(&reactions, ReactionType::MELT, ElementType::Water),
            0.0
        );
        assert_eq!(
            amplify_rate(&reactions, ReactionType::SHOCK, ElementType::Fire),
            0.0
        );
        assert_eq!(
            amplify_rate(&reactions, ReactionType::default(), ElementType::Fire),
            0.0
        );
    }

    #[test]
    fn each_reaction_reads_its_add_hurt_prop() {
        let pairs = [
            (ReactionType::EXPLODE, "Actor_ElemReactExplodeDelta"),
            (ReactionType::STREAM, "Actor_ElemReactSteamDelta"),
            (ReactionType::BURNING, "Actor_ElemReactBurnDelta"),
            (ReactionType::OVERGROW, "Actor_ElemReactOvergrowDelta"),
            (ReactionType::MELT, "Actor_ElemReactMeltDelta"),
            (ReactionType::FREEZE, "Actor_ElemReactFreezeDelta"),
            (ReactionType::SHOCK, "Actor_ElemReactElectricDelta"),
            (ReactionType::SUPERCONDUCTOR, "Actor_ElemReactSConductDelta"),
            (ReactionType::SWIRL_FIRE, "Actor_ElemReactSwirlFireDelta"),
            (ReactionType::SWIRL_WATER, "Actor_ElemReactSwirlWaterDelta"),
            (
                ReactionType::SWIRL_ELECTRIC,
                "Actor_ElemReactSwirlElectricDelta",
            ),
            (ReactionType::SWIRL_ICE, "Actor_ElemReactSwirlIceDelta"),
            (
                ReactionType::FROZEN_BROKEN,
                "Actor_ElemReactFrozenBrokenDelta",
            ),
            (
                ReactionType::OVERDOSE_ELECTRIC,
                "Actor_ElemReactOverdoseElectricDelta",
            ),
            (
                ReactionType::OVERDOSE_GRASS,
                "Actor_ElemReactOverdoseGrassDelta",
            ),
            (
                ReactionType::OVERGROW_MUSHROOM_FIRE,
                "Actor_ElemReactOvergrowFireDelta",
            ),
            (
                ReactionType::OVERGROW_MUSHROOM_ELECTRIC,
                "Actor_ElemReactOvergrowElectricDelta",
            ),
        ];

        for (reaction, prop) in pairs {
            assert_eq!(reaction_add_hurt_prop(reaction), Some(prop), "{reaction:?}");
            assert!(DAMAGE_PROPS.contains(&prop), "{prop}");
        }
        assert_eq!(reaction_add_hurt_prop(ReactionType::WET), None);
        assert_eq!(reaction_add_hurt_prop(ReactionType::default()), None);
    }

    #[test]
    fn each_mastery_curve_reads_its_slot_pair() {
        let row = ConstValueRow {
            name: ELEMENT_MASTERY.to_owned(),
            value: ["16.00", "2000", "2.78", "1400", "4.44", "1400"]
                .map(str::to_owned)
                .to_vec(),
        };
        let consts = ConstValues::from_rows("consts", vec![row]).unwrap();

        let add_hurt = mastery_params(&consts, MasteryCurve::AddHurt);
        assert_eq!(add_hurt, Some((2.78, 1400.0)));
        let crystal = mastery_params(&consts, MasteryCurve::CrystalShieldHp);
        assert_eq!(crystal, Some((4.44, 1400.0)));
        let reaction = mastery_params(&consts, MasteryCurve::ReactionAddHurt);
        assert_eq!(reaction, Some((16.0, 2000.0)));
        assert_eq!(
            mastery_params(&ConstValues::default(), MasteryCurve::AddHurt),
            None
        );
    }

    #[test]
    fn mastery_adds_the_curve() {
        // The 7.2 pack's `CONST_VALUE_ELEMENT_MASTERY_PARAM` slots 2 and 3.
        let params = (2.78, 1400.0);

        close(mastery_add_hurt(100.0, params) * 1000.0, 185.33);
        assert_eq!(mastery_add_hurt(0.0, params), 0.0);
        assert_eq!(mastery_add_hurt(1400.0, (2.78, -1400.0)), 0.0);
        assert_eq!(mastery_add_hurt(-100.0, params), 0.0);
    }

    #[test]
    fn an_amplify_ratio_scales_by_the_attacker_bonus() {
        assert_eq!(amplify_ratio(1.0, 0.0), 1.0);
        close(amplify_ratio(1.0, 0.5) * 100.0, 200.0);
        close(amplify_ratio(0.5, 0.2) * 100.0, 80.0);
        assert_eq!(amplify_ratio(0.0, 0.5), 0.0);
    }

    #[test]
    fn a_clamp_received_caps_at_its_hp_ratio() {
        let clamp = |kind| Some(DamageClamp { kind, min: 0.0, max: 0.2 });

        assert_eq!(
            clamp_received(500.0, clamp(DamageClampType::HpMaxPercent), 300.0, 1000.0),
            200.0
        );
        assert_eq!(
            clamp_received(500.0, clamp(DamageClampType::HpCurPercent), 300.0, 1000.0),
            60.0
        );
        assert_eq!(
            clamp_received(500.0, clamp(DamageClampType::DamageConstant), 300.0, 1000.0),
            0.2
        );
        assert_eq!(
            clamp_received(500.0, clamp(DamageClampType::HpMaxPercent), 0.0, 0.0),
            500.0
        );
    }

    #[derive(Component)]
    struct TestOwner(Entity);

    #[test]
    fn the_origin_owner_walk_gives_up_past_ten_owners() {
        let mut world = World::new();
        world.insert_resource(KillHooks {
            gadget_owner: Some(|world, gadget| world.get::<TestOwner>(gadget).map(|owner| owner.0)),
            ..KillHooks::default()
        });
        let mut chain = vec![world.spawn_empty().id()];
        for _ in 0..11 {
            let owner = *chain.last().unwrap();
            chain.push(world.spawn(TestOwner(owner)).id());
        }
        let first = world.spawn_empty().id();
        let second = world.spawn(TestOwner(first)).id();
        world.entity_mut(first).insert(TestOwner(second));

        let origin = |world: &World, entity| modifier_owner(world, entity, ModifiedBy::OriginOwner);
        assert_eq!(origin(&world, chain[10]), Some(chain[0]));
        assert_eq!(origin(&world, chain[11]), None);
        assert_eq!(origin(&world, first), None);
        let owner = modifier_owner(&world, chain[11], ModifiedBy::Owner);
        assert_eq!(owner, Some(chain[10]));
        assert_eq!(modifier_owner(&world, chain[11], ModifiedBy::None), None);
    }
}
