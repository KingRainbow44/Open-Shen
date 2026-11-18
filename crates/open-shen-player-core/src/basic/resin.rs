use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_resources::ConstValues;
use open_shen_types::UnixMillis;

/// The regen state of original resin; the count itself is item 106 in the item map.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResinRecord {
    pub next_add_at: Option<UnixMillis>,
    pub bought_today: u32,
}

/// `CONST_VALUE_RESIN_PARAM`: hard max, regen cap, minutes per point, amount bought, prices.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct ResinRules {
    pub hard_max: u32,
    pub regen_cap: u32,
    pub regen_every: Duration,
    pub buy_amount: u32,
    /// Primogems per purchase of the day, in order.
    pub buy_costs: Vec<u32>,
}

const RESIN_PARAM: &str = "CONST_VALUE_RESIN_PARAM";

impl Default for ResinRules {
    fn default() -> Self {
        Self {
            hard_max: 2000,
            regen_cap: 200,
            regen_every: Duration::from_secs(8 * 60),
            buy_amount: 60,
            buy_costs: vec![50, 100, 100, 150, 200, 200],
        }
    }
}

impl ResinRules {
    /// `None` unless all five slots parse; the prices slot is `"50,100,..."`.
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let prices = consts.get(RESIN_PARAM)?.get(4)?;
        let buy_costs = prices
            .split(',')
            .map(|price| price.trim().parse().ok())
            .collect::<Option<Vec<u32>>>()?;
        Some(Self {
            hard_max: consts.u32_at(RESIN_PARAM, 0)?,
            regen_cap: consts.u32_at(RESIN_PARAM, 1)?,
            regen_every: Duration::from_secs(u64::from(consts.u32_at(RESIN_PARAM, 2)?) * 60),
            buy_amount: consts.u32_at(RESIN_PARAM, 3)?,
            buy_costs,
        })
    }
}

/// Resin after catching up to `now`, and the next deadline; at or over the cap nothing regens.
pub fn regen(
    value: u32,
    next_add_at: Option<UnixMillis>,
    now: UnixMillis,
    rules: &ResinRules,
) -> (u32, Option<UnixMillis>) {
    if value >= rules.regen_cap {
        return (value, None);
    }
    let Some(mut at) = next_add_at else {
        return (value, Some(now.saturating_add(rules.regen_every)));
    };
    let mut value = value;
    while at <= now && value < rules.regen_cap {
        value += 1;
        at = at.saturating_add(rules.regen_every);
    }
    let next = (value < rules.regen_cap).then_some(at);
    (value, next)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::ConstValueRow;

    use super::*;

    const MINUTE: u64 = 60_000;
    const START: UnixMillis = UnixMillis(1_000_000);

    fn at(minutes: u64) -> UnixMillis {
        UnixMillis(START.0 + minutes * MINUTE)
    }

    #[test]
    fn regen_adds_one_per_interval_and_stops_at_the_cap() {
        let rules = ResinRules::default();
        assert_eq!(regen(10, Some(at(8)), at(7), &rules), (10, Some(at(8))));
        assert_eq!(regen(10, Some(at(8)), at(8), &rules), (11, Some(at(16))));
        assert_eq!(regen(10, Some(at(8)), at(23), &rules), (12, Some(at(24))));
        assert_eq!(regen(10, Some(at(8)), at(24), &rules), (13, Some(at(32))));
        assert_eq!(regen(199, Some(at(8)), at(100), &rules), (200, None));
    }

    #[test]
    fn regen_after_eight_hours_offline_adds_sixty() {
        let rules = ResinRules::default();
        let (value, next) = regen(20, Some(at(8)), at(8 * 60 + 7), &rules);
        assert_eq!(value, 80);
        assert_eq!(next, Some(at(8 * 61)));
    }

    #[test]
    fn resin_over_the_cap_never_regens() {
        let rules = ResinRules::default();
        assert_eq!(regen(200, None, at(1_000), &rules), (200, None));
        assert_eq!(regen(1_500, Some(at(8)), at(1_000), &rules), (1_500, None));
    }

    #[test]
    fn spending_below_the_cap_starts_a_deadline() {
        let rules = ResinRules::default();
        assert_eq!(regen(180, None, at(0), &rules), (180, Some(at(8))));
    }

    #[test]
    // Not needless: 017 rows gain fields on another branch.
    #[allow(clippy::needless_update)]
    fn rules_read_the_7_2_const_values() {
        let row = ConstValueRow {
            name: RESIN_PARAM.to_owned(),
            value: ["2000", "200", "8", "60", "50,100,100,150,200,200", ""]
                .map(str::to_owned)
                .to_vec(),
            ..Default::default()
        };
        let consts = ConstValues::from_rows("ConstValueExcelConfigData.json", vec![row]).unwrap();
        assert_eq!(
            ResinRules::from_consts(&consts),
            Some(ResinRules::default())
        );
    }
}
