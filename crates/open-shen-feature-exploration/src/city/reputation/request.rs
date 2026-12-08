//! City reputation requests: the bulletin board each city offers.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::item::ActionReason;
use open_shen_player_quest::AcceptSource;
use open_shen_player_quest::event::ParentQuestStateChanged;
use open_shen_player_quest::state::ParentQuestState;
use open_shen_proto::game::{
    AcceptCityReputationRequestReq, AcceptCityReputationRequestRsp, ActionReasonType,
    CancelCityReputationRequestReq, CancelCityReputationRequestRsp, CityReputationRequestInfo,
    city_reputation_request_info::RequestInfo,
};
use open_shen_resources::{ConstValues, LocalTime, ReputationEntrance, ResourcePack};
use open_shen_types::{ItemLimitType, QuestId, Retcode, TimeZone, UnixMillis};
use tracing::warn;

use crate::city::reputation::{self, CityReputation, Reputation};
use crate::events::ReputationRequestFinished;
use crate::{CityId, conds, daily, reward};

/// Slot 0 is the history size, slot 1 the weekly bounty cap, slot 4 the forced refresh time.
pub(crate) const REPUTATION_PARAM: &str = "CONST_VALUE_CITY_REPUTATION_PARAM";

/// One drawn request.
///
/// Its quest is 0 until accepted and stays set once finished.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RequestSlot {
    pub quest: QuestId,
    pub reward_taken: bool,
}

/// Redraws an open city's requests in a new week or once past the forced time.
pub(crate) fn try_refresh(world: &mut World, player: Entity, city: CityId) {
    if reputation::check_open(world, player, city).is_err() {
        return;
    }

    let Some(record) = reputation::record(world, player, city) else {
        return;
    };

    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let last = UnixMillis(u64::from(record.last_request_refresh) * 1000);
    let data = world.resource::<GameData>().0.clone();
    let forced = forced_refresh_time(&data.item().const_values, rules.timezone);

    if refresh_due(last, now, forced, rules) {
        refresh(world, player, city, record);
    }
}

/// A new week has begun, or the forced time passed since the last draw.
fn refresh_due(
    last: UnixMillis,
    now: UnixMillis,
    forced: Option<UnixMillis>,
    rules: DailyRules,
) -> bool {
    let forced_passed = forced.is_some_and(|at| at > last && at <= now);
    daily::new_week(last, now, rules) || forced_passed
}

/// Slot 4 of the param in the region's zone, `None` while it is blank, as in 7.2.
fn forced_refresh_time(consts: &ConstValues, zone: TimeZone) -> Option<UnixMillis> {
    let slot = consts.get(REPUTATION_PARAM)?.get(4)?;
    if slot.is_empty() {
        return None;
    }

    let Some(at) = LocalTime::parse(slot) else {
        warn!("{REPUTATION_PARAM} slot 4 `{slot}` is not a time; no forced refresh");
        return None;
    };

    Some(at.in_zone(zone))
}

/// Refreshes every city, on login and on the daily refresh.
pub(crate) fn refresh_all(world: &mut World, player: Entity) {
    let cities: Vec<CityId> = world
        .get::<Reputation>(player)
        .map(|records| records.0.keys().copied().collect())
        .unwrap_or_default();
    for city in cities {
        try_refresh(world, player, city);
    }
}

/// Redraws a city's requests.
///
/// A level with no requests leaves the week undrawn.
fn refresh(world: &mut World, player: Entity, city: CityId, mut record: CityReputation) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let Some(level) = tables.reputation_levels.get((city.0, record.level)) else {
        return;
    };

    if level.request_num == 0 {
        return;
    }

    retire_requests(world, player, &data, &mut record);

    let request_num = level.request_num as usize;
    let npcs = candidate_npcs(&data, level.request_group_id, request_num, &mut record);
    let picked = select(world, npcs, request_num);
    for requests in picked {
        if let Some(request_id) = pick_weighted(world, &requests) {
            record.requests.insert(request_id, RequestSlot::default());
        }
    }

    reputation::store(world, player, city, record);
}

