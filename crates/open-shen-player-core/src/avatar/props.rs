//! The avatar's `PropSources::Base` and `Equip`, and the fight prop totals `AvatarInfo` carries.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::{AvatarTables, avatar_base_props, weapon_base_props};
use open_shen_types::{AvatarId, ElementType, FightProp, SkillDepotId};
use tracing::warn;

use super::{AvatarCore, AvatarDepots};
use crate::item::Weapon;

/// Official `getLevelProp` turns a 0 into 1; `AvatarRow` does not read `chargeEfficiency`.
const CHARGE_EFFICIENCY: f32 = 1.0;
/// `avatar_base_props` already adds the promote row's values for these.
const BASES: [FightProp; 3] = [
    FightProp::BaseHp,
    FightProp::BaseAttack,
    FightProp::BaseDefense,
];

/// Official `getLevelProp` plus `getPromoteProp`: curved bases, crit, recharge, promote adds.
pub fn base_props(
    tables: &AvatarTables,
    avatar_id: AvatarId,
    level: u32,
    promote_level: u32,
) -> Option<PropMap> {
    let row = tables.avatars.get(avatar_id)?;
    let base = avatar_base_props(tables, avatar_id, level, promote_level)?;
    let mut props = vec![
        (FightProp::BaseHp, base.hp),
        (FightProp::BaseAttack, base.attack),
        (FightProp::BaseDefense, base.defense),
        (FightProp::Critical, row.critical),
        (FightProp::CriticalHurt, row.critical_hurt),
        (FightProp::ChargeEfficiency, CHARGE_EFFICIENCY),
    ];
    let promote = tables
        .promotes
        .get(row.avatar_promote_id)
        .iter()
        .find(|promote| promote.promote_level == promote_level)?;
    for add in &promote.add_props {
        if BASES.contains(&add.prop_type) || add.value == 0.0 {
            continue;
        }
        match props.iter_mut().find(|(prop, _)| *prop == add.prop_type) {
            Some((_, value)) => *value += add.value,
            None => props.push((add.prop_type, add.value)),
        }
    }
    Some(PropMap(props))
}

/// Official `getMaxElemEnergy`: the energy skill's `costElemVal` under its element's max prop.
pub fn max_energy(tables: &AvatarTables, depot: SkillDepotId) -> Option<(FightProp, f32)> {
    let energy_skill = tables.skill_depots.get(depot)?.energy_skill;
    let skill = tables.skills.get(energy_skill)?;
    Some((max_energy_prop(skill.cost_elem_type)?, skill.cost_elem_val))
}

fn max_energy_prop(element: ElementType) -> Option<FightProp> {
    match element {
        ElementType::Fire => Some(FightProp::MaxFireEnergy),
        ElementType::Electric => Some(FightProp::MaxElecEnergy),
        ElementType::Water => Some(FightProp::MaxWaterEnergy),
        ElementType::Grass => Some(FightProp::MaxGrassEnergy),
        ElementType::Wind => Some(FightProp::MaxWindEnergy),
        ElementType::Ice => Some(FightProp::MaxIceEnergy),
        ElementType::Rock => Some(FightProp::MaxRockEnergy),
        _ => None,
    }
}

/// Every source summed, then the official totals, with HP full.
pub fn fight_prop_map(sources: &PropSources) -> BTreeMap<u32, f32> {
    let mut map = BTreeMap::new();
    for (_, props) in sources.iter() {
        for (prop, value) in &props.0 {
            *map.entry(prop.code()).or_insert(0.0) += value;
        }
    }
    let get = |prop: FightProp| map.get(&prop.code()).copied().unwrap_or(0.0);
    let percent = |prop: FightProp| (1.0 + get(prop)).max(0.0);
    let max_hp = (get(FightProp::BaseHp) * percent(FightProp::HpPercent) + get(FightProp::Hp))
        * percent(FightProp::HpMpPercent);
    let attack = (get(FightProp::BaseAttack) * percent(FightProp::AttackPercent)
        + get(FightProp::Attack))
        * percent(FightProp::AttackMpPercent);
    let defense =
        get(FightProp::BaseDefense) * percent(FightProp::DefensePercent) + get(FightProp::Defense);
    map.insert(FightProp::MaxHp.code(), max_hp);
    map.insert(FightProp::CurHp.code(), max_hp);
    map.insert(FightProp::CurAttack.code(), attack);
    map.insert(FightProp::CurDefense.code(), defense);
    map
}

