use open_shen_types::{AvatarId, FightProp, ItemId, MonsterId};

use crate::area::{AvatarTables, MonsterTables, WeaponTables};
use crate::excel::avatar::AddProp;

/// Base values before equipment, talents and buffs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseProps {
    pub hp: f32,
    pub attack: f32,
    pub defense: f32,
}

/// `base * curve(level)` per prop plus the promote row's `addProps`; `None` when a row is missing.
pub fn avatar_base_props(
    t: &AvatarTables,
    avatar: AvatarId,
    level: u32,
    promote_level: u32,
) -> Option<BaseProps> {
    let row = t.avatars.get(avatar)?;
    let curve = t.curves.get(level)?;
    let promote = t
        .promotes
        .get(row.avatar_promote_id)
        .iter()
        .find(|promote| promote.promote_level == promote_level)?;
    let prop = |prop_type: FightProp, base: f32| {
        let grow = row
            .prop_grow_curves
            .iter()
            .find(|grow| grow.prop_type == prop_type)?;
        Some(base * curve.value(&grow.grow_curve)? + added(&promote.add_props, prop_type))
    };
    Some(BaseProps {
        hp: prop(FightProp::BaseHp, row.hp_base)?,
        attack: prop(FightProp::BaseAttack, row.attack_base)?,
        defense: prop(FightProp::BaseDefense, row.defense_base)?,
    })
}

/// Each `weaponProp` times its curve, plus the promote row's matching `addProps`.
pub fn weapon_base_props(
    t: &WeaponTables,
    weapon: ItemId,
    level: u32,
    promote_level: u32,
) -> Option<Vec<(FightProp, f32)>> {
    let row = t.weapons.get(weapon)?;
    let curve = t.curves.get(level)?;
    let promote = t
        .promotes
        .get(row.weapon_promote_id)
        .iter()
        .find(|promote| promote.promote_level == promote_level)?;
    let mut props = Vec::new();
    for prop in row.weapon_prop.iter().filter(|prop| named(prop.prop_type)) {
        props.push((
            prop.prop_type,
            prop.init_value * curve.value(&prop.grow_curve)?,
        ));
    }
    for add in promote.add_props.iter().filter(|add| named(add.prop_type)) {
        match props
            .iter_mut()
            .find(|(prop_type, _)| *prop_type == add.prop_type)
        {
            Some((_, value)) => *value += add.value,
            None if add.value != 0.0 => props.push((add.prop_type, add.value)),
            None => {}
        }
    }
    Some(props)
}

/// `base * curve(level)`, a base without a grow curve kept flat as official; `None` on a gap.
pub fn monster_base_props(t: &MonsterTables, monster: MonsterId, level: u32) -> Option<BaseProps> {
    let row = t.monsters.get(monster)?;
    let curve = t.curves.get(level);
    let prop = |prop_type: FightProp, base: f32| {
        let grow = row.prop_grow_curves.iter().find(|grow| {
            grow.prop_type == prop_type
                && !grow.grow_curve.is_empty()
                && grow.grow_curve != "GROW_CURVE_NONE"
        });
        match grow {
            Some(grow) => Some(base * curve?.value(&grow.grow_curve)?),
            None => Some(base),
        }
    };
    Some(BaseProps {
        hp: prop(FightProp::BaseHp, row.hp_base)?,
        attack: prop(FightProp::BaseAttack, row.attack_base)?,
        defense: prop(FightProp::BaseDefense, row.defense_base)?,
    })
}

/// `addProps` leaves out the value when it is zero.
fn added(props: &[AddProp], prop_type: FightProp) -> f32 {
    props
        .iter()
        .find(|prop| prop.prop_type == prop_type)
        .map_or(0.0, |prop| prop.value)
}

