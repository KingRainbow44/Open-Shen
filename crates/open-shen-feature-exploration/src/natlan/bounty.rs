//! Natlan's bounties, post-3.4: the board, take and give up recovered from the 7.2 client.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::ActionReason;
use open_shen_proto::game::{
    ActionReasonType, GetHuntingV2OfferReq, GetHuntingV2OfferRsp, HuntingOfferState,
    HuntingV2FailNotify, HuntingV2FailReason, HuntingV2GiveUpReq, HuntingV2GiveUpRsp,
    HuntingV2OfferBrief, HuntingV2OfferData, HuntingV2OfferUpdateNotify,
    HuntingV2SelectDifficultyReq, HuntingV2SelectDifficultyRsp, HuntingV2StartNotify,
    HuntingV2SuccessNotify, TakeHuntingV2OfferReq, TakeHuntingV2OfferRsp,
};
use open_shen_resources::{
    ConstValues, ExplorationTables, NatlanBountyBundleRow, NatlanBountyMonsterRow,
    NatlanBountyRegionRow, ReputationEntrance,
};
use open_shen_types::{GroupId, Retcode, UnixMillis, Vec3};
use tracing::warn;

use crate::city::reputation::request::REPUTATION_PARAM;
use crate::events::NatlanBountyMonster;
use crate::natlan::tribal::{self, TribeId};
use crate::open_world::blossom::revise_level;
use crate::{CityId, city::reputation, daily, reward, send_to};

/// Slot 0 is the week's donations, slot 1 the bounty week's cap, as 3.4's slot 1.
pub(crate) const REPUTATION_PARAM_V2: &str = "CONST_VALUE_CITY_REPUTATION_PARAM_V2";
/// 7.2's `ACTION_REASON_HUNTING_V2_OFFER_REWARD`, missing from the base enum.
const OFFER_REWARD: ActionReasonType = ActionReasonType(1189);

/// One bounty taken at a time, dropped each new week.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct NatlanBounties {
    pub taken: Option<TakenBounty>,
    pub last_refresh: u32,
    pub week_finished: u32,
}

/// A `HuntingV2Region` id and the tribe the bounty was taken for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TakenBounty {
    pub region: u32,
    pub tribe: TribeId,
}

/// Runtime only: a relog or a scene change ends the fight, as 3.4's begun chase.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NatlanFight {
    pub region: u32,
    /// The `HuntingV2Monster` row, the notifies' monster config id.
    pub monster: u32,
    pub fail_at: u32,
}

pub(crate) fn on_login(world: &mut World, player: Entity) {
    try_refresh(world, player);
}

/// A daily refresh into a new week fails a running fight at the rollover.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    if matches!(event.kind, PlayerEventKind::DailyRefresh { .. }) {
        try_refresh(world, event.player);
    }
}

/// A new week fails the fight and drops the taken bounty.
fn try_refresh(world: &mut World, player: Entity) {
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let mut record = world
        .get::<NatlanBounties>(player)
        .cloned()
        .unwrap_or_default();
    let last = UnixMillis(u64::from(record.last_refresh) * 1000);
    if daily::new_week(last, now, rules) {
        fail(world, player, HuntingV2FailReason::CROSS_WEEK);
        record = NatlanBounties {
            last_refresh: u32::try_from(now.0 / 1000).unwrap_or(u32::MAX),
            ..NatlanBounties::default()
        };
    }

    world.entity_mut(player).insert(record);
}

fn weekly_cap(consts: &ConstValues) -> u32 {
    if let Some(cap) = consts.u32_at(REPUTATION_PARAM_V2, 1) {
        return cap;
    }

    let cap = consts.u32_at(REPUTATION_PARAM, 1);
    warn!("{REPUTATION_PARAM_V2} has no slot 1, bounty cap {cap:?} from {REPUTATION_PARAM}");

    cap.unwrap_or(u32::MAX)
}

fn bounties(world: &World, player: Entity) -> NatlanBounties {
    world
        .get::<NatlanBounties>(player)
        .cloned()
        .unwrap_or_default()
}

fn now_secs(world: &World) -> u32 {
    u32::try_from(world.resource::<WallClock>().now().0 / 1000).unwrap_or(u32::MAX)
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

    let record = bounties(world, ctx.player);
    rsp.offer_list = regions
        .iter()
        .map(|row| offer_data(row, record.taken))
        .collect();
    rsp.cur_week_finished_count = record.week_finished;

    let rules = *world.resource::<DailyRules>();
    let next = daily::next_week_start(world.resource::<WallClock>().now(), rules);
    rsp.next_refresh_time = u32::try_from(next.0 / 1000).unwrap_or(u32::MAX);

    rsp
}

