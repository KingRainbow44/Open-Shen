//! Official `Avatar::calcAvatarCombatForce` and `calcCombatForceComparisonFactor`.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::ConstValues;
use open_shen_types::FightProp;

use super::{AvatarDepots, TalentId, skill};

pub(crate) const FORCE_PARAM: &str = "CONST_VALUE_AVATAR_COMBAT_FORCE_PARAM";

const ADD_HURT: [FightProp; 7] = [
    FightProp::FireAddHurt,
    FightProp::ElecAddHurt,
    FightProp::WaterAddHurt,
    FightProp::GrassAddHurt,
    FightProp::WindAddHurt,
    FightProp::RockAddHurt,
    FightProp::IceAddHurt,
];
const SUB_HURT: [FightProp; 7] = [
    FightProp::FireSubHurt,
    FightProp::ElecSubHurt,
    FightProp::WaterSubHurt,
    FightProp::GrassSubHurt,
    FightProp::WindSubHurt,
    FightProp::RockSubHurt,
    FightProp::IceSubHurt,
];

/// Official `talent_factor_map` by unlocked depot talents; past six it is 1.
const TALENT_FACTORS: [f32; 7] = [1.0, 1.15, 1.35, 1.35, 1.45, 1.45, 1.8];

/// `CONST_VALUE_AVATAR_COMBAT_FORCE_PARAM`'s ratios.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ForceParams {
    /// In prop code order, official's `std::map` order, so the float sum matches.
    pub props: [(FightProp, f32); 7],
    pub element_add_hurt: f32,
    pub element_sub_hurt: f32,
}

impl ForceParams {
    /// `value[0]`: max HP, ATK, DEF, crit, crit hurt, recharge, mastery, add hurt, sub hurt.
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let values: Vec<f32> = consts
            .get(FORCE_PARAM)?
            .first()?
            .split(',')
            .map(|value| value.trim().parse().ok())
            .collect::<Option<_>>()?;
        let [
            hp,
            attack,
            defense,
            critical,
            critical_hurt,
            charge,
            mastery,
            add,
            sub,
        ] = values[..]
        else {
            return None;
        };

        Some(Self {
            props: [
                (FightProp::Critical, critical),
                (FightProp::CriticalHurt, critical_hurt),
                (FightProp::ChargeEfficiency, charge),
                (FightProp::ElementMastery, mastery),
                (FightProp::MaxHp, hp),
                (FightProp::CurAttack, attack),
                (FightProp::CurDefense, defense),
            ],
            element_add_hurt: add,
            element_sub_hurt: sub,
        })
    }
}

/// Official `calcAvatarCombatForce` over every source, the ability layer included.
pub fn combat_force(sources: &PropSources, params: &ForceParams) -> f32 {
    let mut totals: BTreeMap<u32, f32> = BTreeMap::new();
    for (_, props) in sources.iter() {
        for (prop, value) in &props.0 {
            *totals.entry(prop.code()).or_insert(0.0) += value;
        }
    }
    let get = |prop: FightProp| totals.get(&prop.code()).copied().unwrap_or(0.0);
    let percent = |prop: FightProp| (1.0 + get(prop)).max(0.0);
    let value = |prop: FightProp| match prop {
        FightProp::MaxHp => ((get(FightProp::BaseHp) * percent(FightProp::HpPercent)
            + get(FightProp::Hp))
            * percent(FightProp::HpMpPercent))
        .max(0.0),
        FightProp::CurAttack => {
            (get(FightProp::BaseAttack) * percent(FightProp::AttackPercent)
                + get(FightProp::Attack))
                * percent(FightProp::AttackMpPercent)
        }
        FightProp::CurDefense => {
            get(FightProp::BaseDefense) * percent(FightProp::DefensePercent)
                + get(FightProp::Defense)
        }
        FightProp::ChargeEfficiency => get(prop).max(0.0),
        _ => get(prop),
    };
    let highest = |props: &[FightProp]| props.iter().fold(0.0_f32, |max, prop| max.max(get(*prop)));

    let mut force = 0.0;
    for (prop, ratio) in params.props {
        force += ratio * value(prop);
    }
    force += params.element_add_hurt * highest(&ADD_HURT);
    force + params.element_sub_hurt * highest(&SUB_HURT)
}

/// Official `calcCombatForceComparisonFactor` over the counted skill levels.
pub fn comparison_factor(skill_levels: &[u32], unlocked_talents: usize) -> f32 {
    let total: u32 = skill_levels.iter().sum();
    let average = match skill_levels.len() {
        0 => 1.0,
        count => total as f32 / count as f32,
    };
    let skill_factor = (average - 4.0) * 0.06 + 1.0;
    let talent_factor = TALENT_FACTORS.get(unlocked_talents).copied().unwrap_or(1.0);
    skill_factor * talent_factor
}

/// What official compares: the combat force times its comparison factor.
pub(crate) fn weighted_force(world: &World, avatar: Entity, params: &ForceParams) -> f32 {
    let force = world
        .get::<PropSources>(avatar)
        .map_or(0.0, |sources| combat_force(sources, params));
    force * factor_of(world, avatar)
}

