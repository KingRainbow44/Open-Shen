//! Bounties: weekly offers and the clue chase.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::ActionReason;
use open_shen_proto::game::{
    ActionReasonType, GetCityHuntingOfferReq, GetCityHuntingOfferRsp, GetHuntingOfferRewardReq,
    GetHuntingOfferRewardRsp, HuntingFailNotify, HuntingGiveUpReq, HuntingGiveUpRsp,
    HuntingOfferData, HuntingOfferState, HuntingOngoingNotify, HuntingPair as PairProto,
    HuntingRevealClueNotify, HuntingRevealFinalNotify, HuntingStartNotify, HuntingSuccessNotify,
    TakeHuntingOfferReq, TakeHuntingOfferRsp, Vector,
};
use open_shen_resources::{
    ExplorationTables, HuntingClueGatherRow, HuntingClueMonsterRow, HuntingDifficulty,
    HuntingFinishType, HuntingPointType, HuntingPosType, HuntingRefreshCond,
    HuntingRefreshCondType, ReputationEntrance, ResourcePack,
};
use open_shen_types::{
    ConfigId, GroupId, ItemLimitType, MonsterId, Retcode, RewardId, UnixMillis, Vec3,
};

use crate::city::reputation::request::REPUTATION_PARAM;
use crate::events::groups::GroupRequest;
use crate::events::{
    AbilityChange, HuntingAbilityGroup, HuntingOutcome, HuntingSettled, NotifyHuntingFinal,
};
use crate::open_world::blossom::revise_level;
use crate::reward::RewardPlan;
use crate::{CityId, city::reputation, daily, reward, send_to};

/// Slots 0 to 2 are the clue and final groups' revise levels by difficulty.
const REVISE_LEVEL_PARAM: &str = "CONST_VALUE_HUNTING_REVISE_LEVEL";
/// How often the chase polls the avatar's distance to the region.
const AREA_CHECK: Duration = Duration::from_secs(1);
/// The sector's angle, read here as the whole sector's width.
const CLUE_SECTOR_DEGREES: f32 = 60.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HuntingPair {
    pub refresh_id: u32,
    pub monster: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OfferState {
    #[default]
    Unstarted,
    Started,
    Succeeded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HuntingOffer {
    pub pair: HuntingPair,
    pub city: CityId,
    pub difficulty: HuntingDifficulty,
    pub state: OfferState,
}

/// The saved part of the hunting record.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Hunting {
    pub offers: Vec<HuntingOffer>,
    /// Claimed this week, counted against the weekly cap.
    pub week_finished: Vec<HuntingPair>,
    pub last_refresh: u32,
    pub week_refresh_ids: BTreeSet<u32>,
    pub week_monsters: BTreeSet<u32>,
    pub new_hunting: bool,
}

/// Runtime only: a relog restarts the chase from entering the region.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct OngoingHunt {
    pub pair: HuntingPair,
    pub city: CityId,
    pub started: bool,
    pub finished: bool,
    pub fail_at: u32,
    pub loaded_group: Option<GroupId>,
    /// What the loaded group's script spawns: a clue set, or the bounty's config id.
    pub ref_index: u32,
    pub clues_done: u32,
    pub chosen: BTreeSet<GroupId>,
    pub destination: Option<GroupId>,
    /// The region poll, live only while the chase waits for the avatar.
    pub area_check: Option<TimerId>,
}

/// The world's answers, installed by the seam.
#[derive(Resource, Clone, Copy)]
pub struct HuntingReads {
    /// The owner's current avatar in their own big world, `None` anywhere else.
    pub avatar_pos: fn(&World, Entity) -> Option<Vec3>,
    /// A group's place from its script.
    pub group_pos: fn(&World, GroupId) -> Option<Vec3>,
    /// The owner's game hour.
    pub game_hour: fn(&World, Entity) -> Option<u32>,
    /// The climate type where the owner stands.
    pub weather: fn(&World, Entity) -> Option<u32>,
}

/// A new week fails any chase and redraws every city's three offers.
pub(crate) fn try_refresh(world: &mut World, player: Entity) {
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let mut record = world.get::<Hunting>(player).cloned().unwrap_or_default();
    let last = UnixMillis(u64::from(record.last_refresh) * 1000);

    if daily::new_week(last, now, rules) {
        terminate(world, player, Terminate::Fail);
        record = Hunting {
            last_refresh: u32::try_from(now.0 / 1000).unwrap_or(u32::MAX),
            new_hunting: true,
            ..Hunting::default()
        };
    }

    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let cities: BTreeSet<u32> = tables
        .hunting_refreshes
        .iter()
        .map(|row| row.city_id)
        .collect();
    for city in cities.into_iter().map(CityId) {
        if !record.offers.iter().any(|offer| offer.city == city) {
            draw_city(world, tables, &mut record, city);
        }
    }

    world.entity_mut(player).insert(record);
}

/// One offer per difficulty.
///
/// A city missing one of them offers nothing.
fn draw_city(world: &mut World, tables: &ExplorationTables, record: &mut Hunting, city: CityId) {
    let mut drawn = Vec::new();
    for difficulty in HuntingDifficulty::ALL {
        let Some(offer) = draw_offer(world, tables, record, city, difficulty) else {
            return;
        };
        drawn.push(offer);
    }

    record.offers.extend(drawn);
}

/// Draws the city's offer of a difficulty, preferring ids not used this week.
fn draw_offer(
    world: &mut World,
    tables: &ExplorationTables,
    record: &Hunting,
    city: CityId,
    difficulty: HuntingDifficulty,
) -> Option<HuntingOffer> {
    let refreshes: Vec<_> = tables
        .hunting_refreshes
        .iter()
        .filter(|row| row.city_id == city.0 && row.difficulty == difficulty)
        .map(|row| row.id)
        .collect();
    let refresh_id = pick_fresh(world, refreshes, &record.week_refresh_ids)?;
    let region = tables.hunting_refreshes.get(refresh_id)?.region_id;
    let region = tables.hunting_regions.get(region)?;

    let certain = &region.certain_final_monster_id;
    let candidates = monster_candidates(tables, certain, city, difficulty);
    let monster = pick_fresh(world, candidates, &record.week_monsters)?;

    Some(HuntingOffer {
        pair: HuntingPair { refresh_id, monster },
        city,
        difficulty,
        state: OfferState::Unstarted,
    })
}

/// The region's certain final bounties of the difficulty, else every one of the city's.
fn monster_candidates(
    tables: &ExplorationTables,
    certain: &[u32],
    city: CityId,
    difficulty: HuntingDifficulty,
) -> Vec<u32> {
    let monsters = |config_id: &u32| {
        tables
            .hunting_monsters
            .get(*config_id)
            .is_some_and(|row| row.difficulty == difficulty)
    };
    let certain: Vec<u32> = certain.iter().copied().filter(monsters).collect();
    if !certain.is_empty() {
        return certain;
    }

    let in_city = tables
        .hunting_monsters
        .iter()
        .filter(|row| row.city_list.contains(&city.0));

    in_city.map(|row| row.config_id).filter(monsters).collect()
}

/// A uniform pick among ids not used this week, or among all once every one was.
fn pick_fresh(world: &mut World, ids: Vec<u32>, used: &BTreeSet<u32>) -> Option<u32> {
    let fresh: Vec<u32> = ids
        .iter()
        .copied()
        .filter(|id| !used.contains(id))
        .collect();
    let pool = if fresh.is_empty() { ids } else { fresh };

    pick(world, &pool).copied()
}

fn pick<'a, T>(world: &mut World, pool: &'a [T]) -> Option<&'a T> {
    let len = u32::try_from(pool.len()).ok().filter(|len| *len > 0)?;
    let at = world.resource_mut::<WorldRng>().below(len);

    pool.get(at as usize)
}

/// Refreshes the week, then repairs a started offer, whose chase restarts.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    try_refresh(world, player);
    if reputation::in_own_world(world, player) {
        repair(world, player);
    }
}

/// Begins the started offer's chase again unless it is live.
fn repair(world: &mut World, player: Entity) {
    let started = world.get::<Hunting>(player).and_then(|record| {
        let mut started = record
            .offers
            .iter()
            .filter(|offer| offer.state == OfferState::Started);
        started.next().copied()
    });
    let Some(offer) = started else {
        return;
    };

    let live = world.get::<OngoingHunt>(player).cloned();
    if live.as_ref().is_some_and(|hunt| hunt.pair == offer.pair) {
        return;
    }

    if let Some(hunt) = live {
        clear(world, player, hunt);
    }

    begin(world, player, offer.pair, offer.city);
}

/// Tells the client of an unfinished chase, after the login burst's silence.
pub(crate) fn notify_ongoing(world: &mut World, player: Entity) {
    let Some(hunt) = world.get::<OngoingHunt>(player).cloned() else {
        return;
    };

    if hunt.finished {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let monster = data.exploration().hunting_monsters.get(hunt.pair.monster);
    let reads = world.get_resource::<HuntingReads>().copied();
    let position = hunt
        .loaded_group
        .and_then(|group| (reads?.group_pos)(world, group));
    let notify = HuntingOngoingNotify {
        hunting_pair: pair_proto(hunt.pair),
        next_position: vector(position),
        is_started: hunt.started,
        is_final: monster.is_some_and(|row| hunt.clues_done >= row.search_point_num),
        finish_clue_count: hunt.clues_done,
        fail_time: hunt.fail_at,
        ..HuntingOngoingNotify::default()
    };

    send_to(world, player, notify);
}

pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    if matches!(event.kind, PlayerEventKind::DailyRefresh { .. }) {
        try_refresh(world, event.player);
    }
}

/// A chase begun in its region fails on logout.
///
/// One not begun keeps its offer.
pub(crate) fn on_leaving(world: &mut World, player: Entity) {
    terminate(world, player, Terminate::Leave);
}

/// Ends the chase as a logout does.
pub fn on_left_scene(world: &mut World, player: Entity) {
    terminate(world, player, Terminate::Leave);
}

/// Repairs a started offer on entering the owner's main scene.
pub fn on_entered_main_scene(world: &mut World, player: Entity) {
    repair(world, player);
}

/// Whether an offer of the city succeeded and waits for its reward.
pub(crate) fn has_reward(world: &World, player: Entity, city: CityId) -> bool {
    world.get::<Hunting>(player).is_some_and(|record| {
        record
            .offers
            .iter()
            .any(|offer| offer.city == city && offer.state == OfferState::Succeeded)
    })
}