/// Takes the region's bounty for the tribe, after the checks of the tribe's hunter page.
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
    let record = bounties(world, player);
    if record.taken.is_some_and(|bounty| bounty.region == region) {
        return Err(Retcode::HUNTING_CANNOT_TAKE_TWICE);
    }

    if record.week_finished >= weekly_cap(&data.item().const_values) {
        return Err(Retcode::HUNTING_ALREADY_FINISH_OFFER_LIMIT);
    }

    fail(world, player, HuntingV2FailReason::GIVEUP);
    let mut record = bounties(world, player);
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

/// A running fight fails with the give-up, which drops the bounty as well.
fn give_up(world: &mut World, player: Entity, region: u32) -> Result<(), Retcode> {
    let mut record = bounties(world, player);
    if !record.taken.is_some_and(|bounty| bounty.region == region) {
        return Err(Retcode::HUNTING_NOT_TAKE_OFFER);
    }

    record.taken = None;
    world.entity_mut(player).insert(record);
    fail(world, player, HuntingV2FailReason::GIVEUP);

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

/// The 7.2 difficulty pick at the region's board.
///
/// Checks run in the order of taking a bounty.
fn select_difficulty(
    world: &mut World,
    player: Entity,
    group: GroupId,
    difficulty: u32,
) -> Result<(), Retcode> {
    if !reputation::in_own_world(world, player) {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let mut regions = tables.natlan_bounty_regions.iter();
    let region = regions
        .find(|row| row.group_id == group)
        .ok_or(Retcode::FAIL)?;

    check_taken_and_free(world, player, region, &data.item().const_values)?;

    let (bundle, row) = bundle_and_monster(tables, region, difficulty)?;
    start(world, player, region, bundle, row);

    Ok(())
}

/// Refuses unless the player took the region's bounty, has no fight yet and is under the cap.
fn check_taken_and_free(
    world: &mut World,
    player: Entity,
    region: &NatlanBountyRegionRow,
    consts: &ConstValues,
) -> Result<(), Retcode> {
    try_refresh(world, player);
    let record = bounties(world, player);
    if !record
        .taken
        .is_some_and(|bounty| bounty.region == region.id)
    {
        return Err(Retcode::HUNTING_NOT_TAKE_OFFER);
    }

    if world.get::<NatlanFight>(player).is_some() {
        return Err(Retcode::FAIL);
    }

    if record.week_finished >= weekly_cap(consts) {
        return Err(Retcode::HUNTING_ALREADY_FINISH_OFFER_LIMIT);
    }

    Ok(())
}

/// The region's bundle and its monster row at the difficulty.
fn bundle_and_monster<'a>(
    tables: &'a ExplorationTables,
    region: &NatlanBountyRegionRow,
    difficulty: u32,
) -> Result<(&'a NatlanBountyBundleRow, &'a NatlanBountyMonsterRow), Retcode> {
    let bundle_id = region.bundle_ids.first().copied().unwrap_or(0);
    let bundle = tables
        .natlan_bounty_bundles
        .get(bundle_id)
        .ok_or(Retcode::FAIL)?;
    let mut monsters = tables.natlan_bounty_monsters.iter();
    let row = monsters
        .find(|row| row.bundle_id == bundle_id && row.difficulty.code() == Some(difficulty))
        .ok_or(Retcode::FAIL)?;

    Ok((bundle, row))
}

/// Starts the fight and spawns the bounty monster.
///
/// Its level is the row's plus the revise level at the owner's world level.
fn start(
    world: &mut World,
    player: Entity,
    region: &NatlanBountyRegionRow,
    bundle: &NatlanBountyBundleRow,
    row: &NatlanBountyMonsterRow,
) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let world_level = world.get::<WorldLevel>(player).map_or(0, |level| level.0);
    let level = row.level + revise_level(data.exploration(), row.revise_level_id, world_level);
    let [x, y, z] = region.center_pos_list[..] else {
        return;
    };

    let fight = NatlanFight {
        region: region.id,
        monster: row.id,
        fail_at: now_secs(world).saturating_add(row.limit_time),
    };
    world.entity_mut(player).insert(fight);
    arm_fail_timer(world, player, fight.fail_at);

    let notify = HuntingV2StartNotify {
        fail_time: fight.fail_at,
        region_id: region.id,
        monster_config_id: row.id,
        ..HuntingV2StartNotify::default()
    };
    send_to(world, player, notify);

    let affixes = bundle.affixes.iter().chain(&row.affixes).copied().collect();
    let spawn = NatlanBountyMonster::Spawn {
        uid,
        monster_id: bundle.monster_id,
        level,
        world_level,
        affixes,
        pos: Vec3::new(x, y, z),
    };
    request(world, spawn);
}

