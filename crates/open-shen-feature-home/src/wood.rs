//! Wood exchange: exchange materials (ores) traded for a wood by the row's cost and gain.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_proto::game::{
    ActionReasonType, GetHomeExchangeWoodInfoReq, GetHomeExchangeWoodInfoRsp, HomeExchangeWoodReq,
    HomeExchangeWoodRsp, Retcode, get_home_exchange_wood_info_rsp::HomeExchangeWoodInfo,
};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, UnixMillis};

use crate::{now_secs, part_mut};

const DAYS_PER_WEEK: i64 = 7;
const HOUR_MS: i64 = 3_600_000;

/// One wood's count this week, after official `HomeWorldWoodExchangeData`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WoodRecord {
    pub exchanged: u32,
    pub last_refresh_secs: u32,
}

/// Official `wood_exchange_data_map_`: a wood has a record once it was first exchanged.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct WoodExchanges(pub BTreeMap<ItemId, WoodRecord>);

/// What a successful exchange answers: the wood gained and the week's count after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exchanged {
    pub gained: u32,
    pub exchanged: u32,
}

/// Official `refreshWoodExchangeData`: an earlier week's record restarts at 0, a later one holds.
pub fn refreshed(record: WoodRecord, now_secs: u32, rules: DailyRules) -> WoodRecord {
    if monday(record.last_refresh_secs, rules) >= monday(now_secs, rules) {
        return record;
    }
    WoodRecord {
        exchanged: 0,
        last_refresh_secs: now_secs,
    }
}

/// Official `getWeekTime(now + 604800)`: next Monday's daily reset, in unix seconds.
pub fn next_refresh_secs(now_secs: u32, rules: DailyRules) -> u32 {
    let next_monday = monday(now_secs, rules) + DAYS_PER_WEEK;
    crate::secs(rules.timezone.day_start(next_monday, reset_ms(rules)))
}

/// The local day of the Monday that opens the week of `at_secs`, weeks turning at the reset.
fn monday(at_secs: u32, rules: DailyRules) -> i64 {
    let at = UnixMillis(u64::from(at_secs) * 1000);
    rules.timezone.monday(at, reset_ms(rules))
}

fn reset_ms(rules: DailyRules) -> i64 {
    i64::from(rules.reset_hour) * HOUR_MS
}

/// Official `onHomeExchangeWoodReq`: each material line buys `count` lots, capped by the week.
pub fn exchange(
    world: &mut World,
    player: Entity,
    wood: ItemId,
    materials: &[(ItemId, u32)],
) -> Result<Exchanged, Retcode> {
    if materials.is_empty() {
        return Err(Retcode::HOME_WORLD_WOOD_MATERIAL_EMPTY);
    }
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.home().woods.get(wood) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };
    let mut cost = Vec::new();
    let mut gained: u32 = 0;
    for &(material, lots) in materials {
        if material == wood {
            return Err(Retcode::FAIL);
        }
        let Some(terms) = row
            .material_list
            .iter()
            .find(|terms| terms.item == material)
        else {
            return Err(Retcode::HOME_WORLD_WOOD_MATERIAL_NOT_FOUND);
        };
        let paid = terms.cost.checked_mul(lots);
        let gain = terms.gain.checked_mul(lots);
        let lots_allowed = (1..=row.exchange_limit).contains(&lots);
        let (Some(paid), Some(gain), true) = (paid, gain, lots_allowed) else {
            return Err(Retcode::HOME_WORLD_WOOD_MATERIAL_COUNT_INVALID);
        };
        cost.push(ItemCount {
            item: material,
            count: paid,
        });
        gained = gained
            .checked_add(gain)
            .ok_or(Retcode::HOME_WORLD_WOOD_MATERIAL_COUNT_INVALID)?;
    }
    let record = week_record(world, player, wood);
    let exchanged = record
        .exchanged
        .checked_add(gained)
        .filter(|&exchanged| exchanged <= row.exchange_limit)
        .ok_or(Retcode::HOME_WORLD_WOOD_EXCHANGE_EXCEED_LIMIT)?;
    let reason = ActionReasonType::WOOD_EXCHANGE;
    let paid = item::check_cost(world, player, &Cost(cost), reason)?;
    let woods = [ItemCount {
        item: wood,
        count: gained,
    }];
    let limited = ActionReason::limited(reason, ItemLimitType::WOOD_EXCHANGE);
    item::check_grant(world, player, &woods, limited)?;
    item::pay(world, paid);
    item::grant(world, player, &woods, limited);
    let kept = WoodRecord {
        exchanged,
        ..record
    };
    part_mut::<WoodExchanges>(world, player)
        .0
        .insert(wood, kept);
    Ok(Exchanged { gained, exchanged })
}

