//! Modifier properties: official `AbilityComp::addProperty`, its piles and their fight props.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::{Avatar, PropMap, PropSource, PropSources};
use open_shen_resources::{AbilityProps, ConfigModifier, DynamicFloat};
use open_shen_types::FightProp;
use open_shen_world_combat::{DAMAGE_PROPS, DamageProps, FallingDamageRatio, set_hp_ratio};

use crate::modifier::ModifierKey;

/// One config property of an applied modifier, evaluated when the modifier was applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModifierProperty {
    /// The ability prop, spelt as in official's 3.4 table.
    pub prop: &'static str,
    pub value: f32,
    /// The modifier's `isLimitedProperties`.
    pub limited: bool,
}

/// Official `AbilityDataMgr` constructor: each 3.4 ability prop and the fight props it moves.
const FIGHT_PROPS: &[(&str, &[FightProp])] = &[
    ("Actor_MaxHPRatio", &[FightProp::HpPercent]),
    ("Actor_MaxHPDelta", &[FightProp::Hp]),
    ("Actor_DefenceRatio", &[FightProp::DefensePercent]),
    (
        "Actor_DefenceDelta",
        &[FightProp::Defense, FightProp::NonextraDefense],
    ),
    ("Actor_DefenceExtraDelta", &[FightProp::Defense]),
    ("Actor_AttackRatio", &[FightProp::AttackPercent]),
    (
        "Actor_AttackDelta",
        &[FightProp::Attack, FightProp::NonextraAttack],
    ),
    ("Actor_AttackExtraDelta", &[FightProp::Attack]),
    (
        "Actor_CriticalDelta",
        &[FightProp::Critical, FightProp::NonextraCritical],
    ),
    ("Actor_CriticalExtraDelta", &[FightProp::Critical]),
    (
        "Actor_AntiCriticalDelta",
        &[FightProp::AntiCritical, FightProp::NonextraAntiCritical],
    ),
    ("Actor_AntiCriticalExtraDelta", &[FightProp::AntiCritical]),
    (
        "Actor_CriticalHurtDelta",
        &[FightProp::CriticalHurt, FightProp::NonextraCriticalHurt],
    ),
    ("Actor_CriticalHurtExtraDelta", &[FightProp::CriticalHurt]),
    ("Actor_HitHeadDmgRatio", &[FightProp::HitHeadAddHurt]),
    (
        "Actor_ChargeEfficiencyDelta",
        &[
            FightProp::ChargeEfficiency,
            FightProp::NonextraChargeEfficiency,
        ],
    ),
    (
        "Actor_ChargeEfficiencyExtraDelta",
        &[FightProp::ChargeEfficiency],
    ),
    ("Actor_AddHurtDelta", &[FightProp::AddHurt]),
    ("Actor_SubHurtDelta", &[FightProp::SubHurt]),
    ("Actor_HealAddDelta", &[FightProp::HealAdd]),
    ("Actor_HealedAddDelta", &[FightProp::HealedAdd]),
    ("Actor_EffectHitDelta", &[FightProp::EffectHit]),
    ("Actor_EffectResistDelta", &[FightProp::EffectResist]),
    ("Actor_FreezeResistDelta", &[FightProp::FreezeResist]),
    ("Actor_DizzyResistDelta", &[FightProp::DizzyResist]),
    ("Actor_FreezeShortenDelta", &[FightProp::FreezeShorten]),
    ("Actor_DizzyShortenDelta", &[FightProp::DizzyShorten]),
    (
        "Actor_FireAddHurtDelta",
        &[FightProp::FireAddHurt, FightProp::NonextraFireAddHurt],
    ),
    ("Actor_FireAddHurtExtraDelta", &[FightProp::FireAddHurt]),
    (
        "Actor_ElecAddHurtDelta",
        &[FightProp::ElecAddHurt, FightProp::NonextraElecAddHurt],
    ),
    ("Actor_ElecAddHurtExtraDelta", &[FightProp::ElecAddHurt]),
    (
        "Actor_WaterAddHurtDelta",
        &[FightProp::WaterAddHurt, FightProp::NonextraWaterAddHurt],
    ),
    ("Actor_WaterAddHurtExtraDelta", &[FightProp::WaterAddHurt]),
    (
        "Actor_GrassAddHurtDelta",
        &[FightProp::GrassAddHurt, FightProp::NonextraGrassAddHurt],
    ),
    ("Actor_GrassAddHurtExtraDelta", &[FightProp::GrassAddHurt]),
    (
        "Actor_WindAddHurtDelta",
        &[FightProp::WindAddHurt, FightProp::NonextraWindAddHurt],
    ),
    ("Actor_WindAddHurtExtraDelta", &[FightProp::WindAddHurt]),
    (
        "Actor_IceAddHurtDelta",
        &[FightProp::IceAddHurt, FightProp::NonextraIceAddHurt],
    ),
    ("Actor_IceAddHurtExtraDelta", &[FightProp::IceAddHurt]),
    (
        "Actor_RockAddHurtDelta",
        &[FightProp::RockAddHurt, FightProp::NonextraRockAddHurt],
    ),
    ("Actor_RockAddHurtExtraDelta", &[FightProp::RockAddHurt]),
    (
        "Actor_FireSubHurtDelta",
        &[FightProp::FireSubHurt, FightProp::NonextraFireSubHurt],
    ),
    ("Actor_FireSubHurtExtraDelta", &[FightProp::FireSubHurt]),
    (
        "Actor_PhysicalAddHurtDelta",
        &[
            FightProp::PhysicalAddHurt,
            FightProp::NonextraPhysicalAddHurt,
        ],
    ),
    (
        "Actor_PhysicalAddHurtExtraDelta",
        &[FightProp::PhysicalAddHurt],
    ),
    (
        "Actor_PhysicalSubHurtDelta",
        &[
            FightProp::PhysicalSubHurt,
            FightProp::NonextraPhysicalSubHurt,
        ],
    ),
    (
        "Actor_PhysicalSubHurtExtraDelta",
        &[FightProp::PhysicalSubHurt],
    ),
    (
        "Actor_ElecSubHurtDelta",
        &[FightProp::ElecSubHurt, FightProp::NonextraElecSubHurt],
    ),
    ("Actor_ElecSubHurtExtraDelta", &[FightProp::ElecSubHurt]),
    (
        "Actor_WaterSubHurtDelta",
        &[FightProp::WaterSubHurt, FightProp::NonextraWaterSubHurt],
    ),
    ("Actor_WaterSubHurtExtraDelta", &[FightProp::WaterSubHurt]),
    (
        "Actor_GrassSubHurtDelta",
        &[FightProp::GrassSubHurt, FightProp::NonextraGrassSubHurt],
    ),
    ("Actor_GrassSubHurtExtraDelta", &[FightProp::GrassSubHurt]),
    (
        "Actor_WindSubHurtDelta",
        &[FightProp::WindSubHurt, FightProp::NonextraWindSubHurt],
    ),
    ("Actor_WindSubHurtExtraDelta", &[FightProp::WindSubHurt]),
    (
        "Actor_IceSubHurtDelta",
        &[FightProp::IceSubHurt, FightProp::NonextraIceSubHurt],
    ),
    ("Actor_IceSubHurtExtraDelta", &[FightProp::IceSubHurt]),
    (
        "Actor_RockSubHurtDelta",
        &[FightProp::RockSubHurt, FightProp::NonextraRockSubHurt],
    ),
    ("Actor_RockSubHurtExtraDelta", &[FightProp::RockSubHurt]),
    ("Actor_DefenseIgnoreRatio", &[FightProp::DefenceIgnoreRatio]),
    ("Actor_DefenseIgnoreDelta", &[FightProp::DefenceIgnoreDelta]),
    (
        "Actor_ElemMasteryDelta",
        &[FightProp::ElementMastery, FightProp::NonextraElementMastery],
    ),
    ("Actor_ElemMasteryExtraDelta", &[FightProp::ElementMastery]),
    (
        "Actor_SkillCDMinusRatio",
        &[
            FightProp::SkillCdMinusRatio,
            FightProp::NonextraSkillCdMinusRatio,
        ],
    ),
    (
        "Actor_SkillCDMinusExtraRatio",
        &[FightProp::SkillCdMinusRatio],
    ),
    (
        "Actor_ShieldCostMinusRatio",
        &[
            FightProp::ShieldCostMinusRatio,
            FightProp::NonextraShieldCostMinusRatio,
        ],
    ),
    (
        "Actor_ShieldCostMinusExtraRatio",
        &[FightProp::ShieldCostMinusRatio],
    ),
];