fn arm_fail_timer(world: &mut World, player: Entity, fail_at: u32) {
    let fail = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_secs(u64::from(fail_at.saturating_sub(now_secs(world)))),
        repeat: Repeat::Once,
        owner: player,
        callback: on_fail_time,
        payload: u64::from(fail_at),
    };
    let _ = schedule(world, fail);
}

/// A stale timer of an earlier fight finds another `fail_at`.
fn on_fail_time(world: &mut World, fired: Fired) {
    let due = world
        .get::<NatlanFight>(fired.owner)
        .is_some_and(|fight| u64::from(fight.fail_at) == fired.payload);
    if due {
        fail(world, fired.owner, HuntingV2FailReason::TIMEOUT);
    }
}

pub(crate) fn on_select_difficulty(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HuntingV2SelectDifficultyReq,
) -> HuntingV2SelectDifficultyRsp {
    let result = select_difficulty(
        world,
        ctx.player,
        GroupId(req.group_id),
        req.difficulty_level,
    );
    HuntingV2SelectDifficultyRsp {
        group_id: req.group_id,
        difficulty_level: req.difficulty_level,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..HuntingV2SelectDifficultyRsp::default()
    }
}

/// The seam's feed for the spawned bounty monster's death: the bounty succeeds.
pub fn on_monster_killed(world: &mut World, owner: Entity) {
    let Some(fight) = world.get::<NatlanFight>(owner).copied() else {
        return;
    };

    world.entity_mut(owner).remove::<NatlanFight>();

    let mut record = bounties(world, owner);
    let tribe = record.taken.take().map(|bounty| bounty.tribe);
    record.week_finished += 1;
    world.entity_mut(owner).insert(record);

    let notify = HuntingV2SuccessNotify {
        region_id: fight.region,
        monster_config_id: fight.monster,
        ..HuntingV2SuccessNotify::default()
    };
    send_to(world, owner, notify);

    if let Some(tribe) = tribe {
        pay_win(world, owner, tribe, fight.monster);
    }

    notify_offers(world, owner, fight.region);
}

/// The tribe's reward for the row's difficulty.
///
/// A missing one pays nothing.
fn pay_win(world: &mut World, player: Entity, tribe: TribeId, monster: u32) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let difficulty = tables
        .natlan_bounty_monsters
        .get(monster)
        .and_then(|row| row.difficulty.code());
    let reward_id = tables.tribes.get(tribe.0).and_then(|row| {
        let index = difficulty? as usize;
        row.bounty_reward_ids.get(index).copied()
    });
    let Some(reward_id) = reward_id.filter(|id| id.0 != 0) else {
        return;
    };

    reward::grant(world, player, reward_id, ActionReason::new(OFFER_REWARD));
}

/// Resends the region's city board after the reward.
fn notify_offers(world: &mut World, player: Entity, region: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(city) = data.exploration().natlan_bounty_regions.get(region) else {
        return;
    };

    let offers = city_regions(world, CityId(city.city_id))
        .iter()
        .map(|row| HuntingV2OfferBrief {
            region_id: row.id,
            bundle_id: row.bundle_ids.first().copied().unwrap_or(0),
            ..HuntingV2OfferBrief::default()
        })
        .collect();
    let notify = HuntingV2OfferUpdateNotify {
        offer_list: offers,
        ..HuntingV2OfferUpdateNotify::default()
    };

    send_to(world, player, notify);
}

/// A running fight fails when the player leaves the scene.
pub fn on_left_scene(world: &mut World, player: Entity) {
    fail(world, player, HuntingV2FailReason::LEAVE_SCENE);
}

/// A running fight fails on logout, as leaving the scene does.
pub(crate) fn on_leaving(world: &mut World, player: Entity) {
    fail(world, player, HuntingV2FailReason::LEAVE_SCENE);
}