/// Weapon rows pad `weaponProp` with entries that carry only a curve.
fn named(prop_type: FightProp) -> bool {
    !matches!(prop_type, FightProp::None | FightProp::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excel::avatar::{
        AvatarCurveRow, AvatarPromoteRow, AvatarRow, CurveInfo, PropGrowCurve,
    };
    use crate::excel::weapon::{WeaponPromoteRow, WeaponProp, WeaponRow};
    use crate::table::{MultiTable, Table};

    fn add(prop_type: FightProp, value: f32) -> AddProp {
        AddProp { prop_type, value }
    }

    fn curve(level: u32, infos: &[(&str, f32)]) -> AvatarCurveRow {
        AvatarCurveRow {
            level,
            curve_infos: infos
                .iter()
                .map(|&(grow_curve, value)| CurveInfo {
                    grow_curve: grow_curve.to_owned(),
                    value,
                })
                .collect(),
        }
    }

    fn grow(prop_type: FightProp, grow_curve: &str) -> PropGrowCurve {
        PropGrowCurve {
            prop_type,
            grow_curve: grow_curve.to_owned(),
        }
    }

    /// Kamisato Ayaka's 7.2 rows, cut to the fields the formula reads.
    fn ayaka() -> AvatarTables {
        let avatar = AvatarRow {
            id: AvatarId(10000002),
            hp_base: 1000.986,
            attack_base: 26.6266,
            defense_base: 61.0266,
            prop_grow_curves: vec![
                grow(FightProp::BaseHp, "GROW_CURVE_HP_S5"),
                grow(FightProp::BaseAttack, "GROW_CURVE_ATTACK_S5"),
                grow(FightProp::BaseDefense, "GROW_CURVE_HP_S5"),
            ],
            avatar_promote_id: 2,
            ..AvatarRow::default()
        };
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
        let level_90 = curve(
            90,
            &[("GROW_CURVE_HP_S5", 8.739), ("GROW_CURVE_ATTACK_S5", 8.739)],
        );
        AvatarTables {
            avatars: Table::from_rows("avatars", vec![avatar]).unwrap(),
            curves: Table::from_rows("curves", vec![level_90]).unwrap(),
            promotes: MultiTable::from_rows("promotes", vec![promote]),
            ..AvatarTables::default()
        }
    }

    #[test]
    fn avatar_base_hp_at_level_90_promote_6_matches_the_7_2_value() {
        let props = avatar_base_props(&ayaka(), AvatarId(10000002), 90, 6).unwrap();

        assert!((props.hp - 12_858.2).abs() < 0.01, "{}", props.hp);
        assert!((props.attack - (26.6266 * 8.739 + 109.33523)).abs() < 0.01);
        assert!((props.defense - (61.0266 * 8.739 + 250.614)).abs() < 0.01);
    }

    #[test]
    fn avatar_base_props_return_none_for_an_unknown_avatar() {
        let tables = ayaka();

        assert_eq!(avatar_base_props(&tables, AvatarId(10000999), 90, 6), None);
        assert_eq!(avatar_base_props(&tables, AvatarId(10000002), 91, 6), None);
        assert_eq!(avatar_base_props(&tables, AvatarId(10000002), 90, 5), None);
    }

    /// Hilichurl 21010101's 7.2 bases and the level 90 monster curve.
    fn hilichurl() -> MonsterTables {
        let monster = crate::excel::monster::MonsterRow {
            id: MonsterId(21010101),
            hp_base: 13.584,
            attack_base: 22.608,
            defense_base: 500.0,
            prop_grow_curves: vec![
                grow(FightProp::BaseHp, "GROW_CURVE_HP"),
                grow(FightProp::BaseAttack, "GROW_CURVE_ATTACK"),
                grow(FightProp::BaseDefense, "GROW_CURVE_DEFENSE"),
            ],
            ..Default::default()
        };
        let level_90 = curve(
            90,
            &[
                ("GROW_CURVE_HP", 1792.851),
                ("GROW_CURVE_ATTACK", 151.52367),
                ("GROW_CURVE_DEFENSE", 1.0),
            ],
        );
        MonsterTables {
            monsters: Table::from_rows("monsters", vec![monster]).unwrap(),
            curves: Table::from_rows("curves", vec![level_90]).unwrap(),
            ..MonsterTables::default()
        }
    }

    #[test]
    fn monster_base_props_at_level_90_scale_each_base_by_its_curve() {
        let props = monster_base_props(&hilichurl(), MonsterId(21010101), 90).unwrap();

        assert!((props.hp - 13.584 * 1792.851).abs() < 0.01, "{}", props.hp);
        assert!((props.attack - 22.608 * 151.52367).abs() < 0.01);
        assert_eq!(props.defense, 500.0);
    }

    #[test]
    fn monster_base_props_return_none_for_an_unknown_monster_or_level() {
        let tables = hilichurl();

        assert_eq!(monster_base_props(&tables, MonsterId(1), 90), None);
        assert_eq!(monster_base_props(&tables, MonsterId(21010101), 91), None);
    }

    #[test]
    fn monster_base_props_keep_a_base_without_a_grow_curve_flat() {
        let dvalin = crate::excel::monster::MonsterRow {
            id: MonsterId(29010103),
            hp_base: 200.0,
            attack_base: 100.0,
            prop_grow_curves: vec![
                grow(FightProp::BaseHp, ""),
                grow(FightProp::BaseAttack, "GROW_CURVE_NONE"),
                PropGrowCurve::default(),
            ],
            ..Default::default()
        };
        let mut tables = hilichurl();
        tables.monsters = Table::from_rows("monsters", vec![dvalin]).unwrap();

        let flat = Some(BaseProps {
            hp: 200.0,
            attack: 100.0,
            defense: 0.0,
        });
        assert_eq!(monster_base_props(&tables, MonsterId(29010103), 90), flat);
        assert_eq!(monster_base_props(&tables, MonsterId(29010103), 10), flat);
    }

    #[test]
    fn weapon_base_props_scale_each_prop_and_add_the_promote_value() {
        let weapon = WeaponRow {
            id: ItemId(11501),
            weapon_promote_id: 11501,
            weapon_prop: vec![
                WeaponProp {
                    prop_type: FightProp::BaseAttack,
                    init_value: 40.0,
                    grow_curve: "GROW_CURVE_ATTACK_101".to_owned(),
                },
                WeaponProp {
                    prop_type: FightProp::Critical,
                    init_value: 0.05,
                    grow_curve: "GROW_CURVE_CRITICAL_101".to_owned(),
                },
                WeaponProp {
                    grow_curve: "GROW_CURVE_CRITICAL_101".to_owned(),
                    ..WeaponProp::default()
                },
            ],
            ..WeaponRow::default()
        };
        let promote = WeaponPromoteRow {
            weapon_promote_id: 11501,
            promote_level: 1,
            add_props: vec![
                add(FightProp::BaseAttack, 10.0),
                add(FightProp::CriticalHurt, 0.0),
                add(FightProp::ElementMastery, 20.0),
            ],
            ..WeaponPromoteRow::default()
        };
        let tables = WeaponTables {
            weapons: Table::from_rows("weapons", vec![weapon]).unwrap(),
            curves: Table::from_rows(
                "curves",
                vec![curve(
                    20,
                    &[
                        ("GROW_CURVE_ATTACK_101", 2.5),
                        ("GROW_CURVE_CRITICAL_101", 2.0),
                    ],
                )],
            )
            .unwrap(),
            promotes: MultiTable::from_rows("promotes", vec![promote]),
            ..WeaponTables::default()
        };

        let props = weapon_base_props(&tables, ItemId(11501), 20, 1).unwrap();

        assert_eq!(
            props,
            [
                (FightProp::BaseAttack, 110.0),
                (FightProp::Critical, 0.1),
                (FightProp::ElementMastery, 20.0),
            ]
        );
        assert_eq!(weapon_base_props(&tables, ItemId(11501), 21, 1), None);
    }
}