/// Official `defineAbilityClampFightProp`: the whole ability value stays in this prop's row.
const CLAMPED: &[(FightProp, &str)] = &[
    (FightProp::Critical, "Actor_CriticalDelta"),
    (FightProp::AntiCritical, "Actor_AntiCriticalDelta"),
    (FightProp::CriticalHurt, "Actor_CriticalHurtDelta"),
    (FightProp::ChargeEfficiency, "Actor_ChargeEfficiencyDelta"),
    (FightProp::FireAddHurt, "Actor_FireAddHurtDelta"),
    (FightProp::ElecAddHurt, "Actor_ElecAddHurtDelta"),
    (FightProp::WaterAddHurt, "Actor_WaterAddHurtDelta"),
    (FightProp::GrassAddHurt, "Actor_GrassAddHurtDelta"),
    (FightProp::WindAddHurt, "Actor_WindAddHurtDelta"),
    (FightProp::IceAddHurt, "Actor_IceAddHurtDelta"),
    (FightProp::RockAddHurt, "Actor_RockAddHurtDelta"),
    (FightProp::FireSubHurt, "Actor_FireSubHurtDelta"),
    (FightProp::PhysicalAddHurt, "Actor_PhysicalAddHurtDelta"),
    (FightProp::PhysicalSubHurt, "Actor_PhysicalSubHurtDelta"),
    (FightProp::ElecSubHurt, "Actor_ElecSubHurtDelta"),
    (FightProp::WaterSubHurt, "Actor_WaterSubHurtDelta"),
    (FightProp::GrassSubHurt, "Actor_GrassSubHurtDelta"),
    (FightProp::WindSubHurt, "Actor_WindSubHurtDelta"),
    (FightProp::IceSubHurt, "Actor_IceSubHurtDelta"),
    (FightProp::RockSubHurt, "Actor_RockSubHurtDelta"),
    (FightProp::SkillCdMinusRatio, "Actor_SkillCDMinusRatio"),
    (
        FightProp::ShieldCostMinusRatio,
        "Actor_ShieldCostMinusRatio",
    ),
];