/// Ends the fight: the monster goes and the taken bounty drops.
fn fail(world: &mut World, player: Entity, reason: HuntingV2FailReason) {
    let Some(fight) = world.get::<NatlanFight>(player).copied() else {
        return;
    };
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    world.entity_mut(player).remove::<NatlanFight>();

    let mut record = bounties(world, player);
    record.taken = None;
    world.entity_mut(player).insert(record);

    request(world, NatlanBountyMonster::Remove { uid });

    let notify = HuntingV2FailNotify {
        region_id: fight.region,
        monster_config_id: fight.monster,
        reason,
        ..HuntingV2FailNotify::default()
    };

    send_to(world, player, notify);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_resources::{ConstValueRow, ConstValues};

    use super::*;
    use crate::natlan::tribal::Tribes;
    use crate::testing::*;

    fn of<M: TryFrom<Packet>>(packets: &[Packet]) -> Vec<M> {
        packets
            .iter()
            .filter_map(|packet| M::try_from(packet.clone()).ok())
            .collect()
    }

    fn pick(
        harness: &mut Harness,
        group: GroupId,
        difficulty: u32,
    ) -> HuntingV2SelectDifficultyRsp {
        let req = HuntingV2SelectDifficultyReq {
            group_id: group.0,
            difficulty_level: difficulty,
            ..HuntingV2SelectDifficultyReq::default()
        };

        harness.call(on_select_difficulty, req)
    }

    /// `hunter` with `NATLAN_REGION` taken and its hard fight started, the sent packets dropped.
    fn fighting() -> Harness {
        let mut harness = hunter();
        harness.call(on_take_offer, take_req(NATLAN_REGION, TRIBE));
        pick(&mut harness, NATLAN_GROUP, HARD);
        harness.settle();
        harness.sent();

        harness
    }

    const HARD: u32 = 2;

    fn bounties_of(harness: &Harness) -> NatlanBounties {
        harness
            .world
            .get::<NatlanBounties>(harness.player)
            .cloned()
            .unwrap()
    }

    fn tribe_exp(harness: &Harness) -> u32 {
        let tribes = harness.world.get::<Tribes>(harness.player).unwrap();
        tribes.0[&TribeId(TRIBE)].exp
    }

    fn fails(packets: &[Packet]) -> Vec<(u32, u32, HuntingV2FailReason)> {
        of::<HuntingV2FailNotify>(packets)
            .into_iter()
            .map(|notify| (notify.region_id, notify.monster_config_id, notify.reason))
            .collect()
    }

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
            GetHuntingV2OfferReq { city_id: CITY, ..GetHuntingV2OfferReq::default() },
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

    #[test]
    fn picking_a_difficulty_starts_the_fight_with_its_row() {
        let mut harness = hunter();
        harness.call(on_take_offer, take_req(NATLAN_REGION, TRIBE));
        let now = now_secs(&harness.world);

        let rsp = pick(&mut harness, NATLAN_GROUP, HARD);
        harness.settle();
        let sent = harness.sent();

        assert_eq!(rsp.retcode, 0);
        assert_eq!((rsp.group_id, rsp.difficulty_level), (NATLAN_GROUP.0, HARD));
        let starts: Vec<_> = of::<HuntingV2StartNotify>(&sent)
            .into_iter()
            .map(|notify| (notify.fail_time, notify.region_id, notify.monster_config_id))
            .collect();
        assert_eq!(
            starts,
            [(now + NATLAN_LIMIT_SECS, NATLAN_REGION, NATLAN_HARD)]
        );
        let mut affixes = NATLAN_BUNDLE_AFFIXES.to_vec();
        affixes.push(NATLAN_HARD_AFFIX);
        let spawn = NatlanBountyMonster::Spawn {
            uid: UID,
            monster_id: NATLAN_MONSTER,
            level: NATLAN_LEVEL + BLOSSOM_REVISE_LEVEL,
            world_level: 0,
            affixes,
            pos: NATLAN_CENTER,
        };
        assert_eq!(harness.intents_of::<NatlanBountyMonster>(), [spawn]);
        let fight = harness.world.get::<NatlanFight>(harness.player).copied();
        let expected = NatlanFight {
            region: NATLAN_REGION,
            monster: NATLAN_HARD,
            fail_at: now + NATLAN_LIMIT_SECS,
        };
        assert_eq!(fight, Some(expected));
    }

    #[test]
    fn the_spawn_carries_the_owner_s_world_level_for_the_seam_s_lift() {
        let mut harness = hunter();
        let player = harness.player;
        harness.world.entity_mut(player).insert(WorldLevel(8));
        harness.call(on_take_offer, take_req(NATLAN_REGION, TRIBE));

        pick(&mut harness, NATLAN_GROUP, HARD);
        harness.settle();

        let world_levels: Vec<_> = harness
            .intents_of::<NatlanBountyMonster>()
            .into_iter()
            .filter_map(|intent| match intent {
                NatlanBountyMonster::Spawn { world_level, .. } => Some(world_level),
                NatlanBountyMonster::Remove { .. } => None,
            })
            .collect();
        assert_eq!(world_levels, [8]);
    }

    #[test]
    fn the_pick_needs_the_taken_region_and_a_row_of_its_difficulty() {
        let mut harness = hunter();

        let untaken = pick(&mut harness, NATLAN_GROUP, HARD);
        harness.call(on_take_offer, take_req(NATLAN_REGION, TRIBE));
        let other_board = pick(&mut harness, NATLAN_GROUP_2, HARD);
        let unknown_group = pick(&mut harness, GroupId(1), HARD);
        let no_medium_row = pick(&mut harness, NATLAN_GROUP, 1);
        let started = pick(&mut harness, NATLAN_GROUP, HARD);
        let again = pick(&mut harness, NATLAN_GROUP, HARD);
        harness.settle();

        assert_eq!(untaken.retcode, Retcode::HUNTING_NOT_TAKE_OFFER.0);
        assert_eq!(other_board.retcode, Retcode::HUNTING_NOT_TAKE_OFFER.0);
        assert_eq!(unknown_group.retcode, Retcode::FAIL.0);
        assert_eq!(no_medium_row.retcode, Retcode::FAIL.0);
        assert_eq!(started.retcode, 0);
        assert_eq!(again.retcode, Retcode::FAIL.0);
        assert_eq!(harness.intents_of::<NatlanBountyMonster>().len(), 1);
    }

    #[test]
    fn killing_the_bounty_monster_pays_the_tribe_reward_once_and_counts_the_week() {
        let mut harness = fighting();
        let (exp, gems) = (tribe_exp(&harness), harness.count(GEM));

        on_monster_killed(&mut harness.world, harness.player);
        harness.settle();
        let sent = harness.sent();
        on_monster_killed(&mut harness.world, harness.player);
        harness.settle();
        let again = harness.sent();
        let board = board(&mut harness);

        let wins: Vec<_> = of::<HuntingV2SuccessNotify>(&sent)
            .into_iter()
            .map(|notify| (notify.region_id, notify.monster_config_id))
            .collect();
        assert_eq!(wins, [(NATLAN_REGION, NATLAN_HARD)]);
        assert_eq!(tribe_exp(&harness), exp + BOUNTY_HARD_EXP);
        assert_eq!(harness.count(GEM), gems + BOUNTY_HARD_GEMS);
        let updates = of::<HuntingV2OfferUpdateNotify>(&sent);
        let regions: Vec<_> = updates[0]
            .offer_list
            .iter()
            .map(|offer| (offer.region_id, offer.bundle_id, offer.tribe_id))
            .collect();
        let expected = [
            (NATLAN_REGION, NATLAN_BUNDLE, 0),
            (NATLAN_REGION_2, NATLAN_BUNDLE_2, 0),
        ];
        assert_eq!(regions, expected);
        assert!(again.is_empty());
        assert_eq!(bounties_of(&harness).taken, None);
        assert_eq!(bounties_of(&harness).week_finished, 1);
        assert_eq!(board.cur_week_finished_count, 1);
        assert!(harness.world.get::<NatlanFight>(harness.player).is_none());
    }

    #[test]
    fn the_fail_time_fails_the_fight_and_drops_the_bounty() {
        let mut harness = fighting();
        let now = harness.world.resource::<WallClock>().now().0;

        harness.advance_to(now + u64::from(NATLAN_LIMIT_SECS) * 1000);
        let sent = harness.sent();

        let timeout = HuntingV2FailReason::TIMEOUT;
        assert_eq!(fails(&sent), [(NATLAN_REGION, NATLAN_HARD, timeout)]);
        let remove = NatlanBountyMonster::Remove { uid: UID };
        assert_eq!(
            harness.intents_of::<NatlanBountyMonster>().last(),
            Some(&remove)
        );
        assert_eq!(bounties_of(&harness).taken, None);
        assert_eq!(bounties_of(&harness).week_finished, 0);
        assert!(harness.world.get::<NatlanFight>(harness.player).is_none());
    }

    #[test]
    fn giving_up_or_leaving_the_scene_fails_a_running_fight() {
        let mut harness = fighting();
        let give_up = HuntingV2GiveUpReq {
            city_id: TRIBE_CITY,
            region_id: NATLAN_REGION,
            ..HuntingV2GiveUpReq::default()
        };

        let rsp = harness.call(on_give_up, give_up);
        let given_up = harness.sent();
        harness.call(on_take_offer, take_req(NATLAN_REGION, TRIBE));
        pick(&mut harness, NATLAN_GROUP, HARD);
        harness.sent();
        on_left_scene(&mut harness.world, harness.player);
        let left = harness.sent();
        on_left_scene(&mut harness.world, harness.player);
        harness.settle();
        let idle = harness.sent();

        assert_eq!(rsp.retcode, 0);
        let giveup = HuntingV2FailReason::GIVEUP;
        assert_eq!(fails(&given_up), [(NATLAN_REGION, NATLAN_HARD, giveup)]);
        let leave = HuntingV2FailReason::LEAVE_SCENE;
        assert_eq!(fails(&left), [(NATLAN_REGION, NATLAN_HARD, leave)]);
        assert!(fails(&idle).is_empty());
        assert_eq!(bounties_of(&harness).taken, None);
        let removes = harness
            .intents_of::<NatlanBountyMonster>()
            .into_iter()
            .filter(|intent| matches!(intent, NatlanBountyMonster::Remove { .. }));
        assert_eq!(removes.count(), 2);
    }

    #[test]
    fn a_new_week_fails_a_running_fight_at_the_rollover() {
        let mut harness = hunter();
        let rules = *harness.world.resource::<DailyRules>();
        let week = daily::next_week_start(harness.world.resource::<WallClock>().now(), rules);
        harness.advance_to(week.0 - 60_000);
        harness.call(on_take_offer, take_req(NATLAN_REGION, TRIBE));
        pick(&mut harness, NATLAN_GROUP, HARD);
        harness.settle();
        harness.sent();

        harness.advance_to(week.0 + 1000);
        let sent = harness.sent();
        on_monster_killed(&mut harness.world, harness.player);

        let cross_week = HuntingV2FailReason::CROSS_WEEK;
        assert_eq!(fails(&sent), [(NATLAN_REGION, NATLAN_HARD, cross_week)]);
        assert!(harness.world.get::<NatlanFight>(harness.player).is_none());
        assert_eq!(bounties_of(&harness).taken, None);
        assert_eq!(bounties_of(&harness).week_finished, 0);
    }

    #[test]
    fn the_weekly_cap_falls_back_to_3_4_s_bounty_cap_then_to_none() {
        let row = |name: &str, cap: &str| ConstValueRow {
            name: name.to_owned(),
            value: vec!["12".to_owned(), cap.to_owned()],
        };
        let consts = |rows| ConstValues::from_rows("consts", rows).unwrap();

        let both = consts(vec![
            row(REPUTATION_PARAM_V2, "1"),
            row(REPUTATION_PARAM, "3"),
        ]);
        let only_3_4 = consts(vec![row(REPUTATION_PARAM, "3")]);
        let neither = consts(Vec::new());

        assert_eq!(weekly_cap(&both), 1);
        assert_eq!(weekly_cap(&only_3_4), 3);
        assert_eq!(weekly_cap(&neither), u32::MAX);
    }

    #[test]
    fn the_weekly_cap_refuses_the_take() {
        let mut harness = fighting();
        on_monster_killed(&mut harness.world, harness.player);
        let now = harness.world.resource::<WallClock>().now().0;

        let capped = harness.call(on_take_offer, take_req(NATLAN_REGION_2, TRIBE));
        harness.advance_to(now + 7 * 86_400_000);
        let next_week = harness.call(on_take_offer, take_req(NATLAN_REGION_2, TRIBE));

        assert_eq!(
            capped.retcode,
            Retcode::HUNTING_ALREADY_FINISH_OFFER_LIMIT.0
        );
        assert_eq!(next_week.retcode, 0);
        assert_eq!(bounties_of(&harness).week_finished, 0);
    }
}