/// Official falls back to 1 when the depot or its skill levels are missing.
fn factor_of(world: &World, avatar: Entity) -> f32 {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let Some(depots) = world.get::<AvatarDepots>(avatar) else {
        return 1.0;
    };
    let (Some(row), Some(state)) = (
        tables.skill_depots.get(depots.current),
        depots.depots.get(&depots.current),
    ) else {
        return 1.0;
    };

    let extra = skill::extra_levels(row, tables, &state.talents);
    let mut levels = Vec::new();
    for skill in row.skills.iter().chain([&row.energy_skill]) {
        let Some(group) = tables
            .skills
            .get(*skill)
            .map(|row| row.proud_skill_group_id)
        else {
            continue;
        };
        let group_levels = tables
            .proud_skills
            .iter()
            .filter(|proud| proud.proud_skill_group_id == group)
            .count();
        if group_levels <= 1 {
            continue;
        }
        if let Some(level) = state.skill_levels.get(skill) {
            levels.push(level + extra.get(&group).copied().unwrap_or(0));
        }
    }
    let unlocked = row
        .talents
        .iter()
        .filter(|talent| state.talents.contains(&TalentId(**talent)))
        .count();

    comparison_factor(&levels, unlocked)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::ConstValueRow;

    use super::*;

    const PARAM_7_2: &str = "1,15,25,20000,10000,4000,40,14000,10000";

    fn consts(value: &str) -> ConstValues {
        let row = ConstValueRow {
            name: FORCE_PARAM.to_owned(),
            value: vec![value.to_owned(), String::new()],
        };
        ConstValues::from_rows("consts", vec![row]).unwrap()
    }

    fn sources(layers: &[(PropSource, Vec<(FightProp, f32)>)]) -> PropSources {
        let mut world = World::new();
        let entity = world.spawn(PropSources::default()).id();
        let mut sources = world.get_mut::<PropSources>(entity).unwrap();
        for (source, props) in layers {
            PropSources::set(&mut sources, *source, PropMap(props.clone()));
        }
        world.get::<PropSources>(entity).unwrap().clone()
    }

    #[test]
    fn the_7_2_force_row_parses_in_official_order() {
        let params = ForceParams::from_consts(&consts(PARAM_7_2)).unwrap();

        let expected = [
            (FightProp::Critical, 20000.0),
            (FightProp::CriticalHurt, 10000.0),
            (FightProp::ChargeEfficiency, 4000.0),
            (FightProp::ElementMastery, 40.0),
            (FightProp::MaxHp, 1.0),
            (FightProp::CurAttack, 15.0),
            (FightProp::CurDefense, 25.0),
        ];
        assert_eq!(params.props, expected);
        assert_eq!(params.element_add_hurt, 14000.0);
        assert_eq!(params.element_sub_hurt, 10000.0);
    }

    #[test]
    fn a_force_row_without_nine_numbers_is_refused() {
        assert_eq!(ForceParams::from_consts(&consts("1,2,3")), None);
        assert_eq!(ForceParams::from_consts(&consts("1,2,3,4,5,6,7,8,x")), None);
        let ten = format!("{PARAM_7_2},1");
        assert_eq!(ForceParams::from_consts(&consts(&ten)), None);
        let empty = ConstValues::from_rows("consts", Vec::new()).unwrap();
        assert_eq!(ForceParams::from_consts(&empty), None);
    }

    #[test]
    fn combat_force_weighs_every_layer_and_the_highest_element_bonuses() {
        let params = ForceParams::from_consts(&consts(PARAM_7_2)).unwrap();
        let base = vec![
            (FightProp::BaseHp, 1000.0),
            (FightProp::BaseAttack, 100.0),
            (FightProp::BaseDefense, 50.0),
            (FightProp::Critical, 0.05),
            (FightProp::CriticalHurt, 0.5),
            (FightProp::ChargeEfficiency, 1.0),
            (FightProp::ElementMastery, 10.0),
            (FightProp::FireAddHurt, 0.2),
            (FightProp::IceSubHurt, 0.1),
        ];
        let ability = vec![(FightProp::Attack, 20.0), (FightProp::WindAddHurt, 0.3)];
        let sources = sources(&[(PropSource::Base, base), (PropSource::Ability, ability)]);

        let force = combat_force(&sources, &params);

        let expected = 1000.0 + 15.0 * 120.0 + 25.0 * 50.0 + 1000.0 + 5000.0 + 4000.0 + 400.0;
        let expected = expected + 14000.0 * 0.3 + 10000.0 * 0.1;
        assert!((force - expected).abs() < 0.5, "{force} != {expected}");
    }

    #[test]
    fn negative_element_bonuses_count_as_none() {
        let params = ForceParams::from_consts(&consts(PARAM_7_2)).unwrap();
        let base = vec![
            (FightProp::FireAddHurt, -0.5),
            (FightProp::WaterSubHurt, -0.2),
        ];
        let sources = sources(&[(PropSource::Base, base)]);

        assert_eq!(combat_force(&sources, &params), 0.0);
    }

    #[test]
    fn the_comparison_factor_follows_skill_levels_and_constellations() {
        let close = |actual: f32, expected: f32| {
            assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
        };

        close(comparison_factor(&[], 0), 0.82);
        close(comparison_factor(&[1, 1, 1], 0), 0.82);
        close(comparison_factor(&[4, 4, 4], 1), 1.15);
        close(comparison_factor(&[4, 5], 2), (1.0 + 0.5 * 0.06) * 1.35);
        close(comparison_factor(&[10, 10, 13], 6), 1.42 * 1.8);
        close(comparison_factor(&[4], 7), 1.0);
    }
}