pub(crate) fn week_finished_num(world: &World, player: Entity) -> u32 {
    let finished = world
        .get::<Hunting>(player)
        .map_or(0, |record| record.week_finished.len());
    u32::try_from(finished).unwrap_or(u32::MAX)
}

pub(crate) fn is_new(world: &World, player: Entity) -> bool {
    world
        .get::<Hunting>(player)
        .is_some_and(|record| record.new_hunting)
}

fn weekly_cap(data: &ResourcePack) -> usize {
    data.item()
        .const_values
        .u32_at(REPUTATION_PARAM, 1)
        .unwrap_or(0) as usize
}

fn pair_proto(pair: HuntingPair) -> Option<PairProto> {
    Some(PairProto {
        refresh_id: pair.refresh_id,
        monster_config_id: pair.monster,
        ..PairProto::default()
    })
}

fn pair_of(proto: Option<PairProto>) -> HuntingPair {
    let proto = proto.unwrap_or_default();
    HuntingPair {
        refresh_id: proto.refresh_id,
        monster: proto.monster_config_id,
    }
}

fn vector(at: Option<Vec3>) -> Option<Vector> {
    at.map(|at| Vector { x: at.x, y: at.y, z: at.z, ..Vector::default() })
}

fn now_secs(world: &World) -> u32 {
    u32::try_from(world.resource::<WallClock>().now().0 / 1000).unwrap_or(u32::MAX)
}

fn set_offer_state(world: &mut World, player: Entity, pair: HuntingPair, state: OfferState) {
    let Some(mut record) = world.get_mut::<Hunting>(player) else {
        return;
    };
    if let Some(offer) = record.offers.iter_mut().find(|offer| offer.pair == pair) {
        offer.state = state;
    }
}

fn unregister(world: &mut World, player: Entity, groups: Vec<GroupId>) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    if !groups.is_empty() {
        request(world, GroupRequest::Unregister { uid, groups, force: true });
    }
}

/// Starts the chase: the owner takes the ability group and the region poll begins.
fn begin(world: &mut World, player: Entity, pair: HuntingPair, city: CityId) {
    stop_area_check(world, player);

    let check = TimerSpec {
        clock: Clock::Wall,
        delay: AREA_CHECK,
        repeat: Repeat::Every(AREA_CHECK),
        owner: player,
        callback: on_area_check,
        payload: 0,
    };

    let hunt = OngoingHunt {
        pair,
        city,
        area_check: schedule(world, check).ok(),
        ..OngoingHunt::default()
    };
    world.entity_mut(player).insert(hunt);

    change_ability(world, player, pair.monster, AbilityChange::Attach);
}

fn stop_area_check(world: &mut World, player: Entity) {
    let check = world
        .get_mut::<OngoingHunt>(player)
        .and_then(|mut hunt| hunt.area_check.take());
    if let Some(check) = check {
        cancel(world, check);
    }
}

fn on_area_check(world: &mut World, fired: Fired) {
    let refresh_id = world
        .get::<OngoingHunt>(fired.owner)
        .filter(|hunt| hunt.area_check == Some(fired.id))
        .map(|hunt| hunt.pair.refresh_id);
    let Some(refresh_id) = refresh_id else {
        cancel(world, fired.id);
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let Some(region) = tables
        .hunting_refreshes
        .get(refresh_id)
        .and_then(|row| tables.hunting_regions.get(row.region_id))
    else {
        return;
    };

    let Some(reads) = world.get_resource::<HuntingReads>().copied() else {
        return;
    };

    let Some(avatar) = (reads.avatar_pos)(world, fired.owner) else {
        return;
    };

    let [x, y, z] = region.center_pos_list[..] else {
        return;
    };

    if avatar.xz().distance(Vec3::new(x, y, z).xz()) < region.center_radius as f32 {
        enter_area(world, fired.owner, tables);
    }
}

/// With the refresh conds met, the clock starts and the first clue loads.
fn enter_area(world: &mut World, player: Entity, tables: &ExplorationTables) {
    let Some(mut hunt) = world.get::<OngoingHunt>(player).cloned() else {
        return;
    };

    let Some(monster) = tables.hunting_monsters.get(hunt.pair.monster) else {
        return;
    };

    let Some(region) = tables
        .hunting_refreshes
        .get(hunt.pair.refresh_id)
        .and_then(|row| tables.hunting_regions.get(row.region_id))
    else {
        return;
    };

    let reads = world.get_resource::<HuntingReads>().copied();
    let hour = reads.and_then(|reads| (reads.game_hour)(world, player));
    let weather = reads.and_then(|reads| (reads.weather)(world, player));
    if !refresh_conds_met(&monster.refresh_cond, hour, weather) {
        return;
    }

    let wanted = monster.create_pos_type;
    let pool = destination_pool(tables, &region.destination_group, wanted);

    if let Some(check) = hunt.area_check.take() {
        cancel(world, check);
    }

    hunt.destination = pick(world, &pool).copied();
    hunt.started = true;
    hunt.clues_done = 0;
    hunt.fail_at = now_secs(world).saturating_add(monster.limit_time);
    world.entity_mut(player).insert(hunt.clone());

    arm_fail_timer(world, player, hunt.fail_at);
    advance(world, player, true);
}

/// The destination groups of the wanted position type, else all of the region's.
fn destination_pool(
    tables: &ExplorationTables,
    destinations: &[GroupId],
    wanted: HuntingPosType,
) -> Vec<GroupId> {
    let placed: Vec<GroupId> = destinations
        .iter()
        .copied()
        .filter(|group| {
            let row = tables.hunting_groups.get(*group);
            wanted != HuntingPosType::None && row.is_some_and(|row| row.pos_type == wanted)
        })
        .collect();
    if placed.is_empty() {
        destinations.to_vec()
    } else {
        placed
    }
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

/// A begun chase keeps the time it had left and is told again.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let back = rewound.back_secs();
    let mut hunts = world.query::<(Entity, &PlayerUid, &mut OngoingHunt)>();
    let mut moved = Vec::new();
    for (player, uid, mut hunt) in hunts.iter_mut(world) {
        if hunt.started && !hunt.finished {
            hunt.fail_at = hunt.fail_at.saturating_sub(back);
            moved.push((uid.0, player, hunt.fail_at));
        }
    }

    // Equal deadlines fire in timer id order, which these schedules hand out.
    moved.sort_unstable();

    for (_, player, fail_at) in moved {
        arm_fail_timer(world, player, fail_at);
        notify_ongoing(world, player);
    }
}

/// Fails a chase past its time.
///
/// A stale timer of an earlier chase finds another `fail_at` and does nothing.
fn on_fail_time(world: &mut World, fired: Fired) {
    let due = world
        .get::<OngoingHunt>(fired.owner)
        .filter(|hunt| hunt.started && !hunt.finished && u64::from(hunt.fail_at) == fired.payload);
    let Some(hunt) = due.cloned() else {
        return;
    };

    notify_final(world, &hunt, false);
    terminate(world, fired.owner, Terminate::Fail);
    settled(world, fired.owner, HuntingOutcome::Failed);
}

/// Whether the game hour and weather meet a monster's refresh cond.
///
/// Time is `[from, to)` game hours, and a malformed cond fails.
fn refresh_conds_met(
    conds: &[HuntingRefreshCond],
    hour: Option<u32>,
    weather: Option<u32>,
) -> bool {
    conds
        .iter()
        .all(|cond| match (cond.cond_type, cond.param.as_slice()) {
            (HuntingRefreshCondType::Time, &[from, to]) => {
                hour.is_some_and(|hour| from <= hour && hour < to)
            }
            (HuntingRefreshCondType::Weather, &[wanted]) => weather == Some(wanted),
            (HuntingRefreshCondType::Time | HuntingRefreshCondType::Weather, _) => false,
            (HuntingRefreshCondType::None | HuntingRefreshCondType::Unknown, _) => true,
        })
}

/// Tells the loaded group whether the chase succeeded.
///
/// Only a final group hears it.
fn notify_final(world: &mut World, hunt: &OngoingHunt, succeeded: bool) {
    let data = world.resource::<GameData>().0.clone();
    let final_group = hunt
        .loaded_group
        .filter(|group| is_final_group(data.exploration(), *group));
    let Some(group_id) = final_group else {
        return;
    };

    request(world, NotifyHuntingFinal { group_id, succeeded });
}

fn is_final_group(tables: &ExplorationTables, group: GroupId) -> bool {
    tables
        .hunting_groups
        .get(group)
        .is_some_and(|row| row.point_type == HuntingPointType::Final)
}

fn settled(world: &mut World, player: Entity, outcome: HuntingOutcome) {
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        emit(world, HuntingSettled { uid, outcome });
    }
}

/// One player's share of a bounty's `abilityGroup`.
///
/// A bounty without one asks nothing.
fn change_ability(world: &mut World, player: Entity, monster: u32, change: AbilityChange) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.exploration().hunting_monsters.get(monster) else {
        return;
    };

    if row.ability_group.is_empty() {
        return;
    }

    let ability_group = row.ability_group.clone();
    request(world, HuntingAbilityGroup { uid, ability_group, change });
}

/// Applies the ability group change to every guest of the owner's world.
fn change_guest_abilities(world: &mut World, owner: Entity, monster: u32, change: AbilityChange) {
    let players = world.resource::<PlayerIndex>().iter();
    let guests: Vec<Entity> = players
        .map(|(_, player)| player)
        .filter(|&player| player != owner)
        .collect();
    for guest in guests {
        change_ability(world, guest, monster, change);
    }
}

/// Unloads the loaded group, then loads the next clue or the final.
fn advance(world: &mut World, player: Entity, first: bool) {
    let Some(mut hunt) = world.get::<OngoingHunt>(player).cloned() else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let Some(monster) = tables.hunting_monsters.get(hunt.pair.monster) else {
        return;
    };

    let finished = hunt.loaded_group.take();
    unregister(world, player, finished.into_iter().collect());

    let is_final = hunt.clues_done >= monster.search_point_num;
    let next = if is_final {
        hunt.destination
    } else {
        next_clue(world, player, tables, &hunt)
    };
    let loaded = next.filter(|next| process_group(world, player, &data, &mut hunt, *next));
    world.entity_mut(player).insert(hunt.clone());
    let Some(next) = loaded else {
        return;
    };

    let reveal = match (first, is_final) {
        (true, _) => Reveal::Start { is_final },
        (false, true) => Reveal::Final,
        (false, false) => Reveal::Clue,
    };
    announce(world, player, &hunt, next, finished, reveal);
}

/// What the client is told once the next group loads.
enum Reveal {
    Start { is_final: bool },
    Final,
    Clue,
}

