//! Natlan's tribe donation page, post-3.4: a week's drawn rows, each donated once to a tribe.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_proto::game::{
    ActionReasonType, CityReputationDonateReq, CityReputationDonateRsp, CityReputationDonationInfo,
    GetCityReputationDonationInfoReq, GetCityReputationDonationInfoRsp,
};
use open_shen_resources::{
    ConstValues, DonationRow, ExplorationTables, ReputationEntrance, ResourcePack, TribeRow,
};
use open_shen_types::{Retcode, UnixMillis};
use tracing::warn;

use crate::natlan::bounty::REPUTATION_PARAM_V2;
use crate::natlan::tribal::{self, TribeId};
use crate::{CityId, city::reputation, daily, reward};

/// 7.2's `ACTION_REASON_CITY_REPUTATION_DONATION`, missing from the base enum.
const DONATION_REASON: ActionReasonType = ActionReasonType(1182);

/// This week's drawn rows of every city opened, listed by city then id.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct NatlanDonations {
    pub slots: Vec<DonationSlot>,
    pub last_refresh: u32,
}

/// A drawn `ReputationDonation` row and the tribe it was donated to, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DonationSlot {
    pub donation_id: u32,
    pub tribe: Option<TribeId>,
}

/// A city's rows listed and donations allowed per week.
///
/// One slot sets both.
fn per_week(consts: &ConstValues) -> usize {
    let Some(count) = consts.u32_at(REPUTATION_PARAM_V2, 0) else {
        warn!("{REPUTATION_PARAM_V2} has no slot 0, every donation row listed and none capped");
        return usize::MAX;
    };

    count as usize
}

/// The record as of this week.
///
/// A new week clears every city's slots.
fn refreshed(world: &mut World, player: Entity) -> NatlanDonations {
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let record = world.get::<NatlanDonations>(player).cloned();
    let record = record.unwrap_or_default();
    let last = UnixMillis(u64::from(record.last_refresh) * 1000);
    if !daily::new_week(last, now, rules) {
        return record;
    }

    NatlanDonations {
        slots: Vec::new(),
        last_refresh: u32::try_from(now.0 / 1000).unwrap_or(u32::MAX),
    }
}

fn city_of(data: &ResourcePack, donation_id: u32) -> Option<CityId> {
    let row = data.exploration().donations.get(donation_id)?;
    Some(CityId(row.city_id))
}

/// The week's rows drawn from all of the city's, none of them fixed, listed by id.
fn draw(world: &mut World, record: &mut NatlanDonations, city: CityId) {
    let data = world.resource::<GameData>().0.clone();
    if record
        .slots
        .iter()
        .any(|slot| city_of(&data, slot.donation_id) == Some(city))
    {
        return;
    }

    let mut pool: Vec<u32> = data
        .exploration()
        .donations
        .iter()
        .filter(|row| row.city_id == city.0)
        .map(|row| row.id)
        .collect();
    pool.sort_unstable();

    let count = per_week(&data.item().const_values);
    let mut drawn = Vec::new();
    while drawn.len() < count && !pool.is_empty() {
        let len = u32::try_from(pool.len()).unwrap_or(u32::MAX);
        let at = world.resource_mut::<WorldRng>().below(len) as usize;
        drawn.push(pool.swap_remove(at));
    }

    drawn.sort_unstable();

    let slots = drawn
        .into_iter()
        .map(|donation_id| DonationSlot { donation_id, tribe: None });
    record.slots.extend(slots);
}