/// Moves last week's requests into the history and cancels the accepted ones' quests.
fn retire_requests(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    record: &mut CityReputation,
) {
    let history_size = data.item().const_values.u32_at(REPUTATION_PARAM, 0);
    let history_size = history_size.unwrap_or(0) as usize;
    let now_secs = world.resource::<WallClock>().now().0 / 1000;

    record.history.extend(record.requests.keys());
    while record.history.len() > history_size {
        record.history.pop_front();
    }

    record.last_request_refresh = u32::try_from(now_secs).unwrap_or(u32::MAX);
    record.new_request = true;
    let accepted: Vec<QuestId> = record
        .requests
        .values()
        .map(|slot| slot.quest)
        .filter(|quest| quest.0 != 0)
        .collect();
    record.requests.clear();
    cancel_quests(world, player, data, &accepted);
}

/// The weighted requests per npc of the level's group, in npc id order.
///
/// A history from another group, or one that leaves too few npcs, is dropped first.
fn candidate_npcs(
    data: &ResourcePack,
    group: u32,
    request_num: usize,
    record: &mut CityReputation,
) -> Vec<Vec<(u32, u32)>> {
    let tables = data.exploration();
    let front_group = record
        .history
        .front()
        .map(|id| tables.reputation_requests.get(*id).map(|row| row.group_id));
    if front_group.is_some_and(|front| front != Some(group)) {
        record.history.clear();
    }

    let mut npcs = candidates(data, group, record);
    if npcs.len() < request_num && !record.history.is_empty() {
        record.history.clear();
        npcs = candidates(data, group, record);
    }

    npcs
}

/// Cancels the parent quest of every accepted request.
fn cancel_quests(world: &mut World, player: Entity, data: &ResourcePack, quests: &[QuestId]) {
    for quest in quests {
        if let Some(sub) = data.quest().subs.get(*quest) {
            let _ = open_shen_player_quest::api::cancel_parent(world, player, sub.main);
        }
    }
}

/// Per npc, by npc id, its unused weighted requests.
fn candidates(data: &ResourcePack, group: u32, record: &CityReputation) -> Vec<Vec<(u32, u32)>> {
    let mut by_npc: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
    for row in data.exploration().reputation_requests.iter() {
        if row.group_id != group || row.weight == 0 || record.history.contains(&row.request_id) {
            continue;
        }
        if !data.quest().subs.contains(row.quest_id) {
            warn!(
                "request {}: quest {} has no pack data; not offered",
                row.request_id, row.quest_id.0
            );
            continue;
        }
        let npc = by_npc.entry(row.npc_id).or_default();
        npc.push((row.request_id, row.weight));
    }

    by_npc.into_values().collect()
}

/// Picks `count` distinct entries in their order, all of them if fewer.
pub(crate) fn select<T>(world: &mut World, entries: Vec<T>, count: usize) -> Vec<T> {
    if count >= entries.len() {
        return entries;
    }

    let mut rng = world.resource_mut::<WorldRng>();
    let total = entries.len();
    let mut picked = Vec::with_capacity(count);
    for (index, entry) in entries.into_iter().enumerate() {
        let remaining = u32::try_from(total - index).unwrap_or(u32::MAX);
        let wanted = u32::try_from(count - picked.len()).unwrap_or(u32::MAX);
        if rng.below(remaining) < wanted {
            picked.push(entry);
        }
    }

    picked
}

/// Picks one request by weight.
///
/// A zero total picks nothing.
fn pick_weighted(world: &mut World, requests: &[(u32, u32)]) -> Option<u32> {
    let total = requests
        .iter()
        .try_fold(0u32, |sum, &(_, weight)| sum.checked_add(weight))?;
    if total == 0 {
        return None;
    }

    let mut roll = world.resource_mut::<WorldRng>().below(total);
    for &(request_id, weight) in requests {
        if roll < weight {
            return Some(request_id);
        }
        roll -= weight;
    }

    None
}

/// Accepted requests in every city, finished ones included.
pub(crate) fn accepted_num(world: &World, player: Entity) -> u32 {
    let Some(records) = world.get::<Reputation>(player) else {
        return 0;
    };
    let accepted = records
        .0
        .values()
        .flat_map(|record| record.requests.values())
        .filter(|slot| slot.quest.0 != 0)
        .count();

    u32::try_from(accepted).unwrap_or(u32::MAX)
}