/// The wood's record refreshed to now; one never exchanged starts now at 0, as official.
fn week_record(world: &World, player: Entity, wood: ItemId) -> WoodRecord {
    let now = now_secs(world);
    let rules = *world.resource::<DailyRules>();
    let saved = world
        .get::<WoodExchanges>(player)
        .and_then(|records| records.0.get(&wood));
    match saved {
        Some(&record) => refreshed(record, now, rules),
        None => WoodRecord {
            exchanged: 0,
            last_refresh_secs: now,
        },
    }
}

/// Every wood row; official lists only woods once obtained, which nothing here records (agent).
pub(crate) fn on_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetHomeExchangeWoodInfoReq,
) -> GetHomeExchangeWoodInfoRsp {
    let data = world.resource::<GameData>().0.clone();
    let next_refresh_time = next_refresh_secs(now_secs(world), *world.resource::<DailyRules>());
    let woods = data.home().woods.iter().map(|row| HomeExchangeWoodInfo {
        wood_id: row.wood_id.0,
        exchange_limit: row.exchange_limit,
        exchanged_count: week_record(world, ctx.player, row.wood_id).exchanged,
        next_refresh_time,
        ..HomeExchangeWoodInfo::default()
    });
    GetHomeExchangeWoodInfoRsp {
        wood_info_list: woods.collect(),
        ..GetHomeExchangeWoodInfoRsp::default()
    }
}

pub(crate) fn on_exchange(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeExchangeWoodReq,
) -> HomeExchangeWoodRsp {
    let materials: Vec<(ItemId, u32)> = req
        .material_count_map
        .iter()
        .map(|(&item, &count)| (ItemId(item), count))
        .collect();
    let mut rsp = HomeExchangeWoodRsp {
        wood_id: req.wood_id,
        ..HomeExchangeWoodRsp::default()
    };
    match exchange(world, ctx.player, ItemId(req.wood_id), &materials) {
        Ok(done) => {
            rsp.wood_count = done.gained;
            rsp.exchanged_count = done.exchanged;
        }
        Err(retcode) => rsp.retcode = retcode.0,
    }
    rsp
}

#[cfg(test)]
mod tests {
    use open_shen_types::ClientSeq;

    use super::*;
    use crate::testing::*;

    /// Monday 2026-11-23 04:00 UTC, the first weekly reset after `NOW`.
    const MONDAY_RESET_SECS: u32 = 1_795_406_400;
    const WEEK_SECS: u32 = 7 * 86_400;