pub(crate) fn on_get_info(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetCityReputationDonationInfoReq,
) -> GetCityReputationDonationInfoRsp {
    let city = CityId(req.city_id);
    let mut rsp = GetCityReputationDonationInfoRsp {
        city_id: req.city_id,
        ..GetCityReputationDonationInfoRsp::default()
    };

    let data = world.resource::<GameData>().0.clone();
    let mut rows = data.exploration().donations.iter();
    if !rows.any(|row| row.city_id == city.0) {
        rsp.retcode = Retcode::FAIL.0;
        return rsp;
    }

    let mut record = refreshed(world, ctx.player);
    draw(world, &mut record, city);
    rsp.donation_list = record
        .slots
        .iter()
        .filter(|slot| city_of(&data, slot.donation_id) == Some(city))
        .map(|slot| CityReputationDonationInfo {
            donation_id: slot.donation_id,
            tribe_id: slot.tribe.map_or(0, |tribe| tribe.0),
            is_finished: slot.tribe.is_some(),
            ..CityReputationDonationInfo::default()
        })
        .collect();

    world.entity_mut(ctx.player).insert(record);

    let rules = *world.resource::<DailyRules>();
    let next = daily::next_week_start(world.resource::<WallClock>().now(), rules);
    rsp.next_refresh_time = u32::try_from(next.0 / 1000).unwrap_or(u32::MAX);

    rsp
}