fn announce(
    world: &mut World,
    player: Entity,
    hunt: &OngoingHunt,
    next: GroupId,
    finished: Option<GroupId>,
    reveal: Reveal,
) {
    let reads = world.get_resource::<HuntingReads>().copied();
    let position = vector(reads.and_then(|reads| (reads.group_pos)(world, next)));
    let pair = pair_proto(hunt.pair);
    let finished_group_id = finished.map_or(0, |group| group.0);

    match reveal {
        Reveal::Start { is_final } => {
            let notify = HuntingStartNotify {
                hunting_pair: pair,
                clue_position: position,
                fail_time: hunt.fail_at,
                is_final,
                ..HuntingStartNotify::default()
            };
            send_to(world, player, notify);
            change_guest_abilities(world, player, hunt.pair.monster, AbilityChange::Attach);
        }
        Reveal::Final => {
            let notify = HuntingRevealFinalNotify {
                hunting_pair: pair,
                final_position: position,
                finished_group_id,
                ..HuntingRevealFinalNotify::default()
            };
            send_to(world, player, notify);
        }
        Reveal::Clue => {
            let notify = HuntingRevealClueNotify {
                hunting_pair: pair,
                clue_position: position,
                finished_group_id,
                finish_clue_count: hunt.clues_done,
                ..HuntingRevealClueNotify::default()
            };
            send_to(world, player, notify);
        }
    }
}

/// Sets the group's ref index by its own point type, then loads it.
fn process_group(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    hunt: &mut OngoingHunt,
    group: GroupId,
) -> bool {
    let Some(row) = data.exploration().hunting_groups.get(group) else {
        return false;
    };
    let ref_index = match row.point_type {
        HuntingPointType::Final => Some(hunt.pair.monster),
        HuntingPointType::Interact => Some(0),
        HuntingPointType::Monster | HuntingPointType::Gather => {
            pick(world, &row.ref_index).copied()
        }
        HuntingPointType::Unknown => None,
    };
    let Some(ref_index) = ref_index else {
        return false;
    };

    hunt.ref_index = ref_index;
    hunt.loaded_group = Some(group);
    hunt.chosen.insert(group);
    register(world, player, data, group, hunt.pair);

    true
}

/// A group loads at its difficulty's revise level.
fn register(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    group: GroupId,
    pair: HuntingPair,
) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let tables = data.exploration();
    let difficulty = tables
        .hunting_refreshes
        .get(pair.refresh_id)
        .and_then(|row| row.difficulty.code())
        .unwrap_or(0);
    let revise_level = data
        .item()
        .const_values
        .u32_at(REVISE_LEVEL_PARAM, difficulty as usize)
        .unwrap_or(0);
    let groups = vec![group];
    request(world, GroupRequest::Register { uid, groups, revise_level });
}

/// A random clue kind, then a group of it ahead toward the final.
fn next_clue(
    world: &mut World,
    player: Entity,
    tables: &ExplorationTables,
    hunt: &OngoingHunt,
) -> Option<GroupId> {
    let region = tables
        .hunting_refreshes
        .get(hunt.pair.refresh_id)
        .and_then(|row| tables.hunting_regions.get(row.region_id))?;
    let mut by_kind: BTreeMap<HuntingPointType, Vec<GroupId>> = BTreeMap::new();
    for group in &region.clue_group {
        if let Some(row) = tables.hunting_groups.get(*group) {
            by_kind.entry(row.point_type).or_default().push(*group);
        }
    }

    let kinds: Vec<HuntingPointType> = by_kind.keys().copied().collect();
    let kind = *pick(world, &kinds)?;
    let unchosen: Vec<GroupId> = by_kind[&kind]
        .iter()
        .copied()
        .filter(|group| !hunt.chosen.contains(group))
        .collect();

    let radius = region.center_radius as f32;
    let ahead = clues_ahead(world, player, hunt, &unchosen, radius);
    let pool = if ahead.is_empty() { unchosen } else { ahead };

    pick(world, &pool).copied()
}

/// The unchosen clue groups within the sector ahead of the avatar, toward the final.
fn clues_ahead(
    world: &World,
    player: Entity,
    hunt: &OngoingHunt,
    unchosen: &[GroupId],
    radius: f32,
) -> Vec<GroupId> {
    let Some(reads) = world.get_resource::<HuntingReads>().copied() else {
        return Vec::new();
    };

    let avatar = (reads.avatar_pos)(world, player);
    let target = hunt
        .destination
        .and_then(|group| (reads.group_pos)(world, group));

    unchosen
        .iter()
        .copied()
        .filter(|group| {
            let place = (reads.group_pos)(world, *group);
            in_sector_ring(avatar, target, place, radius)
        })
        .collect()
}

/// Between half the radius and the radius from the avatar, facing the final group.
fn in_sector_ring(
    avatar: Option<Vec3>,
    target: Option<Vec3>,
    place: Option<Vec3>,
    radius: f32,
) -> bool {
    let (Some(avatar), Some(target), Some(place)) = (avatar, target, place) else {
        return false;
    };
    let facing = target.xz() - avatar.xz();
    let offset = place.xz() - avatar.xz();
    let distance = offset.length();
    if distance < radius / 2.0 || distance > radius || facing.length() == 0.0 {
        return false;
    }

    let cos = (facing.x * offset.x + facing.y * offset.y) / (facing.length() * distance);

    cos >= (CLUE_SECTOR_DEGREES / 2.0).to_radians().cos()
}

/// A clue group's interact, clue monster or clue gather, as the seam reports them.
pub fn on_clue_finished(world: &mut World, owner: Entity, group: GroupId) {
    let Some(mut hunt) = world.get::<OngoingHunt>(owner).cloned() else {
        return;
    };

    if !hunt.started || hunt.finished || hunt.loaded_group != Some(group) {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    if is_final_group(data.exploration(), group) {
        return;
    }

    hunt.clues_done += 1;
    world.entity_mut(owner).insert(hunt);
    advance(world, owner, false);
}

/// The bounty died in its final group, for any finish type but `ALL`.
pub fn on_monster_died(world: &mut World, owner: Entity, group: GroupId, config_id: u32) {
    let Some(hunt) = world.get::<OngoingHunt>(owner).cloned() else {
        return;
    };

    if config_id != hunt.pair.monster || finish_type(world, &hunt) == HuntingFinishType::All {
        return;
    }

    succeed(world, owner, hunt, group);
}

/// An `ALL` bounty succeeds once its final group is cleared.
pub fn on_group_monsters_cleared(world: &mut World, owner: Entity, group: GroupId) {
    let Some(hunt) = world.get::<OngoingHunt>(owner).cloned() else {
        return;
    };

    if finish_type(world, &hunt) != HuntingFinishType::All {
        return;
    }

    succeed(world, owner, hunt, group);
}

/// Every 7.2 row reads `NONE`, which would never finish, so here a chase finishes on the kill.
fn finish_type(world: &World, hunt: &OngoingHunt) -> HuntingFinishType {
    let data = &world.resource::<GameData>().0;
    let row = data.exploration().hunting_monsters.get(hunt.pair.monster);

    row.map_or(HuntingFinishType::None, |row| row.hunting_finish_type)
}

/// Finishes the chase, telling the final group first.
///
/// The claim clears the record.
fn succeed(world: &mut World, owner: Entity, mut hunt: OngoingHunt, group: GroupId) {
    let data = world.resource::<GameData>().0.clone();
    let in_final = hunt.loaded_group == Some(group) && is_final_group(data.exploration(), group);
    if !hunt.started || hunt.finished || !in_final {
        return;
    }

    notify_final(world, &hunt, true);
    hunt.finished = true;
    let pair = hunt.pair;
    world.entity_mut(owner).insert(hunt);
    set_offer_state(world, owner, pair, OfferState::Succeeded);

    let notify = HuntingSuccessNotify {
        hunting_pair: pair_proto(pair),
        ..HuntingSuccessNotify::default()
    };
    send_to(world, owner, notify);
    settled(world, owner, HuntingOutcome::Finished);
    change_guest_abilities(world, owner, pair.monster, AbilityChange::Detach);
}

/// A replaced loaded group gives way to a random safe group.
pub fn on_groups_replaced(world: &mut World, owner: Entity, replaced: &[GroupId]) {
    let Some(mut hunt) = world.get::<OngoingHunt>(owner).cloned() else {
        return;
    };

    let Some(loaded) = hunt.loaded_group.filter(|group| replaced.contains(group)) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let region = tables
        .hunting_refreshes
        .get(hunt.pair.refresh_id)
        .and_then(|row| tables.hunting_regions.get(row.region_id));

    hunt.chosen.remove(&loaded);
    let safe: &[GroupId] = match region {
        Some(region) if is_final_group(tables, loaded) => region.safe_destination_group.as_slice(),
        Some(region) => region.safe_clue_group.as_slice(),
        None => &[],
    };

    if let Some(&next) = pick(world, safe) {
        process_group(world, owner, &data, &mut hunt, next);
    }

    world.entity_mut(owner).insert(hunt);
}

/// A guest joining a begun chase takes its ability group.
pub fn on_guest_entered(world: &mut World, owner: Entity, guest: Entity) {
    let begun = world
        .get::<OngoingHunt>(owner)
        .filter(|hunt| hunt.started && !hunt.finished);
    if let Some(monster) = begun.map(|hunt| hunt.pair.monster) {
        change_ability(world, guest, monster, AbilityChange::Attach);
    }
}

/// One entity `RefreshHuntingClueGroup` creates, on the group's point `point`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClueSpawn {
    pub point: ConfigId,
    pub config_id: ConfigId,
    pub kind: ClueSpawnKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClueSpawnKind {
    Monster {
        monster_id: MonsterId,
        level: u32,
        affixes: Vec<u32>,
        pose: u32,
        /// The bounty's `routeId`, 0 for clues.
        level_route_id: u32,
    },
    /// A `GatherExcelConfigData` `pointType`.
    Gather { gather_id: u32 },
}

/// Why a clue refresh is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClueRefusal {
    NotTheLoadedGroup,
    NotAHuntingGroup,
    NoClueRows,
    NoPoints,
    NoBountyRow,
}