/// A `Sum` pile with default 0 that official reads for fall damage, not a fight prop.
const FALLING_DAMAGE_RATIO: &str = "Actor_FallingDamageRatio";

/// Official `addProperties` refills a non-avatar whose max HP one of these moves.
const MAX_HP_PROPS: [&str; 2] = ["Actor_MaxHPRatio", "Actor_MaxHPDelta"];

/// Official `PileValue` with stack method `Sum` and its default 0.
#[derive(Clone, Debug, Default, PartialEq)]
struct Pile {
    entries: BTreeMap<ModifierKey, ModifierProperty>,
    /// Official `setLimit` from the last limited add, kept after that entry goes.
    limit: Option<(f32, f32)>,
}

impl Pile {
    /// Official `updateValue`: unlimited entries summed, plus the limited sum in the limit.
    fn value(&self) -> f32 {
        let (min, max) = self.limit.unwrap_or_default();
        let sum = |limited: bool| -> f32 {
            self.entries
                .values()
                .filter(|entry| entry.limited == limited)
                .map(|entry| entry.value)
                .sum()
        };
        let limited = sum(true);
        let clamped = if min <= limited {
            limited.min(max)
        } else {
            min
        };

        sum(false) + clamped
    }
}

/// One entity's piles by ability prop, official `AbilityComp::property_map_`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub(crate) struct PropPiles(BTreeMap<&'static str, Pile>);

impl PropPiles {
    /// Official `addProperty`: a limited entry without a row counts as unlimited.
    fn add(&mut self, key: ModifierKey, property: &ModifierProperty, rows: &AbilityProps) {
        let pile = self.0.entry(property.prop).or_default();
        let row = rows.get(property.prop).filter(|_| property.limited);
        if let Some(row) = row {
            pile.limit = Some((row.overall_min.min(row.overall_max), row.overall_max));
        }
        let limited = row.is_some();

        pile.entries.insert(
            key,
            ModifierProperty {
                limited,
                ..*property
            },
        );
    }

