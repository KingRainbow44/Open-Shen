//! The avatar's `PropSources::Base` and the fight prop totals `AvatarInfo` carries.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::{AvatarTables, avatar_base_props};
use open_shen_types::{AvatarId, FightProp};
use tracing::warn;

use super::AvatarCore;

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
    let Some(props) = base_props(data.avatar(), avatar_id, core.level, core.promote_level) else {
        warn!(
            "avatar {} has no base props at level {} promote {}",
            avatar_id.0, core.level, core.promote_level
        );
        return;
    };
    let mut entity = world.entity_mut(avatar);
    let mut sources = entity.entry::<PropSources>().or_default().into_mut();
    PropSources::set(&mut sources, PropSource::Base, props);
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        AddProp, AvatarCurveRow, AvatarPromoteRow, AvatarRow, CurveInfo, MultiTable, PropGrowCurve,
        Table,
    };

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
}