/// Draws the entities a clue refresh creates, or `None` with no chase begun.
pub fn clue_spawns(
    world: &mut World,
    owner: Entity,
    group: GroupId,
    points: &[ConfigId],
) -> Result<Option<Vec<ClueSpawn>>, ClueRefusal> {
    let hunt = world.get::<OngoingHunt>(owner).filter(|hunt| hunt.started);
    let Some(hunt) = hunt.cloned() else {
        return Ok(None);
    };

    if hunt.loaded_group != Some(group) {
        return Err(ClueRefusal::NotTheLoadedGroup);
    }

    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let row = tables
        .hunting_groups
        .get(group)
        .ok_or(ClueRefusal::NotAHuntingGroup)?;
    let world_level = world.get::<WorldLevel>(owner).map_or(0, |level| level.0);

    let spawns = match row.point_type {
        HuntingPointType::Monster => {
            let affixes = clue_affixes(&data);
            let drawn = clue_monsters(world, tables, hunt.ref_index, points)?;
            monster_clues(tables, drawn, &affixes, world_level)
        }
        HuntingPointType::Gather => clue_gathers(world, tables, hunt.ref_index, points)?,
        HuntingPointType::Final => bounty(world, tables, hunt.pair.monster, points, world_level)?,
        HuntingPointType::Interact | HuntingPointType::Unknown => Vec::new(),
    };

    Ok(Some(spawns))
}

/// A monster clue per drawn row, the clue monster itself carrying the affixes.
fn monster_clues(
    tables: &ExplorationTables,
    drawn: Vec<(ConfigId, &HuntingClueMonsterRow)>,
    affixes: &[u32],
    world_level: u32,
) -> Vec<ClueSpawn> {
    drawn
        .into_iter()
        .map(|(point, row)| ClueSpawn {
            point,
            config_id: ConfigId(row.config_id),
            kind: ClueSpawnKind::Monster {
                monster_id: row.monster_id,
                level: row.level + revise_level(tables, row.revise_level_id, world_level),
                affixes: if row.is_clue_monster {
                    affixes.to_vec()
                } else {
                    Vec::new()
                },
                pose: 0,
                level_route_id: 0,
            },
        })
        .collect()
}

/// The clue monster affixes: `CONST_VALUE_CITY_REPUTATION_PARAM` slot 3.
fn clue_affixes(data: &ResourcePack) -> Vec<u32> {
    let slot = data
        .item()
        .const_values
        .get(REPUTATION_PARAM)
        .and_then(|values| values.get(3));
    slot.map_or_else(Vec::new, |list| {
        list.split(',')
            .filter_map(|affix| affix.trim().parse().ok())
            .collect()
    })
}

fn clue_monsters<'a>(
    world: &mut World,
    tables: &'a ExplorationTables,
    monster_group: u32,
    points: &[ConfigId],
) -> Result<Vec<(ConfigId, &'a HuntingClueMonsterRow)>, ClueRefusal> {
    let rows: Vec<&HuntingClueMonsterRow> = tables
        .hunting_clue_monsters
        .iter()
        .filter(|row| row.monster_group_id == monster_group)
        .collect();
    let clue = rows.iter().position(|row| row.is_clue_monster);
    let drawn = draw_clue_rows(world, rows.len(), clue, points)?;

    Ok(drawn
        .into_iter()
        .map(|(point, at)| (point, rows[at]))
        .collect())
}

fn clue_gathers(
    world: &mut World,
    tables: &ExplorationTables,
    gather_group: u32,
    points: &[ConfigId],
) -> Result<Vec<ClueSpawn>, ClueRefusal> {
    let rows: Vec<&HuntingClueGatherRow> = tables
        .hunting_clue_gathers
        .iter()
        .filter(|row| row.gather_group_id == gather_group)
        .collect();
    let clue = rows.iter().position(|row| row.is_clue_gather);
    let drawn = draw_clue_rows(world, rows.len(), clue, points)?;

    let spawns = drawn.into_iter().map(|(point, at)| ClueSpawn {
        point,
        config_id: ConfigId(rows[at].config_id),
        kind: ClueSpawnKind::Gather { gather_id: rows[at].gather_id },
    });

    Ok(spawns.collect())
}

/// Picks clue rows as indexes into the rows.
///
/// The clue row comes first on the first point, then rows are drawn without repeats.
fn draw_clue_rows(
    world: &mut World,
    rows: usize,
    clue: Option<usize>,
    points: &[ConfigId],
) -> Result<Vec<(ConfigId, usize)>, ClueRefusal> {
    if rows == 0 {
        return Err(ClueRefusal::NoClueRows);
    }

    if points.is_empty() {
        return Err(ClueRefusal::NoPoints);
    }

    let clue = clue.ok_or(ClueRefusal::NoClueRows)?;
    let count = points.len().min(rows);

    let mut rest: Vec<usize> = (0..rows).filter(|at| *at != clue).collect();
    let mut drawn = vec![clue];
    while drawn.len() < count {
        let len = u32::try_from(rest.len()).unwrap_or(u32::MAX);
        let at = world.resource_mut::<WorldRng>().below(len) as usize;
        drawn.push(rest.swap_remove(at));
    }

    Ok(points.iter().copied().zip(drawn).collect())
}

/// The bounty on a random point, its associated group on the others.
fn bounty(
    world: &mut World,
    tables: &ExplorationTables,
    monster: u32,
    points: &[ConfigId],
    world_level: u32,
) -> Result<Vec<ClueSpawn>, ClueRefusal> {
    let row = tables
        .hunting_monsters
        .get(monster)
        .ok_or(ClueRefusal::NoBountyRow)?;
    let associated = associated_monsters(tables, row.associated_monster_group_id)?;
    let drawn = draw_points(world, points, associated.len() + 1);
    let (&point, others) = drawn.split_first().ok_or(ClueRefusal::NoPoints)?;

    let bounty = ClueSpawn {
        point,
        config_id: ConfigId(monster),
        kind: ClueSpawnKind::Monster {
            monster_id: row.monster_id,
            level: row.level + revise_level(tables, row.revise_level_id, world_level),
            affixes: row.affix.clone(),
            pose: row.initial_pose,
            level_route_id: row.route_id,
        },
    };
    let beside = others
        .iter()
        .zip(associated)
        .map(|(&point, clue)| ClueSpawn {
            point,
            config_id: ConfigId(clue.config_id),
            kind: ClueSpawnKind::Monster {
                monster_id: clue.monster_id,
                level: clue.level + revise_level(tables, clue.revise_level_id, world_level),
                affixes: Vec::new(),
                pose: 0,
                level_route_id: 0,
            },
        });

    Ok(std::iter::once(bounty).chain(beside).collect())
}

/// The rows of `associatedMonsterGroupId`.
///
/// An id without rows refuses.
fn associated_monsters(
    tables: &ExplorationTables,
    monster_group: u32,
) -> Result<Vec<&HuntingClueMonsterRow>, ClueRefusal> {
    if monster_group == 0 {
        return Ok(Vec::new());
    }

    let rows: Vec<&HuntingClueMonsterRow> = tables
        .hunting_clue_monsters
        .iter()
        .filter(|row| row.monster_group_id == monster_group)
        .collect();
    if rows.is_empty() {
        return Err(ClueRefusal::NoClueRows);
    }

    Ok(rows)
}

/// Up to `count` distinct points in random order.
fn draw_points(world: &mut World, points: &[ConfigId], count: usize) -> Vec<ConfigId> {
    let mut rest = points.to_vec();
    let mut drawn = Vec::new();
    while drawn.len() < count && !rest.is_empty() {
        let len = u32::try_from(rest.len()).unwrap_or(u32::MAX);
        let at = world.resource_mut::<WorldRng>().below(len) as usize;
        drawn.push(rest.swap_remove(at));
    }

    drawn
}