pub(crate) fn request_info(record: &CityReputation, is_open: bool) -> CityReputationRequestInfo {
    let mut info = CityReputationRequestInfo { is_open, ..CityReputationRequestInfo::default() };
    if is_open {
        info.request_info_list = record
            .requests
            .iter()
            .map(|(&request_id, slot)| RequestInfo {
                request_id,
                quest_id: slot.quest.0,
                is_taken_reward: slot.reward_taken,
                ..RequestInfo::default()
            })
            .collect();
    }

    info
}

/// Whether a city board holds the quest, what `QUEST_COND_CITY_REPUTATION_REQUEST` asks.
pub fn is_accepted_by_request(world: &World, player: Entity, quest: QuestId) -> bool {
    quest.0 != 0
        && world.get::<Reputation>(player).is_some_and(|records| {
            records
                .0
                .values()
                .any(|record| record.requests.values().any(|slot| slot.quest == quest))
        })
}

/// The checks accept and cancel share.
fn board_slot(
    world: &World,
    player: Entity,
    city: CityId,
    request_id: u32,
) -> Result<(CityReputation, RequestSlot), Retcode> {
    if !reputation::in_own_world(world, player) {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }

    let record = reputation::record(world, player, city).ok_or(Retcode::FAIL)?;
    reputation::check_open(world, player, city)?;
    if !reputation::is_entrance_open(world, player, city, ReputationEntrance::Request) {
        return Err(Retcode::CITY_REPUTATION_ENTRANCE_NOT_OPEN);
    }

    let slot = *record.requests.get(&request_id).ok_or(Retcode::FAIL)?;

    Ok((record, slot))
}

/// Accepts a request and starts its quest.
///
/// A quest that fails to start only logs a warning.
fn accept(world: &mut World, player: Entity, city: CityId, request_id: u32) -> Result<(), Retcode> {
    let (mut record, slot) = board_slot(world, player, city, request_id)?;
    if slot.quest.0 != 0 {
        return Err(Retcode::CITY_REPUTATION_ACCEPT_REQUEST);
    }

    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let level = tables
        .reputation_levels
        .get((city.0, record.level))
        .ok_or(Retcode::FAIL)?;
    if accepted_num(world, player) >= level.request_accept_num {
        return Err(Retcode::CITY_REPUTATION_ACCEPT_REQUEST_LIMIT);
    }

    let quest = tables
        .reputation_requests
        .get(request_id)
        .map(|row| row.quest_id)
        .filter(|quest| quest.0 != 0)
        .ok_or(Retcode::FAIL)?;

    let slot = RequestSlot { quest, ..slot };
    record.requests.insert(request_id, slot);
    record.new_request = false;
    reputation::store(world, player, city, record);

    let source = AcceptSource::Reputation;
    if let Err(error) = open_shen_player_quest::api::accept(world, player, quest, source) {
        warn!(
            "request {request_id}: quest {} did not start: {error}",
            quest.0
        );
    }

    Ok(())
}

pub(crate) fn on_accept(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AcceptCityReputationRequestReq,
) -> AcceptCityReputationRequestRsp {
    let result = accept(world, ctx.player, CityId(req.city_id), req.request_id);

    AcceptCityReputationRequestRsp {
        city_id: req.city_id,
        request_id: req.request_id,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..AcceptCityReputationRequestRsp::default()
    }
}

/// Cancels a request's quest.
///
/// The request stays on the board, free to accept again.
fn cancel(world: &mut World, player: Entity, city: CityId, request_id: u32) -> Result<(), Retcode> {
    let (mut record, slot) = board_slot(world, player, city, request_id)?;
    if slot.quest.0 == 0 {
        return Err(Retcode::CITY_REPUTATION_NOT_ACCEPT_REQUEST);
    }

    if slot.reward_taken {
        return Err(Retcode::CITY_REPUTATION_TAKEN_REQUEST_REWARD);
    }

    let data = world.resource::<GameData>().0.clone();
    let main = data
        .quest()
        .subs
        .get(slot.quest)
        .map(|sub| sub.main)
        .ok_or(Retcode::FAIL)?;
    if conds::parent_quest_finished(world, player, main) {
        return Err(Retcode::FAIL);
    }

    record.requests.insert(request_id, RequestSlot::default());
    reputation::store(world, player, city, record);
    let _ = open_shen_player_quest::api::cancel_parent(world, player, main);

    Ok(())
}