    fn remove(&mut self, key: ModifierKey) {
        for pile in self.0.values_mut() {
            pile.entries.remove(&key);
        }
    }
}

/// The properties of `config` that move fight props, fall or hit damage, each through `eval`.
pub(crate) fn evaluate(
    config: &ConfigModifier,
    mut eval: impl FnMut(&str, &DynamicFloat) -> f32,
) -> Vec<ModifierProperty> {
    config
        .properties
        .iter()
        .filter_map(|(name, value)| {
            let prop = FIGHT_PROPS
                .iter()
                .map(|(prop, _)| *prop)
                .chain([FALLING_DAMAGE_RATIO])
                .chain(DAMAGE_PROPS)
                .find(|prop| prop == name)?;

            Some(ModifierProperty {
                prop,
                value: eval(name, value),
                limited: config.is_limited_properties,
            })
        })
        .collect()
}

/// Official `addProperties`: the piles, the ability source, and a max HP refill on a non-avatar.
pub(crate) fn add_properties(
    world: &mut World,
    entity: Entity,
    key: ModifierKey,
    properties: &[ModifierProperty],
) {
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.ability().props;
    let mut piles = world.get::<PropPiles>(entity).cloned().unwrap_or_default();
    for property in properties {
        piles.add(key, property, rows);
    }
    write_source(world, entity, piles, rows);

    let refill = properties.iter().any(|it| MAX_HP_PROPS.contains(&it.prop));
    if refill && !world.entity(entity).contains::<Avatar>() {
        set_hp_ratio(world, entity, 1.0);
    }
}

/// Official `delProperties`; the limit a limited entry set stays.
pub(crate) fn remove_properties(world: &mut World, entity: Entity, key: ModifierKey) {
    let Some(mut piles) = world.get::<PropPiles>(entity).cloned() else {
        return;
    };
    piles.remove(key);
    let data = world.resource::<GameData>().0.clone();

    write_source(world, entity, piles, &data.ability().props);
}

fn write_source(world: &mut World, entity: Entity, piles: PropPiles, rows: &AbilityProps) {
    let map = ability_source(&piles, rows);
    let falling = piles.0.get(FALLING_DAMAGE_RATIO).map(Pile::value);
    let damage: BTreeMap<_, _> = DAMAGE_PROPS
        .into_iter()
        .filter_map(|prop| Some((prop, piles.0.get(prop)?.value())))
        .collect();
    let mut held = world.entity_mut(entity);
    if let Some(ratio) = falling {
        held.insert(FallingDamageRatio(ratio));
    }
    if !damage.is_empty() {
        held.insert(DamageProps(damage));
    }
    held.insert(piles);
    if let Some(mut sources) = held.get_mut::<PropSources>() {
        PropSources::set(&mut sources, PropSource::Ability, map);
    }
}