/// The bounty's suites on its loaded final group.
pub fn extra_suites(world: &World, owner: Entity, group: GroupId) -> Vec<u32> {
    let hunt = world
        .get::<OngoingHunt>(owner)
        .filter(|hunt| hunt.started && hunt.loaded_group == Some(group));
    let Some(hunt) = hunt else {
        return Vec::new();
    };

    let data = &world.resource::<GameData>().0;
    let tables = data.exploration();
    let is_final = tables
        .hunting_groups
        .get(group)
        .is_some_and(|row| row.point_type == HuntingPointType::Final);
    if !is_final {
        return Vec::new();
    }

    let bounty = tables.hunting_monsters.get(hunt.pair.monster);

    bounty.map_or_else(Vec::new, |row| row.suite_id.clone())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Terminate {
    /// The offer goes back to unstarted, whatever its state.
    Fail,
    /// Only a chase already begun fails.
    Leave,
}

fn terminate(world: &mut World, player: Entity, how: Terminate) {
    let Some(hunt) = world.get::<OngoingHunt>(player).cloned() else {
        return;
    };

    let offer_started = world.get::<Hunting>(player).is_some_and(|record| {
        record
            .offers
            .iter()
            .any(|offer| offer.pair == hunt.pair && offer.state == OfferState::Started)
    });

    let fails = match how {
        Terminate::Fail => true,
        Terminate::Leave => offer_started && hunt.started,
    };

    let pair = hunt.pair;
    clear(world, player, hunt);

    if fails {
        set_offer_state(world, player, pair, OfferState::Unstarted);
        change_guest_abilities(world, player, pair.monster, AbilityChange::Detach);
        let notify = HuntingFailNotify {
            hunting_pair: pair_proto(pair),
            ..HuntingFailNotify::default()
        };
        send_to(world, player, notify);
    }
}

/// Unloads the chase's groups and the owner drops the ability group.
fn clear(world: &mut World, player: Entity, hunt: OngoingHunt) {
    world.entity_mut(player).remove::<OngoingHunt>();
    if let Some(check) = hunt.area_check {
        cancel(world, check);
    }
    unregister(world, player, hunt.chosen.into_iter().collect());
    change_ability(world, player, hunt.pair.monster, AbilityChange::Detach);
}

fn check_hunter_page(world: &World, player: Entity, city: CityId) -> Result<(), Retcode> {
    reputation::record(world, player, city).ok_or(Retcode::FAIL)?;
    if !reputation::is_entrance_open(world, player, city, ReputationEntrance::Hunter) {
        return Err(Retcode::CITY_REPUTATION_ENTRANCE_NOT_OPEN);
    }

    Ok(())
}

/// Lists the city's offers.
///
/// Unlike taking one, it skips the own world check.
pub(crate) fn on_get_offer(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetCityHuntingOfferReq,
) -> GetCityHuntingOfferRsp {
    let city = CityId(req.city_id);
    let mut rsp = GetCityHuntingOfferRsp {
        city_id: req.city_id,
        ..GetCityHuntingOfferRsp::default()
    };

    if let Err(retcode) = check_hunter_page(world, ctx.player, city) {
        rsp.retcode = retcode.0;
        return rsp;
    }

    let record = world
        .get::<Hunting>(ctx.player)
        .cloned()
        .unwrap_or_default();
    let offers: Vec<_> = record
        .offers
        .iter()
        .filter(|offer| offer.city == city)
        .collect();
    if offers.is_empty() {
        rsp.retcode = Retcode::FAIL.0;
        return rsp;
    }

    rsp.hunting_offer_list = offers
        .into_iter()
        .map(|offer| HuntingOfferData {
            hunting_pair: pair_proto(offer.pair),
            city_id: offer.city.0,
            state: offer_state(offer.state),
            ..HuntingOfferData::default()
        })
        .collect();

    rsp.cur_week_finished_count = week_finished_num(world, ctx.player);
    let ongoing = world.get::<OngoingHunt>(ctx.player).map(|hunt| hunt.pair);
    rsp.ongoing_hunting_pair = ongoing.and_then(pair_proto);
    let rules = *world.resource::<DailyRules>();
    let next = daily::next_week_start(world.resource::<WallClock>().now(), rules);
    rsp.next_refresh_time = u32::try_from(next.0 / 1000).unwrap_or(u32::MAX);

    rsp
}

fn offer_state(state: OfferState) -> HuntingOfferState {
    match state {
        OfferState::Unstarted => HuntingOfferState::UNSTARTED,
        OfferState::Started => HuntingOfferState::STARTED,
        OfferState::Succeeded => HuntingOfferState::SUCC,
    }
}

/// Takes the offer.
///
/// A waiting success is put back unstarted.
fn take_offer(
    world: &mut World,
    player: Entity,
    city: CityId,
    pair: HuntingPair,
) -> Result<(), Retcode> {
    if !reputation::in_own_world(world, player) {
        return Err(Retcode::FAIL);
    }

    check_hunter_page(world, player, city)?;
    if let Some(hunt) = world.get::<OngoingHunt>(player) {
        if hunt.pair == pair {
            return Err(Retcode::HUNTING_CANNOT_TAKE_TWICE);
        }
        terminate(world, player, Terminate::Fail);
    }

    let data = world.resource::<GameData>().0.clone();
    let mut record = world.get::<Hunting>(player).cloned().unwrap_or_default();
    for offer in &mut record.offers {
        offer.state = OfferState::Unstarted;
    }

    if record.week_finished.len() >= weekly_cap(&data) {
        world.entity_mut(player).insert(record);
        return Err(Retcode::HUNTING_ALREADY_FINISH_OFFER_LIMIT);
    }

    let Some(offer) = record
        .offers
        .iter_mut()
        .find(|offer| offer.pair == pair && offer.city == city)
    else {
        world.entity_mut(player).insert(record);
        return Err(Retcode::FAIL);
    };

    offer.state = OfferState::Started;
    record.new_hunting = false;
    world.entity_mut(player).insert(record);
    begin(world, player, pair, city);

    Ok(())
}

pub(crate) fn on_take_offer(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeHuntingOfferReq,
) -> TakeHuntingOfferRsp {
    let pair = pair_of(req.hunting_pair.clone());
    let result = take_offer(world, ctx.player, CityId(req.city_id), pair);

    TakeHuntingOfferRsp {
        city_id: req.city_id,
        hunting_pair: req.hunting_pair,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..TakeHuntingOfferRsp::default()
    }
}

/// Claims a succeeded offer.
///
/// Past the weekly cap the claim counts but pays nothing.
fn take_reward(
    world: &mut World,
    player: Entity,
    city: CityId,
    pair: HuntingPair,
) -> Result<(), Retcode> {
    check_hunter_page(world, player, city)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let refresh = tables
        .hunting_refreshes
        .get(pair.refresh_id)
        .ok_or(Retcode::FAIL)?;
    tables
        .hunting_monsters
        .get(pair.monster)
        .ok_or(Retcode::FAIL)?;

    let mut record = world.get::<Hunting>(player).cloned().unwrap_or_default();
    let offer = succeeded_offer(&record, pair, city)?;
    end_ongoing_hunt(world, player, pair)?;

    record.week_finished.push(pair);
    if record.week_finished.len() > weekly_cap(&data) {
        world.entity_mut(player).insert(record);
        return Err(Retcode::FAIL);
    }

    let plan = claim_plan(world, player, refresh.finish_reward_id)?;

    redraw_offer(world, tables, &mut record, city, pair, offer);
    world.entity_mut(player).insert(record);
    if let Some(plan) = plan {
        reward::pay(world, player, &plan);
    }

    Ok(())
}

/// The record's offer for the pair, which must be a finished one.
fn succeeded_offer(
    record: &Hunting,
    pair: HuntingPair,
    city: CityId,
) -> Result<HuntingOffer, Retcode> {
    let offer = *record
        .offers
        .iter()
        .find(|offer| offer.pair == pair && offer.city == city)
        .ok_or(Retcode::FAIL)?;
    if offer.state != OfferState::Succeeded {
        return Err(Retcode::FAIL);
    }

    Ok(offer)
}

/// Clears the ongoing hunt of the claimed pair, and refuses one of another pair.
fn end_ongoing_hunt(world: &mut World, player: Entity, pair: HuntingPair) -> Result<(), Retcode> {
    if let Some(hunt) = world.get::<OngoingHunt>(player).cloned() {
        if hunt.pair != pair {
            return Err(Retcode::FAIL);
        }
        clear(world, player, hunt);
    }

    Ok(())
}

/// Marks the pair as done this week and swaps its slot for a fresh offer.
fn redraw_offer(
    world: &mut World,
    tables: &ExplorationTables,
    record: &mut Hunting,
    city: CityId,
    pair: HuntingPair,
    offer: HuntingOffer,
) {
    record.week_refresh_ids.insert(pair.refresh_id);
    record.week_monsters.insert(pair.monster);
    let redrawn = draw_offer(world, tables, record, city, offer.difficulty);
    if let Some(slot) = record.offers.iter_mut().find(|slot| slot.pair == pair) {
        *slot = redrawn.unwrap_or(HuntingOffer { state: OfferState::Unstarted, ..offer });
    }
}

/// The claim's reward, checked before anything is paid, or `None` for a refresh with no reward.
fn claim_plan(
    world: &mut World,
    player: Entity,
    reward_id: RewardId,
) -> Result<Option<RewardPlan>, Retcode> {
    if reward_id.0 == 0 {
        return Ok(None);
    }
    let reason = ActionReason::limited(
        ActionReasonType::HUNTING_OFFER_REWARD,
        ItemLimitType::HUNTING_REWARD,
    );

    Ok(Some(reward::check(world, player, reward_id, reason)?))
}

pub(crate) fn on_get_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetHuntingOfferRewardReq,
) -> GetHuntingOfferRewardRsp {
    let pair = pair_of(req.hunting_pair.clone());
    let result = take_reward(world, ctx.player, CityId(req.city_id), pair);

    GetHuntingOfferRewardRsp {
        city_id: req.city_id,
        hunting_pair: req.hunting_pair,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..GetHuntingOfferRewardRsp::default()
    }
}

/// Gives up the started offer that is also the ongoing chase.
fn give_up(world: &mut World, player: Entity, pair: HuntingPair) -> Result<(), Retcode> {
    let record = world.get::<Hunting>(player).ok_or(Retcode::FAIL)?;
    let offer = record
        .offers
        .iter()
        .find(|offer| offer.pair == pair)
        .ok_or(Retcode::FAIL)?;
    if offer.state != OfferState::Started {
        return Err(Retcode::HUNTING_NOT_TAKE_OFFER);
    }

    let ongoing = world.get::<OngoingHunt>(player).map(|hunt| hunt.pair);
    if ongoing != Some(pair) {
        return Err(Retcode::FAIL);
    }

    terminate(world, player, Terminate::Fail);

    Ok(())
}