pub(crate) fn on_cancel(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CancelCityReputationRequestReq,
) -> CancelCityReputationRequestRsp {
    let result = cancel(world, ctx.player, CityId(req.city_id), req.request_id);

    CancelCityReputationRequestRsp {
        city_id: req.city_id,
        request_id: req.request_id,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..CancelCityReputationRequestRsp::default()
    }
}

/// Pays once the first request of each city that is on the finished parent quest.
pub(crate) fn on_parent_quest_state_changed(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state != ParentQuestState::Finished {
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let Some(records) = world.get::<Reputation>(player).cloned() else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let main_of = |quest: QuestId| data.quest().subs.get(quest).map(|sub| sub.main);

    for (city, mut record) in records.0 {
        let found = record
            .requests
            .iter_mut()
            .find(|(_, slot)| slot.quest.0 != 0 && main_of(slot.quest) == Some(event.main_id));
        let Some((&request_id, slot)) = found else {
            continue;
        };

        if slot.reward_taken {
            continue;
        }

        slot.reward_taken = true;
        reputation::store(world, player, city, record);

        let Some(row) = data.exploration().reputation_requests.get(request_id) else {
            continue;
        };
        let reason = ActionReason::limited(
            ActionReasonType::CITY_REPUTATION_REQUEST,
            ItemLimitType::CITY_REPUTATION_REQUEST,
        );
        reward::grant(world, player, row.reward_id, reason);

        let finished = ReputationRequestFinished { uid: event.uid, city_id: city, request_id };
        emit(world, finished);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{GetCityReputationInfoReq, GetCityReputationMapInfoRsp};
    use open_shen_resources::ConstValueRow;
    use open_shen_types::MainQuestId;

    use super::*;
    use crate::testing::*;

    fn city() -> CityId {
        CityId(CITY)
    }

    fn record(harness: &Harness) -> CityReputation {
        harness.world.get::<Reputation>(harness.player).unwrap().0[&city()].clone()
    }

    fn drawn(harness: &Harness) -> Vec<u32> {
        record(harness).requests.keys().copied().collect()
    }

    /// An open city at level 2, its request page open and its first week drawn.
    fn ready() -> Harness {
        let mut harness = Harness::new();
        harness.open_city();
        reputation::add_exp(&mut harness.world, harness.player, city(), 100);
        try_refresh(&mut harness.world, harness.player, city());

        harness
    }

    fn accept(harness: &mut Harness, request_id: u32) -> i32 {
        let req = AcceptCityReputationRequestReq {
            city_id: CITY,
            request_id,
            ..AcceptCityReputationRequestReq::default()
        };
        harness.call(on_accept, req).retcode
    }

    fn cancel(harness: &mut Harness, request_id: u32) -> i32 {
        let req = CancelCityReputationRequestReq {
            city_id: CITY,
            request_id,
            ..CancelCityReputationRequestReq::default()
        };
        harness.call(on_cancel, req).retcode
    }

    fn finish(harness: &mut Harness, request_id: u32) {
        let event = ParentQuestStateChanged {
            uid: UID,
            main_id: MainQuestId(request_id),
            state: ParentQuestState::Finished,
        };
        emit(&mut harness.world, event);
        harness.settle();
    }

    fn next_week(harness: &mut Harness) {
        let now = harness.world.resource::<WallClock>().now();
        harness.advance_to(now.0 + 7 * 86_400_000);
    }

    #[test]
    fn a_closed_city_draws_nothing() {
        let mut harness = Harness::new();
        try_refresh(&mut harness.world, harness.player, city());
        assert!(drawn(&harness).is_empty());
        assert_eq!(record(&harness).last_request_refresh, 0);
    }

    #[test]
    fn the_draw_takes_one_request_per_npc_and_flags_it_new() {
        let harness = ready();

        let requests = drawn(&harness);
        assert_eq!(requests.len(), 2);
        assert!(requests.iter().any(|id| NPC_1_REQUESTS.contains(id)));
        assert!(requests.iter().any(|id| NPC_2_REQUESTS.contains(id)));
        assert!(record(&harness).new_request);
    }

    #[test]
    fn a_request_without_quest_data_is_never_offered() {
        let mut harness = ready();

        for _ in 0..4 {
            assert!(!drawn(&harness).contains(&REQUEST_NO_QUEST));
            next_week(&mut harness);
            try_refresh(&mut harness.world, harness.player, city());
        }
    }

    #[test]
    fn requests_refresh_once_per_week() {
        let mut harness = ready();
        let first = record(&harness);

        try_refresh(&mut harness.world, harness.player, city());
        let same_week = record(&harness);
        next_week(&mut harness);
        try_refresh(&mut harness.world, harness.player, city());

        assert_eq!(same_week, first);
        assert!(record(&harness).last_request_refresh > first.last_request_refresh);
    }

    #[test]
    fn a_forced_refresh_time_redraws_once_inside_the_week() {
        let rules = DailyRules::default();
        let day = 86_400_000;
        let monday = daily::next_week_start(UnixMillis(0), rules);
        let at = |half_days: u64| UnixMillis(monday.0 + half_days * day / 2);
        let forced = Some(at(3));

        let before = refresh_due(at(2), at(2), forced, rules);
        let passed = refresh_due(at(2), at(4), forced, rules);
        let redrawn = refresh_due(at(4), at(6), forced, rules);
        let unset = refresh_due(at(2), at(4), None, rules);
        let next_week = refresh_due(at(4), at(14), forced, rules);

        assert!(!before && passed && !redrawn && !unset && next_week);
    }

    #[test]
    fn a_draw_stamped_in_a_later_week_holds_until_that_week_has_passed() {
        let rules = DailyRules::default();
        let monday = daily::next_week_start(UnixMillis(0), rules);
        let at = |days: u64| UnixMillis(monday.0 + days * 86_400_000);
        let forced = Some(at(2));

        assert!(!refresh_due(at(15), at(1), forced, rules));
        assert!(!refresh_due(at(15), at(20), forced, rules));
        assert!(refresh_due(at(15), at(21), forced, rules));
    }

    #[test]
    fn the_forced_refresh_time_reads_slot_4_in_the_region_zone() {
        let row = |slot_4: &str| ConstValueRow {
            name: REPUTATION_PARAM.into(),
            value: ["12", "3", "", "4043", slot_4, ""]
                .map(String::from)
                .to_vec(),
        };
        let read = |slot_4: &str, zone: TimeZone| {
            let consts = ConstValues::from_rows("consts", vec![row(slot_4)]).unwrap();
            forced_refresh_time(&consts, zone)
        };
        let shanghai: TimeZone = "Asia/Shanghai".parse().unwrap();

        assert_eq!(read("", TimeZone::default()), None);
        assert_eq!(read("soon", TimeZone::default()), None);
        let utc = read("2026-11-20 04:00:00", TimeZone::default());
        assert_eq!(utc, Some(UnixMillis(1_795_147_200_000)));
        let local = read("2026-11-20 12:00:00", shanghai);
        assert_eq!(local, utc);
    }

    #[test]
    fn the_draw_leaves_out_the_history() {
        let mut harness = ready();
        let first = drawn(&harness);

        next_week(&mut harness);
        try_refresh(&mut harness.world, harness.player, city());

        let second = drawn(&harness);
        assert_eq!(second.len(), 2);
        assert!(second.iter().all(|id| !first.contains(id)));
        assert_eq!(record(&harness).history, first);
    }

    #[test]
    fn a_new_request_group_clears_the_history() {
        let mut harness = ready();
        reputation::add_exp(&mut harness.world, harness.player, city(), 200);

        next_week(&mut harness);
        try_refresh(&mut harness.world, harness.player, city());

        assert!(record(&harness).history.is_empty());
        assert_eq!(drawn(&harness), [GROUP_2_REQUEST]);
    }

    #[test]
    fn accepting_a_request_records_its_quest_and_clears_the_new_flag() {
        let mut harness = ready();
        let request = drawn(&harness)[0];

        let first = accept(&mut harness, request);
        let again = accept(&mut harness, request);

        assert_eq!(first, 0);
        let slot = record(&harness).requests[&request];
        assert_eq!(slot.quest, request_quest(request));
        assert!(!record(&harness).new_request);
        assert!(is_accepted_by_request(
            &harness.world,
            harness.player,
            slot.quest
        ));
        assert_eq!(again, Retcode::CITY_REPUTATION_ACCEPT_REQUEST.0);
    }

    #[test]
    fn the_accept_limit_counts_every_accepted_request_finished_or_not() {
        let mut harness = ready();
        let [first, second] = drawn(&harness)[..] else {
            panic!("two requests drawn");
        };

        accept(&mut harness, first);
        finish(&mut harness, first);
        let limited = accept(&mut harness, second);

        assert_eq!(accepted_num(&harness.world, harness.player), 1);
        assert_eq!(limited, Retcode::CITY_REPUTATION_ACCEPT_REQUEST_LIMIT.0);
    }

    #[test]
    fn a_request_outside_the_board_or_a_closed_page_is_refused() {
        let mut harness = Harness::new();
        harness.open_city();

        let closed_page = accept(&mut harness, 1);
        reputation::add_exp(&mut harness.world, harness.player, city(), 100);
        let unknown = accept(&mut harness, REQUEST_NO_QUEST);

        assert_eq!(closed_page, Retcode::CITY_REPUTATION_ENTRANCE_NOT_OPEN.0);
        assert_eq!(unknown, Retcode::FAIL.0);
    }

    #[test]
    fn cancelling_frees_an_accepted_request_until_it_is_paid() {
        let mut harness = ready();
        let request = drawn(&harness)[0];

        let unaccepted = cancel(&mut harness, request);
        accept(&mut harness, request);
        let cancelled = cancel(&mut harness, request);
        let freed = record(&harness).requests[&request];
        accept(&mut harness, request);
        finish(&mut harness, request);
        let paid = cancel(&mut harness, request);

        assert_eq!(unaccepted, Retcode::CITY_REPUTATION_NOT_ACCEPT_REQUEST.0);
        assert_eq!(cancelled, 0);
        assert_eq!(freed, RequestSlot::default());
        assert_eq!(paid, Retcode::CITY_REPUTATION_TAKEN_REQUEST_REWARD.0);
    }

    #[test]
    fn finishing_a_request_quest_pays_its_reward_once() {
        let mut harness = ready();
        let request = drawn(&harness)[0];
        accept(&mut harness, request);

        finish(&mut harness, request);
        finish(&mut harness, request);

        assert!(record(&harness).requests[&request].reward_taken);
        assert_eq!(record(&harness).exp, REQUEST_EXP);
    }

    #[test]
    fn finishing_a_request_quest_reports_the_request_once() {
        let mut harness = ready();
        let request = drawn(&harness)[0];
        accept(&mut harness, request);

        finish(&mut harness, request);
        finish(&mut harness, request);

        let finished = ReputationRequestFinished { uid: UID, city_id: city(), request_id: request };
        assert_eq!(harness.events_of::<ReputationRequestFinished>(), [finished]);
    }

    #[test]
    fn the_info_lists_the_requests_and_the_accepted_count() {
        let mut harness = ready();
        let request = drawn(&harness)[0];
        accept(&mut harness, request);

        let req = GetCityReputationInfoReq {
            city_id: CITY,
            ..GetCityReputationInfoReq::default()
        };
        let rsp = harness.call(reputation::on_get_info, req);

        let info = rsp.city_reputation_info.unwrap();
        assert_eq!(info.total_accept_request_num, 1);
        let requests = info.request_info.unwrap();
        assert!(requests.is_open);
        assert_eq!(requests.request_info_list.len(), 2);
        let accepted = &requests.request_info_list[0];
        assert_eq!(accepted.request_id, request);
        assert_eq!(accepted.quest_id, request_quest(request).0);
        assert_ne!(info.next_refresh_time, 0);
    }

    #[test]
    fn the_map_info_flags_new_requests_until_one_is_accepted() {
        let mut harness = ready();
        let fresh: GetCityReputationMapInfoRsp =
            harness.call(reputation::on_get_map_info, Default::default());
        let request = drawn(&harness)[0];

        accept(&mut harness, request);
        let accepted: GetCityReputationMapInfoRsp =
            harness.call(reputation::on_get_map_info, Default::default());

        assert!(fresh.is_new_request);
        assert!(!accepted.is_new_request);
    }
}