/// One row donated to one tribe of its city: the cost paid, then the tribe's donation reward.
fn donate(
    world: &mut World,
    player: Entity,
    city: CityId,
    donation_id: u32,
    tribe: TribeId,
) -> Result<(), Retcode> {
    if !reputation::in_own_world(world, player) {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let (row, tribe_row) = donation_rows(tables, city, donation_id, tribe)?;
    check_entrance_open(world, player, tribe)?;

    let mut record = refreshed(world, player);
    check_week_limit(&record, &data, city)?;

    let slot = record
        .slots
        .iter_mut()
        .find(|slot| slot.donation_id == donation_id)
        .ok_or(Retcode::CITY_REPUTATION_NO_THE_DONATION)?;
    if slot.tribe.is_some() {
        return Err(Retcode::CITY_REPUTATION_DONATION_FINISHED);
    }

    let cost = Cost(row.cost_item_list.clone());
    let token =
        item::check_cost(world, player, &cost, DONATION_REASON).map_err(|code| Retcode(code.0))?;

    item::pay(world, token);
    slot.tribe = Some(tribe);
    world.entity_mut(player).insert(record);

    let reward_id = tribe_row.donation_reward_id;
    if reward_id.0 != 0 {
        reward::grant(world, player, reward_id, ActionReason::new(DONATION_REASON));
    }

    Ok(())
}

/// The donation row of the city and the tribe row it is donated to.
fn donation_rows(
    tables: &ExplorationTables,
    city: CityId,
    donation_id: u32,
    tribe: TribeId,
) -> Result<(&DonationRow, &TribeRow), Retcode> {
    let row = tables
        .donations
        .get(donation_id)
        .filter(|row| row.city_id == city.0)
        .ok_or(Retcode::CITY_REPUTATION_NO_THE_DONATION)?;
    let tribe_row = tables
        .tribes
        .get(tribe.0)
        .filter(|row| row.city_id == city.0)
        .ok_or(Retcode::FAIL)?;

    Ok((row, tribe_row))
}

fn check_entrance_open(world: &World, player: Entity, tribe: TribeId) -> Result<(), Retcode> {
    tribal::check_open(world, player, tribe)?;
    if !tribal::is_entrance_open(world, player, tribe, ReputationEntrance::Donation) {
        return Err(Retcode::CITY_REPUTATION_ENTRANCE_NOT_OPEN);
    }

    Ok(())
}

fn check_week_limit(
    record: &NatlanDonations,
    data: &ResourcePack,
    city: CityId,
) -> Result<(), Retcode> {
    let donated = record
        .slots
        .iter()
        .filter(|slot| slot.tribe.is_some() && city_of(data, slot.donation_id) == Some(city));
    if donated.count() >= per_week(&data.item().const_values) {
        return Err(Retcode::CITY_REPUTATION_DONATION_LIMIT);
    }

    Ok(())
}

pub(crate) fn on_donate(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CityReputationDonateReq,
) -> CityReputationDonateRsp {
    let result = donate(
        world,
        ctx.player,
        CityId(req.city_id),
        req.donation_id,
        TribeId(req.tribe_id),
    );
    CityReputationDonateRsp {
        city_id: req.city_id,
        donation_id: req.donation_id,
        tribe_id: req.tribe_id,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..CityReputationDonateRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_resources::{ConstValueRow, ConstValues};

    use super::*;
    use crate::natlan::tribal::Tribes;
    use crate::testing::*;

    fn info(harness: &mut Harness, city: u32) -> GetCityReputationDonationInfoRsp {
        let req = GetCityReputationDonationInfoReq {
            city_id: city,
            ..GetCityReputationDonationInfoReq::default()
        };
        harness.call(on_get_info, req)
    }

    fn drawn(harness: &mut Harness) -> Vec<u32> {
        let rows = info(harness, TRIBE_CITY).donation_list;
        rows.iter().map(|row| row.donation_id).collect()
    }

    fn donate_req(donation_id: u32, tribe: u32) -> CityReputationDonateReq {
        CityReputationDonateReq {
            donation_id,
            city_id: TRIBE_CITY,
            tribe_id: tribe,
            ..CityReputationDonateReq::default()
        }
    }

    /// `TRIBE_CITY`'s page opened, fruit for three donations held.
    fn donor() -> (Harness, Vec<u32>) {
        let mut harness = Harness::new();
        harness.give(FRUIT, DONATION_FRUIT * 3);
        let rows = drawn(&mut harness);

        (harness, rows)
    }

    fn tribe_exp(harness: &Harness) -> u32 {
        let tribes = harness.world.get::<Tribes>(harness.player).unwrap();
        tribes.0[&TribeId(TRIBE)].exp
    }

    #[test]
    fn the_info_draws_the_week_s_rows_once() {
        let mut harness = Harness::new();

        let first = info(&mut harness, TRIBE_CITY);
        let again = drawn(&mut harness);
        let elsewhere = info(&mut harness, CITY);
        let unknown = info(&mut harness, 99);

        assert_eq!(first.retcode, 0);
        assert_eq!(first.city_id, TRIBE_CITY);
        let ids: Vec<u32> = first
            .donation_list
            .iter()
            .map(|row| row.donation_id)
            .collect();
        assert_eq!(ids.len(), DONATIONS_PER_WEEK as usize);
        assert!(ids.is_sorted() && ids.windows(2).all(|pair| pair[0] != pair[1]));
        assert!(ids.iter().all(|id| DONATIONS.contains(id)));
        assert_eq!(again, ids);
        assert!(
            first
                .donation_list
                .iter()
                .all(|row| !row.is_finished && row.tribe_id == 0)
        );
        assert!(first.next_refresh_time > 0);
        assert_eq!(elsewhere.donation_list.len(), 1);
        assert_eq!(unknown.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn every_row_of_the_city_is_drawn_and_none_is_listed_every_week() {
        let mut harness = Harness::new();
        let start = harness.world.resource::<WallClock>().now().0;
        let mut ever_drawn = BTreeSet::new();
        let mut weeks_without_first = 0;

        for week in 0..8 {
            harness.advance_to(start + week * 7 * 86_400_000);
            let ids = drawn(&mut harness);

            assert_eq!(ids.len(), DONATIONS_PER_WEEK as usize);
            if !ids.contains(&DONATIONS[0]) {
                weeks_without_first += 1;
            }
            ever_drawn.extend(ids);
        }

        assert_eq!(ever_drawn, BTreeSet::from(DONATIONS));
        assert!(weeks_without_first > 0);
    }

    #[test]
    fn the_week_s_count_falls_back_to_every_row() {
        let row = ConstValueRow {
            name: REPUTATION_PARAM_V2.to_owned(),
            value: vec!["3".to_owned()],
        };
        let set = ConstValues::from_rows("consts", vec![row]).unwrap();
        let missing = ConstValues::from_rows("consts", Vec::new()).unwrap();

        assert_eq!(per_week(&set), 3);
        assert_eq!(per_week(&missing), usize::MAX);
    }

    #[test]
    fn donating_pays_the_cost_and_the_tribe_reward() {
        let (mut harness, rows) = donor();
        let (exp, gems, fruit) = (
            tribe_exp(&harness),
            harness.count(GEM),
            harness.count(FRUIT),
        );

        let rsp = harness.call(on_donate, donate_req(rows[0], TRIBE));
        let page = info(&mut harness, TRIBE_CITY).donation_list;

        assert_eq!(rsp.retcode, 0);
        assert_eq!(
            (rsp.donation_id, rsp.tribe_id, rsp.city_id),
            (rows[0], TRIBE, TRIBE_CITY)
        );
        assert_eq!(harness.count(FRUIT), fruit - DONATION_FRUIT);
        assert_eq!(tribe_exp(&harness), exp + DONATION_EXP);
        assert_eq!(harness.count(GEM), gems + DONATION_GEMS);
        assert!(page[0].is_finished);
        assert_eq!(page[0].tribe_id, TRIBE);
        assert!(!page[1].is_finished);
    }

    #[test]
    fn a_donated_row_or_the_limit_refuses_another_donation() {
        let (mut harness, rows) = donor();
        harness.call(on_donate, donate_req(rows[0], TRIBE));

        let twice = harness.call(on_donate, donate_req(rows[0], TRIBE));
        let second = harness.call(on_donate, donate_req(rows[1], TRIBE));
        let past_limit = harness.call(on_donate, donate_req(rows[0], TRIBE));

        assert_eq!(twice.retcode, Retcode::CITY_REPUTATION_DONATION_FINISHED.0);
        assert_eq!(second.retcode, 0);
        assert_eq!(
            past_limit.retcode,
            Retcode::CITY_REPUTATION_DONATION_LIMIT.0
        );
        assert_eq!(harness.count(FRUIT), DONATION_FRUIT);
    }

    #[test]
    fn a_donation_needs_a_drawn_row_an_open_tribe_and_its_items() {
        let (mut harness, rows) = donor();
        let undrawn = DONATIONS.into_iter().find(|id| !rows.contains(id)).unwrap();

        let not_drawn = harness.call(on_donate, donate_req(undrawn, TRIBE));
        let other_city = harness.call(on_donate, donate_req(DONATION_ELSEWHERE, TRIBE));
        let closed = harness.call(on_donate, donate_req(rows[0], TRIBE_CLOSED));
        let unknown_tribe = harness.call(on_donate, donate_req(rows[0], 99));
        let rich = harness.count(FRUIT);
        let mut poor = Harness::new();
        let poor_rows = drawn(&mut poor);
        let broke = poor.call(on_donate, donate_req(poor_rows[0], TRIBE));

        let missing = Retcode::CITY_REPUTATION_NO_THE_DONATION.0;
        assert_eq!(not_drawn.retcode, missing);
        assert_eq!(other_city.retcode, missing);
        assert_eq!(closed.retcode, Retcode::TRIBAL_REPUTATION_NOT_OPEN.0);
        assert_eq!(unknown_tribe.retcode, Retcode::FAIL.0);
        assert_eq!(rich, DONATION_FRUIT * 3);
        assert_eq!(broke.retcode, Retcode::ITEM_COUNT_NOT_ENOUGH.0);
        let slots = poor.world.get::<NatlanDonations>(poor.player).unwrap();
        assert!(slots.slots.iter().all(|slot| slot.tribe.is_none()));
    }

    #[test]
    fn a_new_week_redraws_the_rows() {
        let (mut harness, rows) = donor();
        harness.call(on_donate, donate_req(rows[0], TRIBE));
        let now = harness.world.resource::<WallClock>().now();

        harness.advance_to(now.0 + 7 * 86_400_000);
        let page = info(&mut harness, TRIBE_CITY).donation_list;

        assert_eq!(page.len(), DONATIONS_PER_WEEK as usize);
        assert!(page.iter().all(|row| !row.is_finished && row.tribe_id == 0));
        let record = harness
            .world
            .get::<NatlanDonations>(harness.player)
            .unwrap();
        assert!(u64::from(record.last_refresh) * 1000 > now.0);
    }
}