pub(crate) fn on_give_up(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HuntingGiveUpReq,
) -> HuntingGiveUpRsp {
    let result = give_up(world, ctx.player, pair_of(req.hunting_pair.clone()));

    HuntingGiveUpRsp {
        hunting_pair: req.hunting_pair,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..HuntingGiveUpRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::Uid;

    use super::*;
    use crate::testing::*;

    const GUEST: Uid = Uid(10002);
    const LATE_GUEST: Uid = Uid(10003);

    fn loaded(harness: &mut Harness, group: GroupId, ref_index: u32) {
        let hunt = OngoingHunt {
            pair: HuntingPair { refresh_id: 1, monster: 10001 },
            city: CityId(CITY),
            started: true,
            loaded_group: Some(group),
            ref_index,
            destination: Some(HUNT_FINAL_GROUP),
            ..OngoingHunt::default()
        };
        harness.world.entity_mut(harness.player).insert(hunt);
    }

    fn points(ids: &[u32]) -> Vec<ConfigId> {
        ids.iter().copied().map(ConfigId).collect()
    }

    fn spawns(harness: &mut Harness, group: GroupId, ids: &[u32]) -> Vec<ClueSpawn> {
        let player = harness.player;
        clue_spawns(&mut harness.world, player, group, &points(ids))
            .unwrap()
            .unwrap()
    }

    fn clue_monster(point: u32, config_id: u32, level: u32, affixes: Vec<u32>) -> ClueSpawn {
        ClueSpawn {
            point: ConfigId(point),
            config_id: ConfigId(config_id),
            kind: ClueSpawnKind::Monster {
                monster_id: MonsterId(21010201),
                level,
                affixes,
                pose: 0,
                level_route_id: 0,
            },
        }
    }

    #[test]
    fn a_clue_monster_group_puts_the_clue_monster_on_the_first_point_with_its_affixes() {
        let mut harness = Harness::new();
        loaded(&mut harness, HUNT_CLUE_GROUPS[0], HUNT_MONSTERS);

        let spawned = spawns(&mut harness, HUNT_CLUE_GROUPS[0], &[1, 2, 3, 4]);

        let revise = BLOSSOM_REVISE_LEVEL;
        assert_eq!(spawned.len(), 3);
        assert_eq!(
            spawned[0],
            clue_monster(1, HUNT_CLUE_MONSTER, 1 + revise, vec![HUNT_CLUE_AFFIX])
        );
        let mut others: Vec<u32> = spawned[1..].iter().map(|spawn| spawn.config_id.0).collect();
        others.sort_unstable();
        assert_eq!(others, HUNT_OTHER_MONSTERS);
        for (spawn, point) in spawned[1..].iter().zip([2, 3]) {
            let expected = clue_monster(point, spawn.config_id.0, 2 + revise, Vec::new());
            assert_eq!(*spawn, expected);
        }
    }

    #[test]
    fn a_clue_group_draws_no_more_than_its_points_or_rows() {
        let mut harness = Harness::new();
        loaded(&mut harness, HUNT_CLUE_GROUPS[1], HUNT_MONSTERS);

        let spawned = spawns(&mut harness, HUNT_CLUE_GROUPS[1], &[8, 9]);

        assert_eq!(spawned.len(), 2);
        assert_eq!(spawned[0].config_id, ConfigId(HUNT_CLUE_MONSTER));
        assert!(HUNT_OTHER_MONSTERS.contains(&spawned[1].config_id.0));
        assert_eq!(spawned[1].point, ConfigId(9));
    }

    #[test]
    fn a_clue_gather_group_puts_its_clue_gather_on_a_point() {
        let mut harness = Harness::new();
        loaded(&mut harness, HUNT_GATHER_GROUP, HUNT_GATHERS);

        let spawned = spawns(&mut harness, HUNT_GATHER_GROUP, &[5, 6]);

        let gather = ClueSpawn {
            point: ConfigId(5),
            config_id: ConfigId(HUNT_CLUE_GATHER),
            kind: ClueSpawnKind::Gather { gather_id: HUNT_GATHER_ID },
        };
        assert_eq!(spawned, [gather]);
    }

    #[test]
    fn the_final_group_puts_the_bounty_monster_on_one_point_at_its_revised_level() {
        let mut harness = Harness::new();
        loaded(&mut harness, HUNT_FINAL_GROUP, 10001);

        let spawned = spawns(&mut harness, HUNT_FINAL_GROUP, &[7, 8, 9]);

        assert_eq!(spawned.len(), 1);
        assert!([7, 8, 9].contains(&spawned[0].point.0));
        let bounty = ClueSpawnKind::Monster {
            monster_id: MonsterId(22110301),
            level: 3 + BLOSSOM_REVISE_LEVEL,
            affixes: vec![HUNT_BOUNTY_AFFIX],
            pose: HUNT_BOUNTY_POSE,
            level_route_id: HUNT_BOUNTY_ROUTE,
        };
        assert_eq!(
            (spawned[0].config_id, &spawned[0].kind),
            (ConfigId(10001), &bounty)
        );
    }

    #[test]
    fn no_begun_chase_spawns_nothing_and_another_group_is_refused() {
        let mut harness = Harness::new();
        let player = harness.player;
        let draw = |harness: &mut Harness, group| {
            clue_spawns(&mut harness.world, player, group, &points(&[1, 2]))
        };
        assert_eq!(draw(&mut harness, HUNT_CLUE_GROUPS[0]), Ok(None));

        loaded(&mut harness, HUNT_CLUE_GROUPS[0], HUNT_MONSTERS);
        let mut hunt = harness.world.get_mut::<OngoingHunt>(player).unwrap();
        hunt.started = false;
        assert_eq!(draw(&mut harness, HUNT_CLUE_GROUPS[0]), Ok(None));

        loaded(&mut harness, HUNT_CLUE_GROUPS[0], HUNT_MONSTERS);
        let refused = Err(ClueRefusal::NotTheLoadedGroup);
        assert_eq!(draw(&mut harness, HUNT_CLUE_GROUPS[1]), refused);
        let none = clue_spawns(&mut harness.world, player, HUNT_CLUE_GROUPS[0], &[]);
        assert_eq!(none, Err(ClueRefusal::NoPoints));

        loaded(&mut harness, HUNT_CLUE_GROUPS[0], 999);
        let refused = Err(ClueRefusal::NoClueRows);
        assert_eq!(draw(&mut harness, HUNT_CLUE_GROUPS[0]), refused);

        loaded(&mut harness, GroupId(1), HUNT_MONSTERS);
        let refused = Err(ClueRefusal::NotAHuntingGroup);
        assert_eq!(draw(&mut harness, GroupId(1)), refused);

        loaded(&mut harness, HUNT_INTERACT_GROUP, HUNT_MONSTERS);
        assert_eq!(
            draw(&mut harness, HUNT_INTERACT_GROUP),
            Ok(Some(Vec::new()))
        );
    }

    #[test]
    fn extra_suites_are_the_bounty_monsters_on_its_final_group_only() {
        let mut harness = Harness::new();
        let player = harness.player;
        assert!(extra_suites(&harness.world, player, HUNT_FINAL_GROUP).is_empty());

        loaded(&mut harness, HUNT_CLUE_GROUPS[0], HUNT_MONSTERS);
        assert!(extra_suites(&harness.world, player, HUNT_CLUE_GROUPS[0]).is_empty());

        loaded(&mut harness, HUNT_FINAL_GROUP, 10001);
        let suites = extra_suites(&harness.world, player, HUNT_FINAL_GROUP);
        assert_eq!(suites, HUNT_BOUNTY_SUITES);
        assert!(extra_suites(&harness.world, player, HUNT_CLUE_GROUPS[0]).is_empty());
    }

    fn hunting(harness: &Harness) -> Hunting {
        harness
            .world
            .get::<Hunting>(harness.player)
            .unwrap()
            .clone()
    }

    fn ongoing(harness: &Harness) -> Option<OngoingHunt> {
        harness.world.get::<OngoingHunt>(harness.player).cloned()
    }

    fn offer(harness: &Harness, difficulty: HuntingDifficulty) -> HuntingOffer {
        let offers = hunting(harness).offers;
        *offers
            .iter()
            .find(|offer| offer.difficulty == difficulty)
            .unwrap()
    }

    fn pair_proto(pair: HuntingPair) -> Option<PairProto> {
        Some(PairProto {
            refresh_id: pair.refresh_id,
            monster_config_id: pair.monster,
            ..PairProto::default()
        })
    }

    /// An open city at level 2, its hunter page open.
    fn ready() -> Harness {
        let mut harness = Harness::new();
        harness.open_city();
        reputation::add_exp(&mut harness.world, harness.player, CityId(CITY), 100);

        harness
    }

    fn take(harness: &mut Harness, pair: HuntingPair) -> i32 {
        let req = TakeHuntingOfferReq {
            city_id: CITY,
            hunting_pair: pair_proto(pair),
            ..TakeHuntingOfferReq::default()
        };
        let retcode = harness.call(on_take_offer, req).retcode;
        harness.settle();

        retcode
    }

    fn claim(harness: &mut Harness, pair: HuntingPair) -> i32 {
        let req = GetHuntingOfferRewardReq {
            city_id: CITY,
            hunting_pair: pair_proto(pair),
            ..GetHuntingOfferRewardReq::default()
        };
        let retcode = harness.call(on_get_reward, req).retcode;
        harness.settle();

        retcode
    }

    /// Takes the easy bounty and walks into its region, which starts the chase.
    fn chase(harness: &mut Harness) -> HuntingPair {
        chase_at(harness, HuntingDifficulty::Easy)
    }

    fn chase_at(harness: &mut Harness, difficulty: HuntingDifficulty) -> HuntingPair {
        let pair = offer(harness, difficulty).pair;
        take(harness, pair);
        harness.move_avatar(Some(HUNT_CENTER));
        let now = harness.world.resource::<WallClock>().now();
        harness.advance_to(now.0 + 1000);

        pair
    }

    /// Chases the bounty of `difficulty` past its one clue, so its final group is loaded.
    fn reach_final(harness: &mut Harness, difficulty: HuntingDifficulty) -> HuntingPair {
        let pair = chase_at(harness, difficulty);
        let clue = ongoing(harness).unwrap().loaded_group.unwrap();
        on_clue_finished(&mut harness.world, harness.player, clue);
        harness.settle();

        pair
    }

    fn ability(uid: Uid, change: AbilityChange) -> HuntingAbilityGroup {
        HuntingAbilityGroup {
            uid,
            ability_group: HUNT_ABILITY.to_owned(),
            change,
        }
    }

    fn registered(harness: &Harness) -> Vec<GroupId> {
        let mut groups = Vec::new();
        for request in harness.intents_of::<GroupRequest>() {
            if let GroupRequest::Register { groups: added, .. } = request {
                let ours = added.into_iter().filter(|group| group.0 / 1000 == 133002);
                groups.extend(ours);
            }
        }

        groups
    }

    #[test]
    fn login_offers_one_bounty_per_difficulty_of_each_city() {
        let harness = Harness::new();

        let offers = hunting(&harness).offers;
        let difficulties: Vec<_> = offers.iter().map(|offer| offer.difficulty).collect();
        assert_eq!(difficulties, HuntingDifficulty::ALL);
        assert!(
            offers
                .iter()
                .all(|offer| offer.state == OfferState::Unstarted)
        );
        assert!(hunting(&harness).new_hunting);
    }

    #[test]
    fn offers_stamped_in_a_later_week_hold_until_that_week_has_passed() {
        let mut harness = Harness::new();
        let player = harness.player;
        let now = harness.world.resource::<WallClock>().now();
        let later = u32::try_from(now.0 / 1000 + 14 * 86_400).unwrap();
        let mut record = harness.world.get_mut::<Hunting>(player).unwrap();
        record.last_refresh = later;
        record.new_hunting = false;

        try_refresh(&mut harness.world, player);
        let held = hunting(&harness);
        harness.advance_to(now.0 + 21 * 86_400_000);
        try_refresh(&mut harness.world, player);

        assert_eq!((held.new_hunting, held.last_refresh), (false, later));
        assert!(hunting(&harness).new_hunting);
    }

    #[test]
    fn the_offer_list_needs_the_hunter_page() {
        let mut harness = Harness::new();
        harness.open_city();
        let req = GetCityHuntingOfferReq { city_id: CITY, ..GetCityHuntingOfferReq::default() };

        let closed = harness.call(on_get_offer, req.clone());
        reputation::add_exp(&mut harness.world, harness.player, CityId(CITY), 100);
        let open = harness.call(on_get_offer, req);

        assert_eq!(closed.retcode, Retcode::CITY_REPUTATION_ENTRANCE_NOT_OPEN.0);
        assert_eq!(open.retcode, 0);
        assert_eq!(open.hunting_offer_list.len(), 3);
        assert_ne!(open.next_refresh_time, 0);
    }

    #[test]
    fn taking_an_offer_waits_for_the_region_before_any_group_loads() {
        let mut harness = ready();
        let pair = offer(&harness, HuntingDifficulty::Easy).pair;

        let first = take(&mut harness, pair);
        let twice = take(&mut harness, pair);

        assert_eq!((first, twice), (0, Retcode::HUNTING_CANNOT_TAKE_TWICE.0));
        assert_eq!(
            offer(&harness, HuntingDifficulty::Easy).state,
            OfferState::Started
        );
        assert!(!ongoing(&harness).unwrap().started);
        assert!(registered(&harness).is_empty());
        assert!(!hunting(&harness).new_hunting);
    }

    #[test]
    fn the_area_check_stops_once_the_chase_starts() {
        let mut harness = ready();
        let pair = offer(&harness, HuntingDifficulty::Easy).pair;
        take(&mut harness, pair);
        let check = ongoing(&harness).unwrap().area_check.unwrap();

        harness.move_avatar(Some(HUNT_CENTER));
        let now = harness.world.resource::<WallClock>().now();
        harness.advance_to(now.0 + 1000);

        assert!(ongoing(&harness).unwrap().started);
        assert_eq!(ongoing(&harness).unwrap().area_check, None);
        assert!(!cancel(&mut harness.world, check));
    }

    #[test]
    fn retaking_or_giving_up_leaves_no_area_check_behind() {
        let mut harness = ready();
        let easy = offer(&harness, HuntingDifficulty::Easy).pair;
        take(&mut harness, easy);
        let first = ongoing(&harness).unwrap().area_check.unwrap();
        let medium = offer(&harness, HuntingDifficulty::Medium).pair;
        take(&mut harness, medium);
        let second = ongoing(&harness).unwrap().area_check.unwrap();

        let req = HuntingGiveUpReq {
            hunting_pair: pair_proto(medium),
            ..HuntingGiveUpReq::default()
        };
        harness.call(on_give_up, req);

        assert!(!cancel(&mut harness.world, first));
        assert!(!cancel(&mut harness.world, second));
    }

    #[test]
    fn entering_the_region_loads_the_first_clue_and_starts_the_clock() {
        let mut harness = ready();

        chase(&mut harness);

        let hunt = ongoing(&harness).unwrap();
        assert!(hunt.started);
        assert_eq!(hunt.destination, Some(HUNT_FINAL_GROUP));
        assert_eq!(hunt.loaded_group, Some(HUNT_CLUE_GROUPS[0]));
        assert_eq!(registered(&harness), [hunt.loaded_group.unwrap()]);
        let start = harness.sent_of::<HuntingStartNotify>();
        assert_eq!(start.len(), 1);
        assert!(!start[0].is_final);
        assert_eq!(start[0].fail_time, hunt.fail_at);
    }

    #[test]
    fn a_clue_counts_only_ahead_between_half_the_radius_and_the_radius() {
        let avatar = Some(Vec3::new(0.0, 0.0, 0.0));
        let target = Some(Vec3::new(0.0, 0.0, 200.0));
        let at = |x, z| Some(Vec3::new(x, 0.0, z));

        assert!(in_sector_ring(avatar, target, at(0.0, 70.0), 100.0));
        assert!(in_sector_ring(avatar, target, at(20.0, 70.0), 100.0));
        assert!(!in_sector_ring(avatar, target, at(0.0, -70.0), 100.0));
        assert!(!in_sector_ring(avatar, target, at(50.0, 50.0), 100.0));
        assert!(!in_sector_ring(avatar, target, at(0.0, 40.0), 100.0));
        assert!(!in_sector_ring(avatar, target, at(0.0, 110.0), 100.0));
        assert!(!in_sector_ring(avatar, None, at(0.0, 70.0), 100.0));
    }

    #[test]
    fn a_relog_with_a_taken_offer_sends_the_ongoing_bounty_in_the_burst() {
        let mut harness = ready();
        let pair = offer(&harness, HuntingDifficulty::Easy).pair;
        take(&mut harness, pair);
        let player = harness.player;
        harness.world.entity_mut(player).remove::<OngoingHunt>();

        harness.relogin();
        harness.registry.run_login_burst(&mut harness.world, player);

        let expected = HuntingOngoingNotify {
            hunting_pair: pair_proto(pair),
            ..HuntingOngoingNotify::default()
        };
        assert_eq!(harness.sent_of::<HuntingOngoingNotify>(), [expected]);
    }

    #[test]
    fn leaving_a_scene_fails_a_begun_chase() {
        let mut harness = ready();
        let pair = chase(&mut harness);

        on_left_scene(&mut harness.world, harness.player);
        harness.settle();

        assert_eq!(ongoing(&harness), None);
        assert_eq!(
            offer(&harness, HuntingDifficulty::Easy).state,
            OfferState::Unstarted
        );
        let failed = harness.sent_of::<HuntingFailNotify>();
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].hunting_pair, pair_proto(pair));
    }

    #[test]
    fn leaving_before_the_region_keeps_the_offer_and_the_main_scene_resumes_the_poll() {
        let mut harness = ready();
        let pair = offer(&harness, HuntingDifficulty::Easy).pair;
        take(&mut harness, pair);

        on_left_scene(&mut harness.world, harness.player);
        harness.settle();
        let left = ongoing(&harness);
        on_entered_main_scene(&mut harness.world, harness.player);
        harness.settle();

        assert_eq!(left, None);
        let hunt = ongoing(&harness).unwrap();
        assert_eq!(hunt.pair, pair);
        assert!(!hunt.started);
        assert!(hunt.area_check.is_some());
        assert!(harness.sent_of::<HuntingFailNotify>().is_empty());
    }

    #[test]
    fn entering_the_main_scene_leaves_a_live_chase_of_the_started_offer_alone() {
        let mut harness = ready();
        chase(&mut harness);
        let before = ongoing(&harness).unwrap();

        on_entered_main_scene(&mut harness.world, harness.player);
        harness.settle();

        assert_eq!(ongoing(&harness), Some(before));
    }

    #[test]
    fn the_ongoing_notify_carries_a_started_chase_and_skips_a_finished_one() {
        let mut harness = ready();
        let pair = chase(&mut harness);
        let hunt = ongoing(&harness).unwrap();
        harness.sent();

        notify_ongoing(&mut harness.world, harness.player);
        let started = harness.sent_of::<HuntingOngoingNotify>();
        on_clue_finished(
            &mut harness.world,
            harness.player,
            hunt.loaded_group.unwrap(),
        );
        on_monster_died(
            &mut harness.world,
            harness.player,
            HUNT_FINAL_GROUP,
            pair.monster,
        );
        harness.sent();
        notify_ongoing(&mut harness.world, harness.player);

        let clue = Vector {
            x: HUNT_CENTER.x,
            y: HUNT_CENTER.y,
            z: HUNT_CENTER.z + 70.0,
            ..Vector::default()
        };
        let expected = HuntingOngoingNotify {
            hunting_pair: pair_proto(pair),
            next_position: Some(clue),
            is_started: true,
            is_final: false,
            finish_clue_count: 0,
            fail_time: hunt.fail_at,
            ..HuntingOngoingNotify::default()
        };
        assert_eq!(started, [expected]);
        assert!(harness.sent_of::<HuntingOngoingNotify>().is_empty());
    }

    #[test]
    fn the_last_clue_reveals_the_final_group() {
        let mut harness = ready();
        chase(&mut harness);
        let clue = ongoing(&harness).unwrap().loaded_group.unwrap();

        on_clue_finished(&mut harness.world, harness.player, clue);
        harness.settle();

        let hunt = ongoing(&harness).unwrap();
        assert_eq!(hunt.loaded_group, Some(HUNT_FINAL_GROUP));
        let pair = offer(&harness, HuntingDifficulty::Easy).pair;
        assert_eq!(hunt.ref_index, pair.monster);
        let reveal = harness.sent_of::<HuntingRevealFinalNotify>();
        assert_eq!(reveal[0].finished_group_id, clue.0);
        assert!(
            harness
                .intents_of::<GroupRequest>()
                .iter()
                .any(|request| matches!(
                    request,
                    GroupRequest::Unregister { groups, force: true, .. } if groups == &[clue]
                ))
        );
    }

    #[test]
    fn the_bounty_monster_succeeds_and_its_reward_pays_once_then_redraws_the_slot() {
        let mut harness = ready();
        let pair = chase(&mut harness);
        let clue = ongoing(&harness).unwrap().loaded_group.unwrap();
        on_clue_finished(&mut harness.world, harness.player, clue);

        on_monster_died(
            &mut harness.world,
            harness.player,
            HUNT_FINAL_GROUP,
            pair.monster,
        );
        harness.settle();
        let succeeded = offer(&harness, HuntingDifficulty::Easy).state;
        let first = claim(&mut harness, pair);
        let again = claim(&mut harness, pair);

        assert_eq!(succeeded, OfferState::Succeeded);
        assert_eq!(harness.sent_of::<HuntingSuccessNotify>().len(), 1);
        assert_eq!((first, again), (0, Retcode::FAIL.0));
        assert_eq!(harness.count(GEM), HUNT_GEMS);
        assert_eq!(hunting(&harness).week_finished, [pair]);
        assert!(ongoing(&harness).is_none());
        assert_eq!(
            offer(&harness, HuntingDifficulty::Easy).state,
            OfferState::Unstarted
        );
    }

    #[test]
    fn the_bounty_fails_at_its_time_limit() {
        let mut harness = ready();
        chase(&mut harness);
        let fail_at = ongoing(&harness).unwrap().fail_at;

        harness.advance_to(u64::from(fail_at) * 1000);

        assert!(ongoing(&harness).is_none());
        assert_eq!(harness.sent_of::<HuntingFailNotify>().len(), 1);
        assert_eq!(
            offer(&harness, HuntingDifficulty::Easy).state,
            OfferState::Unstarted
        );
        assert!(harness.intents_of::<NotifyHuntingFinal>().is_empty());
    }

    #[test]
    fn a_clock_set_back_keeps_the_chase_its_remaining_time_and_resends_it() {
        let mut harness = ready();
        chase(&mut harness);
        let fail_at = ongoing(&harness).unwrap().fail_at;
        harness.sent();

        let now = harness.world.resource::<WallClock>().now();
        rewind_wall_clock(
            &mut harness.world,
            now.saturating_sub(Duration::from_secs(3600)),
        );
        harness.settle();
        let resent = harness.sent_of::<HuntingOngoingNotify>();
        let moved = fail_at - 3600;
        harness.advance_to(u64::from(moved) * 1000 - 1000);
        let before_the_end = ongoing(&harness).map(|hunt| hunt.fail_at);
        harness.advance_to(u64::from(moved) * 1000);

        assert_eq!(resent.len(), 1);
        assert_eq!(resent[0].fail_time, moved);
        assert_eq!(before_the_end, Some(moved));
        assert!(ongoing(&harness).is_none());
        assert_eq!(harness.sent_of::<HuntingFailNotify>().len(), 1);
    }

    #[test]
    fn a_refresh_cond_needs_its_game_hours_or_its_weather() {
        let cond = |cond_type: HuntingRefreshCondType, param: &[u32]| HuntingRefreshCond {
            cond_type,
            param: param.to_vec(),
        };
        let time = [cond(HuntingRefreshCondType::Time, &[6, 18])];
        let weather = [cond(HuntingRefreshCondType::Weather, &[2])];
        let malformed = [cond(HuntingRefreshCondType::Time, &[6])];
        let empty = vec![HuntingRefreshCond::default(); 2];

        assert!(refresh_conds_met(&time, Some(6), None));
        assert!(!refresh_conds_met(&time, Some(18), None));
        assert!(!refresh_conds_met(&time, None, None));
        assert!(refresh_conds_met(&weather, None, Some(2)));
        assert!(!refresh_conds_met(&weather, Some(8), Some(3)));
        assert!(!refresh_conds_met(&malformed, Some(8), None));
        assert!(refresh_conds_met(&empty, None, None));
    }

    #[test]
    fn the_chase_waits_in_the_region_until_its_refresh_conds_hold() {
        let mut harness = ready();
        harness.set_game_hour(Some(HUNT_HOURS[1]));

        chase_at(&mut harness, HuntingDifficulty::Hard);
        let too_late = ongoing(&harness).unwrap().started;
        harness.set_game_hour(Some(HUNT_HOURS[0]));
        let now = harness.world.resource::<WallClock>().now();
        harness.advance_to(now.0 + 1000);

        assert!(!too_late);
        assert!(ongoing(&harness).unwrap().started);
    }

    #[test]
    fn a_replaced_clue_group_gives_way_to_a_safe_clue_group() {
        let mut harness = ready();
        chase(&mut harness);
        let clue = ongoing(&harness).unwrap().loaded_group.unwrap();
        let player = harness.player;

        on_groups_replaced(&mut harness.world, player, &[GroupId(1)]);
        let untouched = ongoing(&harness).unwrap().loaded_group;
        on_groups_replaced(&mut harness.world, player, &[GroupId(1), clue]);
        harness.settle();

        let hunt = ongoing(&harness).unwrap();
        assert_eq!(untouched, Some(clue));
        assert_eq!(hunt.loaded_group, Some(HUNT_SAFE_CLUE_GROUP));
        assert_eq!(hunt.ref_index, HUNT_MONSTERS);
        assert!(!hunt.chosen.contains(&clue));
        assert_eq!(registered(&harness), [clue, HUNT_SAFE_CLUE_GROUP]);
    }

    #[test]
    fn a_replaced_final_group_gives_way_to_a_safe_destination_that_still_succeeds() {
        let mut harness = ready();
        let pair = reach_final(&mut harness, HuntingDifficulty::Easy);
        let player = harness.player;

        on_groups_replaced(&mut harness.world, player, &[HUNT_FINAL_GROUP]);
        let hunt = ongoing(&harness).unwrap();
        on_monster_died(
            &mut harness.world,
            player,
            HUNT_SAFE_FINAL_GROUP,
            pair.monster,
        );
        harness.settle();

        assert_eq!(hunt.loaded_group, Some(HUNT_SAFE_FINAL_GROUP));
        assert_eq!(hunt.ref_index, pair.monster);
        assert_eq!(
            offer(&harness, HuntingDifficulty::Easy).state,
            OfferState::Succeeded
        );
    }

    #[test]
    fn the_finish_type_picks_between_the_bounty_kill_and_the_final_group_clear() {
        let mut target = ready();
        reach_final(&mut target, HuntingDifficulty::Easy);
        let mut all = ready();
        let all_pair = reach_final(&mut all, HuntingDifficulty::Medium);

        let player = target.player;
        on_group_monsters_cleared(&mut target.world, player, HUNT_FINAL_GROUP);
        let player = all.player;
        on_monster_died(&mut all.world, player, HUNT_FINAL_GROUP, all_pair.monster);
        let killed = offer(&all, HuntingDifficulty::Medium).state;
        on_group_monsters_cleared(&mut all.world, player, HUNT_FINAL_GROUP);

        assert_eq!(
            offer(&target, HuntingDifficulty::Easy).state,
            OfferState::Started
        );
        assert_eq!(killed, OfferState::Started);
        assert_eq!(
            offer(&all, HuntingDifficulty::Medium).state,
            OfferState::Succeeded
        );
    }

    #[test]
    fn a_success_tells_the_final_group_and_settles_as_finished() {
        let mut harness = ready();
        let pair = reach_final(&mut harness, HuntingDifficulty::Easy);
        let player = harness.player;

        on_monster_died(&mut harness.world, player, HUNT_FINAL_GROUP, pair.monster);
        harness.settle();

        let told = NotifyHuntingFinal { group_id: HUNT_FINAL_GROUP, succeeded: true };
        let finished = HuntingSettled { uid: UID, outcome: HuntingOutcome::Finished };
        assert_eq!(harness.intents_of::<NotifyHuntingFinal>(), [told]);
        assert_eq!(harness.events_of::<HuntingSettled>(), [finished]);
    }

    #[test]
    fn a_time_out_tells_a_loaded_final_group_and_settles_as_failed() {
        let mut harness = ready();
        reach_final(&mut harness, HuntingDifficulty::Easy);
        let fail_at = ongoing(&harness).unwrap().fail_at;

        harness.advance_to(u64::from(fail_at) * 1000);

        let told = NotifyHuntingFinal { group_id: HUNT_FINAL_GROUP, succeeded: false };
        let failed = HuntingSettled { uid: UID, outcome: HuntingOutcome::Failed };
        assert_eq!(harness.intents_of::<NotifyHuntingFinal>(), [told]);
        assert_eq!(harness.events_of::<HuntingSettled>(), [failed]);
    }

    #[test]
    fn the_bounty_ability_group_follows_the_owner_from_take_to_claim() {
        let mut harness = ready();
        let pair = reach_final(&mut harness, HuntingDifficulty::Easy);
        let player = harness.player;
        on_monster_died(&mut harness.world, player, HUNT_FINAL_GROUP, pair.monster);
        harness.settle();
        let before_claim = harness.intents_of::<HuntingAbilityGroup>();

        claim(&mut harness, pair);

        let attach = ability(UID, AbilityChange::Attach);
        let detach = ability(UID, AbilityChange::Detach);
        assert_eq!(before_claim, std::slice::from_ref(&attach));
        assert_eq!(
            harness.intents_of::<HuntingAbilityGroup>(),
            [attach, detach]
        );
    }

    #[test]
    fn guests_hold_the_ability_group_while_the_chase_runs() {
        let mut harness = ready();
        harness.add_guest(GUEST);
        let pair = reach_final(&mut harness, HuntingDifficulty::Easy);
        let late = harness.add_guest(LATE_GUEST);
        let player = harness.player;

        on_guest_entered(&mut harness.world, player, late);
        on_monster_died(&mut harness.world, player, HUNT_FINAL_GROUP, pair.monster);
        on_guest_entered(&mut harness.world, player, late);
        harness.settle();

        let mut guests: BTreeMap<Uid, Vec<AbilityChange>> = BTreeMap::new();
        for intent in harness.intents_of::<HuntingAbilityGroup>() {
            assert_eq!(intent.ability_group, HUNT_ABILITY);
            if intent.uid != UID {
                guests.entry(intent.uid).or_default().push(intent.change);
            }
        }
        let held = vec![AbilityChange::Attach, AbilityChange::Detach];
        assert_eq!(
            guests,
            BTreeMap::from([(GUEST, held.clone()), (LATE_GUEST, held)])
        );
    }

    #[test]
    fn the_final_group_puts_the_associated_monster_group_on_the_other_points() {
        let mut harness = Harness::new();
        loaded(&mut harness, HUNT_FINAL_GROUP, HUNT_ALL_BOUNTY);
        let player = harness.player;
        let mut hunt = harness.world.get_mut::<OngoingHunt>(player).unwrap();
        hunt.pair.monster = HUNT_ALL_BOUNTY;

        let spawned = spawns(&mut harness, HUNT_FINAL_GROUP, &[1, 2, 3, 4, 5]);
        let short = spawns(&mut harness, HUNT_FINAL_GROUP, &[1, 2]);

        let points: BTreeSet<ConfigId> = spawned.iter().map(|spawn| spawn.point).collect();
        assert_eq!((spawned.len(), points.len(), short.len()), (4, 4, 2));
        assert_eq!(spawned[0].config_id, ConfigId(HUNT_ALL_BOUNTY));
        let revise = BLOSSOM_REVISE_LEVEL;
        let associated = [
            (HUNT_CLUE_MONSTER, 1),
            (HUNT_OTHER_MONSTERS[0], 2),
            (HUNT_OTHER_MONSTERS[1], 2),
        ];
        for (spawn, (config_id, level)) in spawned[1..].iter().zip(associated) {
            let expected = clue_monster(spawn.point.0, config_id, level + revise, Vec::new());
            assert_eq!(*spawn, expected);
        }
    }

    #[test]
    fn giving_up_needs_a_started_offer() {
        let mut harness = ready();
        let pair = offer(&harness, HuntingDifficulty::Easy).pair;
        let give_up = |harness: &mut Harness| {
            let req = HuntingGiveUpReq {
                hunting_pair: pair_proto(pair),
                ..HuntingGiveUpReq::default()
            };
            harness.call(on_give_up, req).retcode
        };

        let unstarted = give_up(&mut harness);
        take(&mut harness, pair);
        let started = give_up(&mut harness);

        assert_eq!(unstarted, Retcode::HUNTING_NOT_TAKE_OFFER.0);
        assert_eq!(started, 0);
        assert!(ongoing(&harness).is_none());
        assert!(harness.events_of::<HuntingSettled>().is_empty());
    }

    #[test]
    fn the_weekly_cap_refuses_another_take() {
        let mut harness = ready();
        let mut record = hunting(&harness);
        record.week_finished = vec![HuntingPair::default(); 3];
        harness.world.entity_mut(harness.player).insert(record);

        let hard = offer(&harness, HuntingDifficulty::Hard).pair;
        let refused = take(&mut harness, hard);

        assert_eq!(refused, Retcode::HUNTING_ALREADY_FINISH_OFFER_LIMIT.0);
    }

    #[test]
    fn a_daily_refresh_queued_before_the_player_despawned_is_dropped() {
        let mut harness = Harness::new();
        let player = harness.player;
        let refresh = PlayerEventKind::DailyRefresh { boundaries: 1 };
        open_shen_player_core::event::emit_player(&mut harness.world, player, refresh);
        harness.world.despawn(player);

        harness.settle();

        assert!(harness.sent().is_empty());
    }
}
