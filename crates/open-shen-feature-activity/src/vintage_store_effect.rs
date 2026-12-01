//! Official `doEffectOnActuAttr`, `doEffectOnAimAttr`, `doEffectOnReturnCoinB` and `doEffectOnIncome`.

use std::collections::BTreeMap;

use open_shen_proto::game::Retcode;
use open_shen_resources::{VintageMarketEffect, VintageMarketEffectType as Effect};

/// Official's attr params run 1 to 3.
const ATTR_PARAM_MAX: u32 = 3;
const PERCENT: u32 = 100;

/// Official's `pair<uint32, int32>`: an attr or aim and what the effects added to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Buffed {
    pub base: u32,
    pub buff: i32,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ReturnCoinB {
    pub returned: u32,
    pub displayed: u32,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Income {
    pub fixed: u32,
    pub factor: f32,
}

/// `envs` the open env events; an attr param of 0 or past the list fails the settle.
pub(crate) fn on_attrs(
    effects: &[&VintageMarketEffect],
    envs: &BTreeMap<u32, u32>,
    attrs: &mut [Buffed],
) -> Result<(), Retcode> {
    for effect in effects {
        let (attr, value) = match effect.effect_type.known() {
            Some(Effect::AttrAddFixed | Effect::AttrSubFixed | Effect::AttrAddPercent) => {
                let [attr, value] = params(effect)?;
                (attr, value)
            }
            Some(Effect::AddFixedAttrWithEnv | Effect::AddPercentAttrWithEnv) => {
                let [env, attr, value] = params(effect)?;
                if !envs.contains_key(&env) {
                    continue;
                }
                (attr, value)
            }
            _ => continue,
        };
        let slot = slot(attrs, attr)?;

        let delta = match effect.effect_type.known() {
            Some(Effect::AttrSubFixed) => -signed(value)?,
            Some(Effect::AttrAddPercent | Effect::AddPercentAttrWithEnv) => {
                percent_of(slot.base, value)
            }
            _ => signed(value)?,
        };
        slot.buff = slot.buff.saturating_add(delta);
    }

    Ok(())
}

/// Only the effects naming `store_id` move its aims.
pub(crate) fn on_aims(
    effects: &[&VintageMarketEffect],
    store_id: u32,
    aims: &mut [Buffed],
) -> Result<(), Retcode> {
    for effect in effects {
        let sign = match effect.effect_type.known() {
            Some(Effect::AimAttrAddFixed) => 1,
            Some(Effect::AimAttrSubFixed) => -1,
            _ => continue,
        };
        let [store, attr, value] = params(effect)?;
        if store != store_id {
            continue;
        }

        let slot = slot(aims, attr)?;
        slot.buff = slot.buff.saturating_add(sign * signed(value)?);
    }

    Ok(())
}

/// `finished` the attr indexes that reached their aim; `roll(percent)` official's probability test.
pub(crate) fn on_return_coin_b(
    effects: &[&VintageMarketEffect],
    finished: &[usize],
    costs: &[u32],
    roll: &mut dyn FnMut(u32) -> bool,
    out: &mut ReturnCoinB,
) -> Result<(), Retcode> {
    for effect in effects {
        if effect.effect_type.known() != Some(Effect::ProbReturnCostWhenAttrGeAim) {
            continue;
        }
        let [attr, share, chance] = params(effect)?;
        if !(1..=ATTR_PARAM_MAX).contains(&attr) || share > PERCENT || chance > PERCENT {
            return Err(Retcode::FAIL);
        }
        let index = (attr - 1) as usize;
        if !finished.contains(&index) {
            continue;
        }

        let cost = *costs.get(index).ok_or(Retcode::FAIL)?;
        if roll(chance) {
            out.returned = out.returned.saturating_add(cost);
            out.displayed = out.displayed.saturating_add(cost);
        } else {
            let part = (cost as f32 * (share as f32 / 100.0)) as u32;
            out.returned = out.returned.saturating_add(part);
        }
    }

    Ok(())
}

/// `coin_a` the coin A held before the settle pays.
pub(crate) fn on_income(
    effects: &[&VintageMarketEffect],
    finished: &[usize],
    coin_a: u32,
    envs: &BTreeMap<u32, u32>,
    out: &mut Income,
) -> Result<(), Retcode> {
    for effect in effects {
        match effect.effect_type.known() {
            Some(Effect::PercentIncomeWhenAttrGeAim) => {
                let [attr, percent] = params(effect)?;
                if !(1..=ATTR_PARAM_MAX).contains(&attr) {
                    return Err(Retcode::FAIL);
                }
                if finished.contains(&((attr - 1) as usize)) {
                    out.factor += percent as f32 / 100.0;
                }
            }
            Some(
                kind @ (Effect::FixedIncomeByTotalIncome | Effect::PercentIncomeByTotalIncome),
            ) => {
                let [least, value, percent] = params(effect)?;
                if least <= coin_a {
                    out.factor += percent as f32 / 100.0;
                } else if kind == Effect::FixedIncomeByTotalIncome {
                    out.fixed = out.fixed.saturating_add(value);
                } else {
                    out.factor += value as f32 / 100.0;
                }
            }
            Some(kind @ (Effect::FixedIncomeWithEnv | Effect::PercentIncomeWithEnv)) => {
                let [env, value] = params(effect)?;
                if !envs.contains_key(&env) {
                    continue;
                }
                if kind == Effect::FixedIncomeWithEnv {
                    out.fixed = out.fixed.saturating_add(value);
                } else {
                    out.factor += value as f32 / 100.0;
                }
            }
            Some(Effect::RewardFactor) => {
                let [percent] = params(effect)?;
                if finished.len() == ATTR_PARAM_MAX as usize {
                    out.factor += percent as f32 / 100.0;
                }
            }
            _ => {}
        }
    }

    Ok(())
}

/// Official reads at least `N` params, the rest ignored.
fn params<const N: usize>(effect: &VintageMarketEffect) -> Result<[u32; N], Retcode> {
    let first = effect.params.get(..N).ok_or(Retcode::FAIL)?;

    first.try_into().map_err(|_| Retcode::FAIL)
}

/// `attr` counts from 1.
fn slot(values: &mut [Buffed], attr: u32) -> Result<&mut Buffed, Retcode> {
    let index = attr.checked_sub(1).ok_or(Retcode::FAIL)?;

    values.get_mut(index as usize).ok_or(Retcode::FAIL)
}

fn signed(value: u32) -> Result<i32, Retcode> {
    i32::try_from(value).map_err(|_| Retcode::FAIL)
}

/// Official `floor(base * (percent / 100.0))` in `float`.
fn percent_of(base: u32, percent: u32) -> i32 {
    (base as f32 * (percent as f32 / 100.0)).floor() as i32
}

#[cfg(test)]
mod tests {
    use open_shen_resources::TypeName;

    use super::*;

    fn effect(effect_type: Effect, params: &[u32]) -> VintageMarketEffect {
        VintageMarketEffect {
            effect_type: TypeName::Known(effect_type),
            params: params.to_vec(),
        }
    }

    fn buffed(bases: [u32; 3]) -> [Buffed; 3] {
        bases.map(|base| Buffed { base, buff: 0 })
    }

    fn buffs(values: &[Buffed]) -> Vec<i32> {
        values.iter().map(|value| value.buff).collect()
    }

    #[test]
    fn attr_effects_add_subtract_and_take_a_floored_percent_of_the_base() {
        let add = effect(Effect::AttrAddFixed, &[1, 30]);
        let sub = effect(Effect::AttrSubFixed, &[2, 15]);
        let percent = effect(Effect::AttrAddPercent, &[3, 33]);
        let mut attrs = buffed([100, 100, 155]);

        on_attrs(&[&add, &sub, &percent], &BTreeMap::new(), &mut attrs).unwrap();

        assert_eq!(buffs(&attrs), [30, -15, 51]);
    }

    #[test]
    fn env_attr_effects_apply_only_while_their_env_event_is_open() {
        let fixed = effect(Effect::AddFixedAttrWithEnv, &[201, 1, 20]);
        let percent = effect(Effect::AddPercentAttrWithEnv, &[202, 2, 10]);
        let envs = BTreeMap::from([(201, 4)]);
        let mut attrs = buffed([100, 200, 300]);

        on_attrs(&[&fixed, &percent], &envs, &mut attrs).unwrap();

        assert_eq!(buffs(&attrs), [20, 0, 0]);
    }

    #[test]
    fn an_attr_effect_naming_no_attr_or_short_of_params_fails() {
        let envs = BTreeMap::new();
        let mut attrs = buffed([100, 100, 100]);
        let past = effect(Effect::AttrAddFixed, &[4, 10]);
        let zero = effect(Effect::AttrSubFixed, &[0, 10]);
        let short = effect(Effect::AttrAddPercent, &[1]);
        let unknown = VintageMarketEffect::default();

        assert_eq!(on_attrs(&[&past], &envs, &mut attrs), Err(Retcode::FAIL));
        assert_eq!(on_attrs(&[&zero], &envs, &mut attrs), Err(Retcode::FAIL));
        assert_eq!(on_attrs(&[&short], &envs, &mut attrs), Err(Retcode::FAIL));
        assert_eq!(on_attrs(&[&unknown], &envs, &mut attrs), Ok(()));
    }

    #[test]
    fn aim_effects_move_only_the_store_they_name() {
        let add = effect(Effect::AimAttrAddFixed, &[2, 1, 40]);
        let sub = effect(Effect::AimAttrSubFixed, &[2, 3, 25]);
        let other = effect(Effect::AimAttrAddFixed, &[1, 2, 99]);
        let attr = effect(Effect::AttrAddFixed, &[1, 10]);
        let mut aims = buffed([150, 150, 150]);

        on_aims(&[&add, &sub, &other, &attr], 2, &mut aims).unwrap();

        assert_eq!(buffs(&aims), [40, 0, -25]);
        let short = effect(Effect::AimAttrAddFixed, &[2, 1]);
        assert_eq!(on_aims(&[&short], 2, &mut aims), Err(Retcode::FAIL));
    }

    #[test]
    fn a_won_return_roll_pays_back_and_shows_the_whole_cost() {
        let effect = effect(Effect::ProbReturnCostWhenAttrGeAim, &[2, 20, 5]);
        let mut rolled = Vec::new();
        let mut roll = |percent| {
            rolled.push(percent);
            true
        };
        let mut out = ReturnCoinB::default();

        on_return_coin_b(&[&effect], &[1], &[400, 900, 0], &mut roll, &mut out).unwrap();

        assert_eq!(rolled, [5]);
        let expected = ReturnCoinB {
            returned: 900,
            displayed: 900,
        };
        assert_eq!(out, expected);
    }

    #[test]
    fn a_lost_return_roll_pays_back_its_share_unshown_and_an_unfinished_attr_nothing() {
        let effect = effect(Effect::ProbReturnCostWhenAttrGeAim, &[2, 20, 5]);
        let mut out = ReturnCoinB::default();

        on_return_coin_b(&[&effect], &[1], &[400, 905, 0], &mut |_| false, &mut out).unwrap();
        on_return_coin_b(&[&effect], &[0], &[400, 905, 0], &mut |_| true, &mut out).unwrap();

        let expected = ReturnCoinB {
            returned: 181,
            displayed: 0,
        };
        assert_eq!(out, expected);
        let bad = self::effect(Effect::ProbReturnCostWhenAttrGeAim, &[4, 20, 5]);
        let refused = on_return_coin_b(&[&bad], &[1], &[0; 3], &mut |_| true, &mut out);
        assert_eq!(refused, Err(Retcode::FAIL));
    }

    #[test]
    fn income_effects_raise_the_factor_or_the_fixed_income() {
        let finished = effect(Effect::PercentIncomeWhenAttrGeAim, &[1, 10]);
        let unfinished = effect(Effect::PercentIncomeWhenAttrGeAim, &[3, 50]);
        let total_met = effect(Effect::PercentIncomeByTotalIncome, &[1000, 7, 20]);
        let total_short = effect(Effect::FixedIncomeByTotalIncome, &[5000, 300, 40]);
        let env_fixed = effect(Effect::FixedIncomeWithEnv, &[201, 150]);
        let env_closed = effect(Effect::PercentIncomeWithEnv, &[202, 60]);
        let reward = effect(Effect::RewardFactor, &[25]);
        let all = [
            &finished,
            &unfinished,
            &total_met,
            &total_short,
            &env_fixed,
            &env_closed,
            &reward,
        ];
        let envs = BTreeMap::from([(201, 3)]);
        let mut out = Income::default();

        on_income(&all, &[0], 1000, &envs, &mut out).unwrap();

        assert_eq!(out.fixed, 450);
        assert!((out.factor - 0.3).abs() < 1e-6, "{}", out.factor);
    }

    #[test]
    fn the_reward_factor_effect_needs_all_three_attrs_finished() {
        let reward = effect(Effect::RewardFactor, &[25]);
        let short_total = effect(Effect::PercentIncomeByTotalIncome, &[5000, 7, 20]);
        let mut out = Income::default();

        on_income(
            &[&reward, &short_total],
            &[0, 1, 2],
            0,
            &BTreeMap::new(),
            &mut out,
        )
        .unwrap();

        assert!((out.factor - 0.32).abs() < 1e-6, "{}", out.factor);
        let bad = effect(Effect::PercentIncomeWhenAttrGeAim, &[0, 10]);
        let refused = on_income(&[&bad], &[], 0, &BTreeMap::new(), &mut out);
        assert_eq!(refused, Err(Retcode::FAIL));
    }
}