/// `PropSources` is not saved, so this also runs on `Spawned`.
pub(crate) fn rebuild_base(world: &mut World, avatar: Entity) {
    let (Some(avatar_id), Some(core)) = (
        world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id),
        world.get::<AvatarCore>(avatar).copied(),
    ) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(mut props) = base_props(data.avatar(), avatar_id, core.level, core.promote_level)
    else {
        warn!(
            "avatar {} has no base props at level {} promote {}",
            avatar_id.0, core.level, core.promote_level
        );
        return;
    };
    let depot = world
        .get::<AvatarDepots>(avatar)
        .map(|depots| depots.current);
    if let Some(energy) = depot.and_then(|depot| max_energy(data.avatar(), depot)) {
        props.0.push(energy);
    }
    let mut entity = world.entity_mut(avatar);
    let mut sources = entity.entry::<PropSources>().or_default().into_mut();
    PropSources::set(&mut sources, PropSource::Base, props);
}

/// The worn weapon's curved base and sub stat; refinement affix props are not added yet.
pub(crate) fn rebuild_equip(world: &mut World, avatar: Entity) {
    let weapon = world
        .get::<Equipment>(avatar)
        .and_then(|equipment| equipment.weapon)
        .and_then(|weapon| world.get::<Weapon>(weapon))
        .copied();
    let data = world.resource::<GameData>().0.clone();
    let props = weapon
        .and_then(|weapon| {
            weapon_base_props(
                data.weapon(),
                weapon.item_id,
                weapon.level,
                weapon.promote_level,
            )
        })
        .unwrap_or_default();
    let mut entity = world.entity_mut(avatar);
    let mut sources = entity.entry::<PropSources>().or_default().into_mut();
    PropSources::set(&mut sources, PropSource::Equip, PropMap(props));
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        AddProp, AvatarCurveRow, AvatarPromoteRow, AvatarRow, AvatarSkillDepotRow, AvatarSkillRow,
        CurveInfo, MultiTable, PropGrowCurve, Table,
    };
    use open_shen_types::SkillId;

    use super::*;

    fn value(props: &PropMap, prop: FightProp) -> f32 {
        props
            .0
            .iter()
            .find(|(found, _)| *found == prop)
            .map_or(0.0, |(_, value)| *value)
    }

    /// Kamisato Ayaka's 7.2 rows, cut to the fields the formula reads.
    fn ayaka() -> AvatarTables {
        let grow = |prop_type, grow_curve: &str| PropGrowCurve {
            prop_type,
            grow_curve: grow_curve.to_owned(),
        };
        let avatar = AvatarRow {
            id: AvatarId(10_000_002),
            hp_base: 1000.986,
            attack_base: 26.6266,
            defense_base: 61.0266,
            critical: 0.05,
            critical_hurt: 0.5,
            prop_grow_curves: vec![
                grow(FightProp::BaseHp, "GROW_CURVE_HP_S5"),
                grow(FightProp::BaseAttack, "GROW_CURVE_ATTACK_S5"),
                grow(FightProp::BaseDefense, "GROW_CURVE_HP_S5"),
            ],
            avatar_promote_id: 2,
            ..AvatarRow::default()
        };
        let add = |prop_type, value| AddProp { prop_type, value };
        let promote = AvatarPromoteRow {
            avatar_promote_id: 2,
            promote_level: 6,
            add_props: vec![
                add(FightProp::BaseHp, 4110.59),
                add(FightProp::BaseDefense, 250.614),
                add(FightProp::BaseAttack, 109.33523),
                add(FightProp::CriticalHurt, 0.384),
            ],
            ..AvatarPromoteRow::default()
        };
        let curve = |grow_curve: &str| CurveInfo {
            grow_curve: grow_curve.to_owned(),
            value: 8.739,
        };
        let level_90 = AvatarCurveRow {
            level: 90,
            curve_infos: vec![curve("GROW_CURVE_HP_S5"), curve("GROW_CURVE_ATTACK_S5")],
        };
        AvatarTables {
            avatars: Table::from_rows("avatars", vec![avatar]).unwrap(),
            curves: Table::from_rows("curves", vec![level_90]).unwrap(),
            promotes: MultiTable::from_rows("promotes", vec![promote]),
            ..AvatarTables::default()
        }
    }

    #[test]
    fn ayaka_level_90_promote_6_base_hp_is_12858() {
        let props = base_props(&ayaka(), AvatarId(10_000_002), 90, 6).unwrap();
        assert!((value(&props, FightProp::BaseHp) - 12_858.2).abs() < 0.01);
        assert!((value(&props, FightProp::CriticalHurt) - 0.884).abs() < 1e-6);
        assert_eq!(value(&props, FightProp::Critical), 0.05);
        assert_eq!(value(&props, FightProp::ChargeEfficiency), 1.0);
        assert_eq!(base_props(&ayaka(), AvatarId(10_000_002), 90, 5), None);
    }

    #[test]
    fn totals_apply_the_percent_and_flat_props_with_hp_full() {
        let mut world = World::new();
        let avatar = world.spawn(PropSources::default()).id();
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = vec![
            (FightProp::BaseHp, 1000.0),
            (FightProp::BaseAttack, 100.0),
            (FightProp::BaseDefense, 50.0),
        ];
        PropSources::set(&mut sources, PropSource::Base, PropMap(base));
        let equip = vec![
            (FightProp::HpPercent, 0.5),
            (FightProp::Hp, 100.0),
            (FightProp::AttackPercent, 0.25),
            (FightProp::Defense, 10.0),
        ];
        PropSources::set(&mut sources, PropSource::Equip, PropMap(equip));

        let map = fight_prop_map(world.get::<PropSources>(avatar).unwrap());
        assert_eq!(map[&FightProp::MaxHp.code()], 1600.0);
        assert_eq!(map[&FightProp::CurHp.code()], 1600.0);
        assert_eq!(map[&FightProp::CurAttack.code()], 125.0);
        assert_eq!(map[&FightProp::CurDefense.code()], 60.0);
        assert_eq!(map[&FightProp::BaseHp.code()], 1000.0);
        assert_eq!(map[&FightProp::HpPercent.code()], 0.5);
    }

    #[test]
    fn max_energy_is_the_energy_skill_cost_under_its_element() {
        let ayaka = AvatarSkillDepotRow {
            id: SkillDepotId(201),
            energy_skill: SkillId(10019),
            ..AvatarSkillDepotRow::default()
        };
        let traveler = AvatarSkillDepotRow {
            id: SkillDepotId(501),
            ..AvatarSkillDepotRow::default()
        };
        let burst = AvatarSkillRow {
            id: SkillId(10019),
            cost_elem_type: ElementType::Ice,
            cost_elem_val: 80.0,
            ..AvatarSkillRow::default()
        };
        let tables = AvatarTables {
            skill_depots: Table::from_rows("depots", vec![ayaka, traveler]).unwrap(),
            skills: Table::from_rows("skills", vec![burst]).unwrap(),
            ..AvatarTables::default()
        };
        let energy = max_energy(&tables, SkillDepotId(201));
        assert_eq!(energy, Some((FightProp::MaxIceEnergy, 80.0)));
        assert_eq!(max_energy(&tables, SkillDepotId(501)), None);
    }
}
