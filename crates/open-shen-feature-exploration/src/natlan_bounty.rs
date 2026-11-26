//! Natlan's bounties, post-3.4: the board, take and give up recovered from the 7.2 client.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_proto::game::{
    GetHuntingV2OfferReq, GetHuntingV2OfferRsp, HuntingOfferState, HuntingV2GiveUpReq,
    HuntingV2GiveUpRsp, HuntingV2OfferData, TakeHuntingV2OfferReq, TakeHuntingV2OfferRsp,
};
use open_shen_resources::{NatlanBountyRegionRow, ReputationEntrance};
use open_shen_types::{Retcode, UnixMillis};

use crate::tribal::{self, TribeId};
use crate::{CityId, daily, reputation};

/// Official `PlayerHuntingComp`'s shape: one bounty taken at a time, dropped each new week.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct NatlanBounties {
    pub taken: Option<TakenBounty>,
    pub last_refresh: u32,
}

/// A `HuntingV2Region` id and the tribe the bounty was taken for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TakenBounty {
    pub region: u32,
    pub tribe: TribeId,
}

pub(crate) fn on_login(world: &mut World, player: Entity) {
    try_refresh(world, player);
}

/// Official `refreshAll`'s week: a new one drops the taken bounty.
fn try_refresh(world: &mut World, player: Entity) {
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let mut record = world
        .get::<NatlanBounties>(player)
        .cloned()
        .unwrap_or_default();
    let last = UnixMillis(u64::from(record.last_refresh) * 1000);
    if daily::new_week(last, now, rules) {
        record = NatlanBounties {
            taken: None,
            last_refresh: u32::try_from(now.0 / 1000).unwrap_or(u32::MAX),
        };
    }

    world.entity_mut(player).insert(record);
}

fn city_regions(world: &World, city: CityId) -> Vec<NatlanBountyRegionRow> {
    let data = world.resource::<GameData>().0.clone();
    let regions = data.exploration().natlan_bounty_regions.iter();
    regions
        .filter(|row| row.city_id == city.0)
        .cloned()
        .collect()
}

fn offer_data(row: &NatlanBountyRegionRow, taken: Option<TakenBounty>) -> HuntingV2OfferData {
    let taken = taken.filter(|bounty| bounty.region == row.id);
    let state = match taken {
        Some(_) => HuntingOfferState::STARTED,
        None => HuntingOfferState::UNSTARTED,
    };
    HuntingV2OfferData {
        bundle_id: row.bundle_ids.first().copied().unwrap_or(0),
        tribe_id: taken.map_or(0, |bounty| bounty.tribe.0),
        region_id: row.id,
        state,
        ..HuntingV2OfferData::default()
    }
}

pub(crate) fn on_get_offer(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetHuntingV2OfferReq,
) -> GetHuntingV2OfferRsp {
    let mut rsp = GetHuntingV2OfferRsp {
        city_id: req.city_id,
        ..GetHuntingV2OfferRsp::default()
    };
    let regions = city_regions(world, CityId(req.city_id));
    if regions.is_empty() {
        rsp.retcode = Retcode::FAIL.0;
        return rsp;
    }

    try_refresh(world, ctx.player);

    let taken = world
        .get::<NatlanBounties>(ctx.player)
        .and_then(|record| record.taken);
    rsp.offer_list = regions.iter().map(|row| offer_data(row, taken)).collect();

    let rules = *world.resource::<DailyRules>();
    let next = daily::next_week_start(world.resource::<WallClock>().now(), rules);
    rsp.next_refresh_time = u32::try_from(next.0 / 1000).unwrap_or(u32::MAX);

    rsp
}