/// Every pile into its fight props, then official `AbilityClampFightPropValue`; zeros left out.
fn ability_source(piles: &PropPiles, rows: &AbilityProps) -> PropMap {
    let mut props: Vec<(FightProp, f32)> = Vec::new();
    for (name, pile) in &piles.0 {
        let value = pile.value();
        let Some((_, targets)) = FIGHT_PROPS.iter().find(|(prop, _)| prop == name) else {
            continue;
        };
        for target in *targets {
            match props.iter_mut().find(|(prop, _)| prop == target) {
                Some((_, sum)) => *sum += value,
                None => props.push((*target, value)),
            }
        }
    }
    for (prop, value) in &mut props {
        let clamp = CLAMPED.iter().find(|(clamped, _)| clamped == prop);
        if let Some(row) = clamp.and_then(|(_, name)| rows.get(name)) {
            *value = value.clamp(row.overall_min.min(row.overall_max), row.overall_max);
        }
    }
    props.retain(|(_, value)| *value != 0.0);
    props.sort_by_key(|(prop, _)| prop.code());

    PropMap(props)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::AbilityPropRow;
    use open_shen_world_combat::{DamageProps, FallingDamageRatio, FightProps, Layer};

    use super::*;
    use crate::exec::testing::Stage;
    use crate::ids::{InstancedAbilityId, InstancedModifierId};
    use crate::modifier::{AppliedModifier, ModifierScope, apply_modifier, remove_modifier};
    use crate::testing;

    fn key(id: u32) -> ModifierKey {
        (ModifierScope::Ability, InstancedModifierId(id))
    }

    fn property(prop: &'static str, value: f32, limited: bool) -> ModifierProperty {
        ModifierProperty {
            prop,
            value,
            limited,
        }
    }

    fn rows(rows: &[(&str, f32, f32)]) -> AbilityProps {
        let rows = rows
            .iter()
            .map(|(name, min, max)| AbilityPropRow {
                prop_name: (*name).to_owned(),
                overall_min: *min,
                overall_max: *max,
            })
            .collect();
        AbilityProps::from_rows("props", rows).unwrap()
    }

    fn piles(held: &[(u32, ModifierProperty)], rows: &AbilityProps) -> PropPiles {
        let mut piles = PropPiles::default();
        for (id, property) in held {
            piles.add(key(*id), property, rows);
        }
        piles
    }

    fn source(world: &World, entity: Entity) -> Vec<(FightProp, f32)> {
        world
            .get::<PropSources>(entity)
            .and_then(|sources| sources.get(PropSource::Ability))
            .map(|map| map.0.clone())
            .unwrap_or_default()
    }

    fn buff(owner: Entity, id: u32, properties: Vec<ModifierProperty>) -> AppliedModifier {
        AppliedModifier {
            ability_properties: properties,
            ..testing::modifier(owner, InstancedAbilityId(1), id)
        }
    }

    #[test]
    fn modifier_properties_sum_into_the_ability_source() {
        let mut stage = Stage::new(&[(FightProp::BaseAttack, 100.0)]);
        let avatar = stage.avatar;
        let world = &mut stage.harness.world;

        let ratio = vec![property("Actor_AttackRatio", 0.2, false)];
        apply_modifier(world, avatar, buff(avatar, 1, ratio)).unwrap();
        let both = vec![
            property("Actor_AttackRatio", 0.3, false),
            property("Actor_AttackDelta", 10.0, false),
        ];
        apply_modifier(world, avatar, buff(avatar, 2, both)).unwrap();

        assert_eq!(
            source(world, avatar),
            [
                (FightProp::Attack, 10.0),
                (FightProp::AttackPercent, 0.5),
                (FightProp::NonextraAttack, 10.0),
            ]
        );
        stage.harness.settle();
        let props = stage.harness.world.get::<FightProps>(avatar).unwrap();
        assert_eq!(props.get(FightProp::CurAttack, Layer::WithAbility), 160.0);
    }

    #[test]
    fn limited_properties_are_clamped_by_the_ability_prop_row() {
        let rows = rows(&[("Actor_AttackRatio", -0.9, 9.0)]);
        let piles = piles(
            &[
                (1, property("Actor_AttackRatio", 6.0, true)),
                (2, property("Actor_AttackRatio", 6.0, true)),
                (3, property("Actor_AttackRatio", 1.0, false)),
                (4, property("Actor_HealAddDelta", 5.0, true)),
            ],
            &rows,
        );

        assert_eq!(
            ability_source(&piles, &rows).0,
            [(FightProp::AttackPercent, 10.0), (FightProp::HealAdd, 5.0)]
        );
    }

    #[test]
    fn a_clamp_prop_clamps_the_whole_fight_prop_ability_value() {
        let rows = rows(&[("Actor_CriticalDelta", -3.0, 3.0)]);
        let piles = piles(
            &[
                (1, property("Actor_CriticalDelta", 2.0, false)),
                (2, property("Actor_CriticalExtraDelta", 2.0, false)),
            ],
            &rows,
        );

        assert_eq!(
            ability_source(&piles, &rows).0,
            [
                (FightProp::Critical, 3.0),
                (FightProp::NonextraCritical, 2.0)
            ]
        );
    }

    #[test]
    fn unmapped_ability_props_do_not_touch_fight_props() {
        let constant = DynamicFloat::Const;
        let config = ConfigModifier {
            name: "Buff".to_owned(),
            state: None,
            hp_threshold_ratio: Some(constant(0.3)),
            duration: None,
            properties: vec![
                ("Actor_AttackRatio".to_owned(), constant(0.2)),
                ("Actor_BaseAttackDelta".to_owned(), constant(5.0)),
                ("Actor_EndureDelta".to_owned(), constant(1.0)),
                ("Actor_HpThresholdRatio".to_owned(), constant(0.3)),
            ],
            is_limited_properties: true,
            element: None,
        };

        let evaluated = evaluate(&config, |_, value| match value {
            DynamicFloat::Const(value) => *value,
            _ => 0.0,
        });

        assert_eq!(evaluated, [property("Actor_AttackRatio", 0.2, true)]);
    }

    #[test]
    fn a_falling_damage_ratio_property_lands_on_its_entity() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 1000.0)]);
        let avatar = stage.avatar;
        let world = &mut stage.harness.world;
        let config = ConfigModifier {
            name: "Immune".to_owned(),
            state: None,
            hp_threshold_ratio: None,
            duration: None,
            properties: vec![(
                "Actor_FallingDamageRatio".to_owned(),
                DynamicFloat::Const(-0.5),
            )],
            is_limited_properties: false,
            element: None,
        };
        let evaluated = evaluate(&config, |_, _| -0.5);
        assert_eq!(
            evaluated,
            [property("Actor_FallingDamageRatio", -0.5, false)]
        );

        apply_modifier(world, avatar, buff(avatar, 1, evaluated.clone())).unwrap();
        apply_modifier(world, avatar, buff(avatar, 2, evaluated)).unwrap();
        let ratio = |world: &World| world.get::<FallingDamageRatio>(avatar).copied();
        assert_eq!(ratio(world), Some(FallingDamageRatio(-1.0)));
        assert_eq!(source(world, avatar), []);

        remove_modifier(world, avatar, key(1)).unwrap();
        assert_eq!(ratio(world), Some(FallingDamageRatio(-0.5)));
    }

    #[test]
    fn mute_and_rock_ratio_properties_land_in_damage_props() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 1000.0)]);
        let avatar = stage.avatar;
        let world = &mut stage.harness.world;
        let config = ConfigModifier {
            name: "Mute".to_owned(),
            state: None,
            hp_threshold_ratio: None,
            duration: None,
            properties: vec![
                (
                    "Actor_WindMuteHurtDelta".to_owned(),
                    DynamicFloat::Const(1.0),
                ),
                (
                    "Actor_ElemDefenseByRockRatio".to_owned(),
                    DynamicFloat::Const(0.2),
                ),
            ],
            is_limited_properties: false,
            element: None,
        };
        let evaluated = evaluate(&config, |_, value| match value {
            DynamicFloat::Const(value) => *value,
            _ => 0.0,
        });

        apply_modifier(world, avatar, buff(avatar, 1, evaluated)).unwrap();
        let props = world.get::<DamageProps>(avatar).unwrap();
        assert_eq!(props.get("Actor_WindMuteHurtDelta"), 1.0);
        assert_eq!(props.get("Actor_ElemDefenseByRockRatio"), 0.2);
        assert_eq!(source(world, avatar), []);

        remove_modifier(world, avatar, key(1)).unwrap();
        let props = world.get::<DamageProps>(avatar).unwrap();
        assert_eq!(props.get("Actor_WindMuteHurtDelta"), 0.0);
    }

    #[test]
    fn removing_a_modifier_takes_its_properties_back() {
        let mut stage = Stage::new(&[(FightProp::BaseAttack, 100.0)]);
        let avatar = stage.avatar;
        let world = &mut stage.harness.world;

        let ratio = vec![property("Actor_AttackRatio", 0.2, false)];
        apply_modifier(world, avatar, buff(avatar, 1, ratio)).unwrap();
        remove_modifier(world, avatar, key(1)).unwrap();

        assert_eq!(source(world, avatar), []);
    }

    #[test]
    fn a_max_hp_property_refills_a_monster_but_not_an_avatar() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 1000.0)]);
        let (avatar, monster) = (stage.avatar, stage.monster);
        for entity in [avatar, monster] {
            set_hp_ratio(&mut stage.harness.world, entity, 0.5);
        }

        for (id, entity) in [(1, avatar), (2, monster)] {
            let hp = vec![property("Actor_MaxHPRatio", 1.0, false)];
            apply_modifier(&mut stage.harness.world, entity, buff(entity, id, hp)).unwrap();
        }
        stage.harness.settle();

        assert_eq!(stage.hp(avatar), 1000.0);
        assert_eq!(stage.hp(monster), 2000.0);
    }
}