    fn ctx(harness: &Harness) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: harness.player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        }
    }

    fn info(harness: &mut Harness) -> HomeExchangeWoodInfo {
        let ctx = ctx(harness);
        let rsp = on_info(
            &mut harness.world,
            &ctx,
            GetHomeExchangeWoodInfoReq::default(),
        );
        rsp.wood_info_list
            .into_iter()
            .next()
            .expect("the harness has one wood")
    }

    #[test]
    fn a_record_of_an_earlier_week_restarts_at_zero_now() {
        let rules = DailyRules::default();
        let record = WoodRecord {
            exchanged: 30,
            last_refresh_secs: MONDAY_RESET_SECS - 1,
        };
        let same_week = WoodRecord {
            last_refresh_secs: MONDAY_RESET_SECS,
            ..record
        };

        let restarted = refreshed(record, MONDAY_RESET_SECS, rules);
        let kept = refreshed(same_week, MONDAY_RESET_SECS + WEEK_SECS - 1, rules);

        let fresh = WoodRecord {
            exchanged: 0,
            last_refresh_secs: MONDAY_RESET_SECS,
        };
        assert_eq!(restarted, fresh);
        assert_eq!(kept, same_week);
    }

    #[test]
    fn a_record_at_a_later_clock_holds_through_its_own_week_after_a_rewind() {
        let rules = DailyRules::default();
        let record = WoodRecord {
            exchanged: 30,
            last_refresh_secs: MONDAY_RESET_SECS + 86_400,
        };

        let counts = [
            MONDAY_RESET_SECS - 1,
            MONDAY_RESET_SECS + WEEK_SECS - 1,
            MONDAY_RESET_SECS + WEEK_SECS,
        ]
        .map(|now| refreshed(record, now, rules).exchanged);

        assert_eq!(counts, [30, 30, 0]);
    }

    #[test]
    fn the_next_refresh_is_the_next_mondays_daily_reset() {
        let rules = DailyRules::default();
        let now = (NOW.0 / 1000) as u32;

        assert_eq!(next_refresh_secs(now, rules), MONDAY_RESET_SECS);
        assert_eq!(
            next_refresh_secs(MONDAY_RESET_SECS, rules),
            MONDAY_RESET_SECS + WEEK_SECS
        );
        assert_eq!(
            next_refresh_secs(MONDAY_RESET_SECS - 1, rules),
            MONDAY_RESET_SECS
        );
    }

    #[test]
    fn an_exchange_pays_cost_per_lot_and_grants_gain_per_lot() {
        let mut harness = Harness::new();
        harness.give(PINE, 10);

        let done = exchange(&mut harness.world, harness.player, WOOD, &[(PINE, 3)]);

        let expected = Exchanged {
            gained: 3,
            exchanged: 3,
        };
        assert_eq!(done, Ok(expected));
        assert_eq!((harness.count(PINE), harness.count(WOOD)), (1, 3));
    }

    #[test]
    fn exchange_refusals_follow_the_official_order() {
        let mut harness = Harness::new();
        harness.give(PINE, 10);
        let mut run = |materials: &[(ItemId, u32)]| {
            exchange(&mut harness.world, harness.player, WOOD, materials)
        };

        assert_eq!(run(&[]), Err(Retcode::HOME_WORLD_WOOD_MATERIAL_EMPTY));
        assert_eq!(run(&[(WOOD, 1)]), Err(Retcode::FAIL));
        assert_eq!(
            run(&[(ORE, 1)]),
            Err(Retcode::HOME_WORLD_WOOD_MATERIAL_NOT_FOUND)
        );
        assert_eq!(
            run(&[(PINE, 0)]),
            Err(Retcode::HOME_WORLD_WOOD_MATERIAL_COUNT_INVALID)
        );
        assert_eq!(
            run(&[(PINE, WOOD_LIMIT + 1)]),
            Err(Retcode::HOME_WORLD_WOOD_MATERIAL_COUNT_INVALID)
        );
        assert_eq!(run(&[(PINE, 4)]), Err(Retcode::ITEM_COUNT_NOT_ENOUGH));
        assert_eq!(harness.count(PINE), 10);
    }

    #[test]
    fn the_weekly_limit_refuses_an_exchange_past_it_until_the_week_turns() {
        let mut harness = Harness::new();
        harness.give(PINE, 30);
        let run = |harness: &mut Harness, lots| {
            exchange(&mut harness.world, harness.player, WOOD, &[(PINE, lots)])
                .map(|done| done.exchanged)
        };

        let first = run(&mut harness, 3);
        let past = run(&mut harness, 3);
        let up_to = run(&mut harness, 2);
        harness.advance_secs(u64::from(MONDAY_RESET_SECS - harness.now_secs()));
        let next_week = run(&mut harness, 1);

        assert_eq!(first, Ok(3));
        assert_eq!(past, Err(Retcode::HOME_WORLD_WOOD_EXCHANGE_EXCEED_LIMIT));
        assert_eq!(up_to, Ok(WOOD_LIMIT));
        assert_eq!(next_week, Ok(1));
        assert_eq!(harness.count(PINE), 30 - 3 * (WOOD_LIMIT + 1));
    }

    #[test]
    fn the_info_reports_each_woods_limit_count_and_next_refresh() {
        let mut harness = Harness::new();
        harness.give(PINE, 10);
        let unexchanged = info(&mut harness);
        exchange(&mut harness.world, harness.player, WOOD, &[(PINE, 2)]).unwrap();

        let this_week = info(&mut harness);
        harness.advance_secs(u64::from(MONDAY_RESET_SECS - harness.now_secs()));
        let next_week = info(&mut harness);

        assert_eq!(unexchanged.exchanged_count, 0);
        assert_eq!(this_week.wood_id, WOOD.0);
        assert_eq!(
            (this_week.exchange_limit, this_week.exchanged_count),
            (WOOD_LIMIT, 2)
        );
        assert_eq!(this_week.next_refresh_time, MONDAY_RESET_SECS);
        assert_eq!(next_week.exchanged_count, 0);
        assert_eq!(next_week.next_refresh_time, MONDAY_RESET_SECS + WEEK_SECS);
    }
}