/// Official `takeHuntingOffer`'s checks, read onto the tribe's hunter page.
fn take(
    world: &mut World,
    player: Entity,
    city: CityId,
    region: u32,
    tribe: TribeId,
) -> Result<(), Retcode> {
    if !reputation::in_own_world(world, player) {
        return Err(Retcode::FAIL);
    }
    if !city_regions(world, city).iter().any(|row| row.id == region) {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let tribe_row = data.exploration().tribes.get(tribe.0);
    if tribe_row.is_none_or(|row| row.city_id != city.0) {
        return Err(Retcode::FAIL);
    }
    tribal::check_open(world, player, tribe)?;
    if !tribal::is_entrance_open(world, player, tribe, ReputationEntrance::Hunter) {
        return Err(Retcode::CITY_REPUTATION_ENTRANCE_NOT_OPEN);
    }

    try_refresh(world, player);
    let mut record = world
        .get::<NatlanBounties>(player)
        .cloned()
        .unwrap_or_default();
    if record.taken.is_some_and(|bounty| bounty.region == region) {
        return Err(Retcode::HUNTING_CANNOT_TAKE_TWICE);
    }
    record.taken = Some(TakenBounty { region, tribe });
    world.entity_mut(player).insert(record);

    Ok(())
}

pub(crate) fn on_take_offer(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeHuntingV2OfferReq,
) -> TakeHuntingV2OfferRsp {
    let city = CityId(req.city_id);
    let result = take(
        world,
        ctx.player,
        city,
        req.region_id,
        TribeId(req.tribe_id),
    );
    TakeHuntingV2OfferRsp {
        tribe_id: req.tribe_id,
        city_id: req.city_id,
        region_id: req.region_id,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..TakeHuntingV2OfferRsp::default()
    }
}

fn give_up(world: &mut World, player: Entity, region: u32) -> Result<(), Retcode> {
    let mut record = world
        .get::<NatlanBounties>(player)
        .cloned()
        .unwrap_or_default();
    if !record.taken.is_some_and(|bounty| bounty.region == region) {
        return Err(Retcode::HUNTING_NOT_TAKE_OFFER);
    }

    record.taken = None;
    world.entity_mut(player).insert(record);

    Ok(())
}

pub(crate) fn on_give_up(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HuntingV2GiveUpReq,
) -> HuntingV2GiveUpRsp {
    let result = give_up(world, ctx.player, req.region_id);
    HuntingV2GiveUpRsp {
        region_id: req.region_id,
        city_id: req.city_id,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..HuntingV2GiveUpRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn take_req(region: u32, tribe: u32) -> TakeHuntingV2OfferReq {
        TakeHuntingV2OfferReq {
            region_id: region,
            tribe_id: tribe,
            city_id: TRIBE_CITY,
            ..TakeHuntingV2OfferReq::default()
        }
    }

    fn board(harness: &mut Harness) -> GetHuntingV2OfferRsp {
        let req = GetHuntingV2OfferReq {
            city_id: TRIBE_CITY,
            ..GetHuntingV2OfferReq::default()
        };

        harness.call(on_get_offer, req)
    }

    /// `TRIBE` at level 1, its hunter page open.
    fn hunter() -> Harness {
        let mut harness = Harness::new();
        let player = harness.player;
        tribal::add_exp(&mut harness.world, player, TribeId(TRIBE), 100);

        harness
    }

    #[test]
    fn the_board_offers_each_region_of_the_city_with_its_bundle() {
        let mut harness = hunter();

        let rsp = board(&mut harness);
        let elsewhere = harness.call(
            on_get_offer,
            GetHuntingV2OfferReq {
                city_id: CITY,
                ..GetHuntingV2OfferReq::default()
            },
        );

        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.city_id, TRIBE_CITY);
        let offers: Vec<_> = rsp
            .offer_list
            .iter()
            .map(|offer| {
                (
                    offer.region_id,
                    offer.bundle_id,
                    offer.state,
                    offer.tribe_id,
                )
            })
            .collect();
        let unstarted = HuntingOfferState::UNSTARTED;
        assert_eq!(
            offers,
            [
                (NATLAN_REGION, NATLAN_BUNDLE, unstarted, 0),
                (NATLAN_REGION_2, NATLAN_BUNDLE_2, unstarted, 0),
            ]
        );
        assert!(rsp.next_refresh_time > 0);
        assert_eq!(elsewhere.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn taking_a_bounty_starts_it_under_the_tribe() {
        let mut harness = hunter();

        let rsp = harness.call(on_take_offer, take_req(NATLAN_REGION, TRIBE));
        let offers = board(&mut harness).offer_list;

        assert_eq!(rsp.retcode, 0);
        assert_eq!(
            (rsp.region_id, rsp.tribe_id, rsp.city_id),
            (NATLAN_REGION, TRIBE, TRIBE_CITY)
        );
        assert_eq!(offers[0].state, HuntingOfferState::STARTED);
        assert_eq!(offers[0].tribe_id, TRIBE);
        assert_eq!(offers[1].state, HuntingOfferState::UNSTARTED);
    }

    #[test]
    fn a_closed_tribe_or_hunter_entrance_refuses_the_take() {
        let mut harness = Harness::new();

        let below_level = harness.call(on_take_offer, take_req(NATLAN_REGION, TRIBE));
        let closed = harness.call(on_take_offer, take_req(NATLAN_REGION, TRIBE_CLOSED));
        let unknown = harness.call(on_take_offer, take_req(999, TRIBE));

        let entrance = Retcode::CITY_REPUTATION_ENTRANCE_NOT_OPEN.0;
        assert_eq!(below_level.retcode, entrance);
        assert_eq!(closed.retcode, Retcode::TRIBAL_REPUTATION_NOT_OPEN.0);
        assert_eq!(unknown.retcode, Retcode::FAIL.0);
        assert!(
            harness
                .world
                .get::<NatlanBounties>(harness.player)
                .unwrap()
                .taken
                .is_none()
        );
    }

    #[test]
    fn taking_the_same_bounty_twice_is_refused() {
        let mut harness = hunter();
        harness.call(on_take_offer, take_req(NATLAN_REGION, TRIBE));

        let again = harness.call(on_take_offer, take_req(NATLAN_REGION, TRIBE));
        let other = harness.call(on_take_offer, take_req(NATLAN_REGION_2, TRIBE));

        assert_eq!(again.retcode, Retcode::HUNTING_CANNOT_TAKE_TWICE.0);
        assert_eq!(other.retcode, 0);
        let taken = harness
            .world
            .get::<NatlanBounties>(harness.player)
            .unwrap()
            .taken;
        assert_eq!(taken.map(|bounty| bounty.region), Some(NATLAN_REGION_2));
    }

    #[test]
    fn giving_up_needs_the_taken_region() {
        let mut harness = hunter();
        harness.call(on_take_offer, take_req(NATLAN_REGION, TRIBE));
        let give_up = |region| HuntingV2GiveUpReq {
            city_id: TRIBE_CITY,
            region_id: region,
            ..HuntingV2GiveUpReq::default()
        };

        let wrong = harness.call(on_give_up, give_up(NATLAN_REGION_2));
        let right = harness.call(on_give_up, give_up(NATLAN_REGION));
        let twice = harness.call(on_give_up, give_up(NATLAN_REGION));

        assert_eq!(wrong.retcode, Retcode::HUNTING_NOT_TAKE_OFFER.0);
        assert_eq!(right.retcode, 0);
        assert_eq!(
            (right.region_id, right.city_id),
            (NATLAN_REGION, TRIBE_CITY)
        );
        assert_eq!(twice.retcode, Retcode::HUNTING_NOT_TAKE_OFFER.0);
        let offers = board(&mut harness).offer_list;
        assert_eq!(offers[0].state, HuntingOfferState::UNSTARTED);
        assert_eq!(offers[0].tribe_id, 0);
    }

    #[test]
    fn a_new_week_drops_the_taken_bounty() {
        let mut harness = hunter();
        harness.call(on_take_offer, take_req(NATLAN_REGION, TRIBE));
        let now = harness.world.resource::<WallClock>().now();

        harness.relogin();
        let same_week = harness
            .world
            .get::<NatlanBounties>(harness.player)
            .unwrap()
            .taken;
        harness.advance_to(now.0 + 7 * 86_400_000);
        let offers = board(&mut harness).offer_list;

        assert!(same_week.is_some());
        assert_eq!(offers[0].state, HuntingOfferState::UNSTARTED);
        assert!(
            harness
                .world
                .get::<NatlanBounties>(harness.player)
                .unwrap()
                .taken
                .is_none()
        );
    }
}
