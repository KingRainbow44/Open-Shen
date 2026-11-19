//! The official `FightPropComp::calc*` formulas over a prop lookup.

use open_shen_types::FightProp;

pub type Lookup<'a> = &'a dyn Fn(FightProp) -> f32;

/// HP below this is stored as 0, as `FightPropComp::setCurHp`.
const HP_FLOOR: f32 = 0.01;

/// `max(0, 1 + prop)`, the clamp every percent multiplier takes.
fn multiplier(p: Lookup, prop: FightProp) -> f32 {
    (1.0 + p(prop)).max(0.0)
}

/// Floored at 0, NaN included, since every `clamp(0.0, max_hp)` panics on a negative or NaN max.
pub fn max_hp(p: Lookup) -> f32 {
    let hp = (p(FightProp::BaseHp) * multiplier(p, FightProp::HpPercent) + p(FightProp::Hp))
        * multiplier(p, FightProp::HpMpPercent);
    hp.max(0.0)
}

pub fn cur_attack(p: Lookup) -> f32 {
    (p(FightProp::BaseAttack) * multiplier(p, FightProp::AttackPercent) + p(FightProp::Attack))
        * multiplier(p, FightProp::AttackMpPercent)
}

pub fn cur_defense(p: Lookup) -> f32 {
    p(FightProp::BaseDefense) * multiplier(p, FightProp::DefensePercent) + p(FightProp::Defense)
}

/// `SPEED_PERCENT` is stored in whole percent, unlike every other percent prop.
pub fn cur_speed(p: Lookup) -> f32 {
    p(FightProp::BaseSpeed) * (1.0 + p(FightProp::SpeedPercent) / 100.0).max(0.0)
}

pub fn charge_efficiency(p: Lookup) -> f32 {
    p(FightProp::ChargeEfficiency).max(0.0)
}

pub fn hp_ratio(cur: f32, max: f32) -> f32 {
    if max.abs() <= f32::EPSILON {
        return 0.0;
    }
    (cur / max).min(1.0)
}

pub fn normalise_hp(hp: f32) -> f32 {
    if hp < HP_FLOOR { 0.0 } else { hp }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn props(values: &[(FightProp, f32)]) -> impl Fn(FightProp) -> f32 {
        let map: HashMap<FightProp, f32> = values.iter().copied().collect();
        move |prop| map.get(&prop).copied().unwrap_or(0.0)
    }

    fn close(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.01, "{actual} != {expected}");
    }

    #[test]
    fn max_hp_applies_percent_then_flat_then_mp_percent() {
        let p = props(&[
            (FightProp::BaseHp, 1000.0),
            (FightProp::HpPercent, 0.5),
            (FightProp::Hp, 100.0),
            (FightProp::HpMpPercent, 0.2),
        ]);

        close(max_hp(&p), (1000.0 * 1.5 + 100.0) * 1.2);
    }

    #[test]
    fn max_hp_of_ayaka_90_with_flat_and_percent_hp_matches_hand_value() {
        let p = props(&[
            (FightProp::BaseHp, 12_858.2),
            (FightProp::HpPercent, 0.466),
            (FightProp::Hp, 4_780.0),
        ]);

        close(max_hp(&p), 23_630.12);
    }

    #[test]
    fn a_percent_below_minus_one_clamps_to_zero() {
        let p = props(&[
            (FightProp::BaseHp, 1000.0),
            (FightProp::HpPercent, -2.0),
            (FightProp::Hp, 50.0),
        ]);

        close(max_hp(&p), 50.0);
    }

    #[test]
    fn max_hp_never_goes_below_zero_or_nan() {
        let negative = props(&[(FightProp::BaseHp, 100.0), (FightProp::Hp, -500.0)]);
        let nan = props(&[(FightProp::BaseHp, f32::NAN)]);

        assert_eq!(max_hp(&negative), 0.0);
        assert_eq!(max_hp(&nan), 0.0);
    }

    #[test]
    fn cur_attack_applies_the_mp_percent() {
        let p = props(&[
            (FightProp::BaseAttack, 100.0),
            (FightProp::AttackPercent, 0.5),
            (FightProp::Attack, 10.0),
            (FightProp::AttackMpPercent, 0.25),
        ]);

        close(cur_attack(&p), 200.0);
    }

    #[test]
    fn cur_defense_has_no_mp_multiplier() {
        let p = props(&[
            (FightProp::BaseDefense, 100.0),
            (FightProp::DefensePercent, 0.2),
            (FightProp::Defense, 30.0),
            (FightProp::HpMpPercent, 1.0),
            (FightProp::AttackMpPercent, 1.0),
        ]);

        close(cur_defense(&p), 150.0);
    }

    #[test]
    fn cur_speed_reads_speed_percent_in_whole_percent() {
        let p = props(&[(FightProp::BaseSpeed, 6.0), (FightProp::SpeedPercent, 50.0)]);

        close(cur_speed(&p), 9.0);
    }

    #[test]
    fn charge_efficiency_never_goes_below_zero() {
        close(charge_efficiency(&props(&[])), 0.0);
        close(
            charge_efficiency(&props(&[(FightProp::ChargeEfficiency, -0.5)])),
            0.0,
        );
        close(
            charge_efficiency(&props(&[(FightProp::ChargeEfficiency, 1.2)])),
            1.2,
        );
    }

    #[test]
    fn hp_ratio_is_zero_when_max_hp_is_zero() {
        assert_eq!(hp_ratio(10.0, 0.0), 0.0);
    }

    #[test]
    fn hp_ratio_never_exceeds_one() {
        assert_eq!(hp_ratio(150.0, 100.0), 1.0);
        close(hp_ratio(25.0, 100.0), 0.25);
    }

    #[test]
    fn hp_below_one_hundredth_normalises_to_zero() {
        assert_eq!(normalise_hp(0.009), 0.0);
        assert_eq!(normalise_hp(-3.0), 0.0);
        assert_eq!(normalise_hp(0.01), 0.01);
    }
}
