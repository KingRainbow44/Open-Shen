//! Official `ExpeditionActivity`'s daily challenges: a group a day, a reward per finish.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{
    DailyRules, boundaries_crossed, last_boundary, next_boundary,
};
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_quest::intent::{
    GroupUnload, InitSuite, RegisterDynamicGroup, UnregisterDynamicGroup,
};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ActionReasonType, ActivityInfoNotify, ExpeditionActivityDetailInfo,
    ExpeditionChallengeEnterRegionNotify, ExpeditionChallengeInfo, Retcode,
};
use open_shen_protobuf::Message;
use open_shen_resources::{
    ExpeditionChallengeRow, NewActivityType, ResourcePack, TypeName, reward,
};
use open_shen_types::{GroupId, ItemLimitType, UnixMillis};
use tracing::{debug, warn};

use crate::MAIN_WORLD_SCENE;
use crate::expedition_path;
use crate::ids::ActivityId;
use crate::info::activity_info;
use crate::kind::ActivityKind;
use crate::proto::{ExpeditionChallengeBin, ExpeditionDetailBin};
use crate::record::Activities;
use crate::send_to;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,
    on_settle,
    on_login,
    on_daily_refresh,
    detail,
    ..ActivityKind::base(NewActivityType::Expedition)
};

const HOUR_MS: u64 = 3_600_000;
const HOURS_PER_DAY: u32 = 24;
const CONTENT_DURATION: &str = "CONST_VALUE_ACTIVITY_EXPEDITION_CONTENT_DURATION";

#[derive(Debug, PartialEq, Eq)]
pub enum FinishRefusal {
    /// No challenge row names the group.
    NoChallenge(GroupId),
    /// The record holds no challenge of that id.
    NotStarted(u32),
    Finished(u32),
    Grant(Retcode),
}

/// Official `findOpenningActivity<ExpeditionActivity>`.
pub fn opening_expedition(world: &World, player: Entity) -> Option<ActivityId> {
    let now = world.resource::<WallClock>().now();
    let data = world.resource::<GameData>().0.clone();
    let expedition = TypeName::Known(NewActivityType::Expedition);
    let mut records = world.get::<Activities>(player)?.iter();
    let (&activity, _) = records.find(|(id, record)| {
        let row = data.activity().activities.get(id.0);
        record.is_opening(now) && row.is_some_and(|row| row.activity_type == expedition)
    })?;

    Some(activity)
}

/// Official `onExpeditionChallengeEnterRegion`: a challenge not finished yet hears the region.
pub fn enter_region(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    group: GroupId,
    is_puzzle_finished: bool,
) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = challenge_row(&data, group) else {
        return debug!("expedition {activity:?}: no challenge on group {group}");
    };
    let detail = read(world, player, activity).unwrap_or_default();
    let open = detail
        .challenges
        .iter()
        .any(|challenge| challenge.id == row.id && !challenge.is_finished);
    if !open {
        return debug!(
            "expedition {activity:?}: challenge {} absent or finished",
            row.id
        );
    }

    let notify = ExpeditionChallengeEnterRegionNotify {
        id: row.id,
        is_puzzle_finished,
        ..ExpeditionChallengeEnterRegionNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `onExpeditionChallengeFinished`: finished first, then paid unless past its day.
pub fn finish_challenge(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    group: GroupId,
) -> Result<(), FinishRefusal> {
    let data = world.resource::<GameData>().0.clone();
    let row = challenge_row(&data, group).ok_or(FinishRefusal::NoChallenge(group))?;
    let mut detail = read(world, player, activity).unwrap_or_default();
    let challenge = detail
        .challenges
        .iter_mut()
        .find(|challenge| challenge.id == row.id)
        .ok_or(FinishRefusal::NotStarted(row.id))?;
    if challenge.is_finished {
        return Err(FinishRefusal::Finished(row.id));
    }
    challenge.is_finished = true;
    write(world, player, activity, &detail);

    let now = world.resource::<WallClock>().now();
    let open = open_time(world, player, activity, row);
    let rules = *world.resource::<DailyRules>();
    if now >= open && last_boundary(now, rules) != last_boundary(open, rules) {
        debug!(
            "expedition {activity:?}: challenge {} finished past its day",
            row.id
        );
        return Ok(());
    }
    expedition_path::unlock_locked(&mut detail);
    write(world, player, activity, &detail);
    let items = reward::items(&data, row.reward_id).map_err(|error| {
        warn!(
            "expedition challenge {} finished without its reward: {error}",
            row.id
        );
        FinishRefusal::Grant(Retcode::FAIL)
    })?;
    let reason = ActionReason::limited(
        ActionReasonType::EXPEDITION_REWARD,
        ItemLimitType::ACTIVITY_EXPEDITION_REWARD,
    );
    item::check_grant(world, player, &items, reason).map_err(FinishRefusal::Grant)?;
    if item::check_and_record_reward(world, player, row.reward_id, reason.item_limit) {
        item::grant(world, player, &items, reason);
    }
    // Official also sends `ExpeditionChallengeFinishedNotify`, which base gives no command.
    send_info(world, player, activity);

    Ok(())
}

/// Official `onPreStart` and `onStart`'s `tryRefresh`.
fn on_start(world: &mut World, player: Entity, activity: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let rows = data.activity().expedition_challenges.iter();
    let challenges = rows.map(|row| ExpeditionChallengeBin {
        id: row.id,
        ..ExpeditionChallengeBin::default()
    });
    let detail = ExpeditionDetailBin {
        challenges: challenges.collect(),
        ..ExpeditionDetailBin::default()
    };
    write(world, player, activity, &detail);
    refresh_challenge(world, player, activity);
    expedition_path::refresh(world, player, activity);
    expedition_path::start_timer(world, player);
}

/// Official `onSettle`: the path timer stops, then the content closes.
fn on_settle(world: &mut World, player: Entity, activity: ActivityId) {
    expedition_path::stop_timer(world, player);
    close_content(world, player, activity);
}

/// Official `closeExpeditionContent`; the info goes out with whatever ran it, not from here.
fn close_content(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read(world, player, activity) else {
        return;
    };
    if detail.is_content_closed {
        return;
    }
    detail.is_content_closed = true;
    let data = world.resource::<GameData>().0.clone();
    let mut groups = Vec::new();
    for challenge in detail
        .challenges
        .iter_mut()
        .filter(|held| held.is_group_load)
    {
        challenge.is_group_load = false;
        let row = data.activity().expedition_challenges.get(challenge.id);
        groups.extend(row.map(|row| row.group_id));
    }
    write(world, player, activity, &detail);

    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let unregister = UnregisterDynamicGroup {
        uid,
        scene_id: MAIN_WORLD_SCENE,
        groups,
        unload: GroupUnload::Now,
    };
    request(world, unregister);
}

/// Registrations are world runtime state; official keeps them in the scene's save.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    close_when_due(world, player, activity);

    let detail = read(world, player, activity).unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();
    let loaded = detail.challenges.iter().filter(|held| held.is_group_load);
    for challenge in loaded {
        if let Some(row) = data.activity().expedition_challenges.get(challenge.id) {
            register(world, player, row.group_id);
        }
    }
    expedition_path::start_timer(world, player);
    expedition_path::finish_due(world, player, activity);
    refresh_challenge(world, player, activity);
    expedition_path::refresh(world, player, activity);
}

fn on_daily_refresh(world: &mut World, player: Entity, activity: ActivityId) {
    refresh_challenge(world, player, activity);
    expedition_path::refresh(world, player, activity);
    send_info(world, player, activity);
}

/// The challenges, the current one, the close state, the paths and the day's start count.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let detail = read(world, player, activity)?;
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.activity().expedition_challenges;
    let infos = detail.challenges.iter().map(|challenge| {
        let open = rows
            .get(challenge.id)
            .map_or(UnixMillis(0), |row| open_time(world, player, activity, row));
        ExpeditionChallengeInfo {
            id: challenge.id,
            open_time: secs(open),
            is_finished: challenge.is_finished,
            ..ExpeditionChallengeInfo::default()
        }
    });
    let close = content_close_time(world, player, activity);

    Some(Detail::ExpeditionInfo(ExpeditionActivityDetailInfo {
        path_info_list: expedition_path::path_infos(&detail),
        challenge_info_list: infos.collect(),
        cur_challenge_id: detail.cur_challenge_id,
        expedition_count: detail.expedition_count,
        is_content_closed: detail.is_content_closed,
        content_close_time: close.map_or(0, secs),
        ..ExpeditionActivityDetailInfo::default()
    }))
}

/// Official `tryRefreshChallengeGroup`, which never unregisters a past day's group.
fn refresh_challenge(world: &mut World, player: Entity, activity: ActivityId) {
    close_when_due(world, player, activity);

    let Some(mut detail) = read(world, player, activity) else {
        return;
    };
    let begin = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
        .map(|record| record.begin);
    let now = world.resource::<WallClock>().now();
    let Some(begin) = begin.filter(|begin| *begin <= now) else {
        return;
    };
    if detail.is_content_closed {
        return;
    }
    let days = boundaries_crossed(begin, now, *world.resource::<DailyRules>());
    let data = world.resource::<GameData>().0.clone();
    let mut rows = data.activity().expedition_challenges.iter();
    let today = rows.find(|row| row.unlock_time / HOURS_PER_DAY == days);
    let Some(today) = today.filter(|row| row.group_id.0 != detail.cur_challenge_group_id) else {
        return;
    };

    let challenge = challenge_entry(&mut detail, today.id);
    if !challenge.is_group_load {
        challenge.is_group_load = true;
        register(world, player, today.group_id);
    }
    detail.cur_challenge_id = today.id;
    detail.cur_challenge_group_id = today.group_id.0;
    write(world, player, activity, &detail);
}

/// Official `std::map::operator[]`: the challenge, added unfinished when the record lacks it.
fn challenge_entry(detail: &mut ExpeditionDetailBin, id: u32) -> &mut ExpeditionChallengeBin {
    let at = detail.challenges.partition_point(|held| held.id < id);
    if detail.challenges.get(at).is_none_or(|held| held.id != id) {
        let added = ExpeditionChallengeBin {
            id,
            ..ExpeditionChallengeBin::default()
        };
        detail.challenges.insert(at, added);
    }
    &mut detail.challenges[at]
}

/// Official `registerGroups` in the big world (`getMainWorldScene`), revise level 0, suite kept.
fn register(world: &mut World, player: Entity, group: GroupId) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let register = RegisterDynamicGroup {
        uid,
        scene_id: MAIN_WORLD_SCENE,
        group_id: group,
        revise_level: 0,
        suite: InitSuite::Keep,
    };
    request(world, register);
}

/// Official `findExpeditionChallengeExcelConfigByGroupId`.
fn challenge_row(data: &ResourcePack, group: GroupId) -> Option<&ExpeditionChallengeRow> {
    let mut rows = data.activity().expedition_challenges.iter();
    rows.find(|row| row.group_id == group)
}

/// Official closes through a server-only schedule action; the client's close time stands in.
fn close_when_due(world: &mut World, player: Entity, activity: ActivityId) {
    let now = world.resource::<WallClock>().now();
    if content_close_time(world, player, activity).is_some_and(|close| now >= close) {
        close_content(world, player, activity);
    }
}

/// Official `calExpeditionContentCloseTime`: the reset that ends the content's last day.
fn content_close_time(world: &World, player: Entity, activity: ActivityId) -> Option<UnixMillis> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let data = world.resource::<GameData>().0.clone();
    let days = data.item().const_values.u32(CONTENT_DURATION)?;
    let rules = *world.resource::<DailyRules>();
    let first = last_boundary(record.begin, rules);

    Some((0..days).fold(first, |at, _| next_boundary(at, rules)))
}

/// Official `getExpeditionChallengeOpenTime`: the begin plus `unlockTime` hours.
fn open_time(
    world: &World,
    player: Entity,
    activity: ActivityId,
    row: &ExpeditionChallengeRow,
) -> UnixMillis {
    let begin = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
        .map_or(0, |record| record.begin.0);
    UnixMillis(begin + u64::from(row.unlock_time) * HOUR_MS)
}

fn read(world: &World, player: Entity, activity: ActivityId) -> Option<ExpeditionDetailBin> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let detail = ExpeditionDetailBin::decode(&record.detail[..]).unwrap_or_else(|error| {
        warn!("expedition {activity:?}: unreadable detail, read as fresh: {error}");
        ExpeditionDetailBin::default()
    });
    Some(detail)
}

fn write(world: &mut World, player: Entity, activity: ActivityId, detail: &ExpeditionDetailBin) {
    let mut bytes = Vec::new();
    detail.encode(&mut bytes);
    if let Some(mut activities) = world.get_mut::<Activities>(player)
        && let Some(record) = activities.records.get_mut(&activity)
    {
        record.detail = bytes;
    }
}

fn send_info(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(info) = activity_info(world, player, activity) else {
        return;
    };
    let notify = ActivityInfoNotify {
        activity_info: Some(info),
        ..ActivityInfoNotify::default()
    };
    send_to(world, player, notify);
}

fn secs(at: UnixMillis) -> u32 {
    u32::try_from(at.as_secs()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_quest::intent::{GroupUnload, InitSuite, RegisterDynamicGroup};
    use open_shen_proto::game::{ActivityInfoNotify, ExpeditionChallengeEnterRegionNotify};
    use open_shen_protobuf::Message;
    use open_shen_resources::Table;
    use open_shen_types::{RewardId, SceneId, UnixMillis};

    use super::*;
    use crate::info::activity_info;
    use crate::proto::ExpeditionDetailBin;
    use crate::testing::*;

    const DAY_ONE: GroupId = CHALLENGE_GROUPS[0];
    const DAY_TWO: GroupId = CHALLENGE_GROUPS[1];

    fn state(harness: &Harness) -> ExpeditionDetailBin {
        ExpeditionDetailBin::decode(&harness.record(EXPEDITION).detail[..]).unwrap()
    }

    /// `(id, is_finished, is_group_load)` of each challenge, by id.
    fn challenges(harness: &Harness) -> Vec<(u32, bool, bool)> {
        let held = state(harness).challenges.into_iter();
        held.map(|held| (held.id, held.is_finished, held.is_group_load))
            .collect()
    }

    fn registered_groups(harness: &Harness) -> Vec<GroupId> {
        let registered = harness.caught().registered.iter();
        registered.map(|intent| intent.group_id).collect()
    }

    fn day(harness: &mut Harness, day: u64) {
        harness.advance_to(UnixMillis(BEGIN.0 + (day - 1) * DAY_MS + 3_600_000));
    }

    fn finish(harness: &mut Harness, group: GroupId) -> Result<(), FinishRefusal> {
        let player = harness.player;
        let finished = finish_challenge(&mut harness.world, player, ActivityId(EXPEDITION), group);
        harness.settle();
        finished
    }

    fn enter(harness: &mut Harness, group: GroupId, is_puzzle_finished: bool) {
        let player = harness.player;
        let activity = ActivityId(EXPEDITION);
        enter_region(
            &mut harness.world,
            player,
            activity,
            group,
            is_puzzle_finished,
        );
        harness.settle();
    }

    #[test]
    fn opening_an_expedition_lists_every_challenge_and_loads_the_first_days_group() {
        let harness = Harness::open(EXPEDITION);

        let expected = [(1, false, true), (2, false, false), (3, false, false)];
        assert_eq!(challenges(&harness), expected);
        assert_eq!(state(&harness).cur_challenge_id, 1);
        let register = RegisterDynamicGroup {
            uid: UID,
            scene_id: SceneId(3),
            group_id: DAY_ONE,
            revise_level: 0,
            suite: InitSuite::Keep,
        };
        assert_eq!(harness.caught().registered, [register]);
        let opening = opening_expedition(&harness.world, harness.player);
        assert_eq!(opening, Some(ActivityId(EXPEDITION)));

        let info = activity_info(&harness.world, harness.player, ActivityId(EXPEDITION));
        let Some(Detail::ExpeditionInfo(detail)) = info.unwrap().detail else {
            panic!("no expedition detail");
        };
        let opens: Vec<(u32, u32)> = detail
            .challenge_info_list
            .iter()
            .map(|challenge| (challenge.id, challenge.open_time))
            .collect();
        let begin = u32::try_from(BEGIN.as_secs()).unwrap();
        assert_eq!(
            opens,
            [(1, begin), (2, begin + 86_400), (3, begin + 2 * 86_400)]
        );
        assert_eq!(
            (detail.cur_challenge_id, detail.is_content_closed),
            (1, false)
        );
    }

    #[test]
    fn no_expedition_opens_without_its_schedule() {
        let harness = Harness::open(BANNER);

        assert_eq!(opening_expedition(&harness.world, harness.player), None);
    }

    #[test]
    fn each_reset_day_loads_its_own_challenge_and_keeps_the_past_groups() {
        let mut harness = Harness::open(EXPEDITION);

        day(&mut harness, 2);

        assert_eq!(registered_groups(&harness), [DAY_ONE, DAY_TWO]);
        assert_eq!(state(&harness).cur_challenge_id, 2);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        assert!(infos.iter().any(|notify| {
            notify
                .activity_info
                .as_ref()
                .is_some_and(|info| info.activity_id == EXPEDITION)
        }));

        day(&mut harness, 4);

        assert_eq!(registered_groups(&harness), [DAY_ONE, DAY_TWO]);
        assert_eq!(state(&harness).cur_challenge_id, 2);
        assert!(harness.caught().unregistered.is_empty());
    }

    #[test]
    fn the_content_closes_on_the_reset_after_its_last_day() {
        let mut harness = Harness::open(EXPEDITION);
        let close = BEGIN.0 + EXPEDITION_DAYS * DAY_MS;
        let info = activity_info(&harness.world, harness.player, ActivityId(EXPEDITION));
        let Some(Detail::ExpeditionInfo(detail)) = info.unwrap().detail else {
            panic!("no expedition detail");
        };
        assert_eq!(
            u64::from(detail.content_close_time),
            UnixMillis(close).as_secs()
        );

        day(&mut harness, 2);
        day(&mut harness, EXPEDITION_DAYS);
        assert!(harness.caught().unregistered.is_empty());
        harness.sent();

        day(&mut harness, EXPEDITION_DAYS + 1);

        let unregistered = &harness.caught().unregistered;
        assert_eq!(unregistered.len(), 1);
        assert_eq!(unregistered[0].groups, [DAY_ONE, DAY_TWO]);
        assert_eq!(unregistered[0].unload, GroupUnload::Now);
        assert!(state(&harness).is_content_closed);
        assert!(harness.record(EXPEDITION).is_open());
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let closed = infos.iter().filter_map(|notify| {
            let detail = notify.activity_info.as_ref()?.detail.as_ref()?;
            let Detail::ExpeditionInfo(detail) = detail else {
                return None;
            };
            Some(detail.is_content_closed)
        });
        assert_eq!(closed.collect::<Vec<_>>(), [true]);
    }

    #[test]
    fn a_new_schedule_unloads_the_replaced_records_groups() {
        let mut harness = Harness::open(EXPEDITION);
        day(&mut harness, 2);

        harness.apply_next(vec![month(2, EXPEDITION)]);

        let unregistered = &harness.caught().unregistered;
        assert_eq!(unregistered.len(), 1);
        assert_eq!(unregistered[0].groups, [DAY_ONE, DAY_TWO]);
        assert_eq!(harness.record(EXPEDITION).schedule_id.0, 2);
        assert!(!state(&harness).is_content_closed);
    }

    #[test]
    fn login_registers_every_loaded_group_again() {
        let mut harness = Harness::open(EXPEDITION);
        day(&mut harness, 2);
        harness.world.resource_mut::<Caught>().registered.clear();

        harness.relog();

        let mut groups = registered_groups(&harness);
        groups.sort_unstable();
        assert_eq!(groups, [DAY_TWO, DAY_ONE]);
    }

    #[test]
    fn settling_unloads_every_loaded_group_now() {
        let mut harness = Harness::open(EXPEDITION);
        day(&mut harness, 2);

        harness.apply_next(Vec::new());

        let unregistered = &harness.caught().unregistered;
        assert_eq!(unregistered.len(), 1);
        assert_eq!(unregistered[0].groups, [DAY_ONE, DAY_TWO]);
        assert_eq!(
            (unregistered[0].uid, unregistered[0].scene_id),
            (UID, SceneId(3))
        );
        assert_eq!(unregistered[0].unload, GroupUnload::Now);
        assert!(state(&harness).is_content_closed);
        assert!(challenges(&harness).iter().all(|(_, _, loaded)| !loaded));
    }

    #[test]
    fn entering_a_challenge_region_notifies_until_it_is_finished() {
        let mut harness = Harness::open(EXPEDITION);

        enter(&mut harness, DAY_ONE, true);
        enter(&mut harness, GroupId(7), false);

        let sent = harness.sent_of::<ExpeditionChallengeEnterRegionNotify>();
        let sent: Vec<(u32, bool)> = sent
            .iter()
            .map(|notify| (notify.id, notify.is_puzzle_finished))
            .collect();
        assert_eq!(sent, [(1, true)]);

        finish(&mut harness, DAY_ONE).unwrap();
        harness.sent();
        enter(&mut harness, DAY_ONE, false);

        assert!(
            harness
                .sent_of::<ExpeditionChallengeEnterRegionNotify>()
                .is_empty()
        );
    }

    #[test]
    fn finishing_a_challenge_pays_its_reward_once() {
        let mut harness = Harness::open(EXPEDITION);

        assert_eq!(finish(&mut harness, DAY_ONE), Ok(()));

        assert_eq!(harness.count(GEM), 5);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
        assert_eq!(challenges(&harness)[0], (1, true, true));

        assert_eq!(
            finish(&mut harness, DAY_ONE),
            Err(FinishRefusal::Finished(1))
        );
        assert_eq!(
            finish(&mut harness, GroupId(7)),
            Err(FinishRefusal::NoChallenge(GroupId(7)))
        );
        assert_eq!(harness.count(GEM), 5);
    }

    #[test]
    fn finishing_past_the_open_day_pays_nothing_but_finishes() {
        let mut harness = Harness::open(EXPEDITION);
        day(&mut harness, 2);
        harness.sent();

        assert_eq!(finish(&mut harness, DAY_ONE), Ok(()));

        assert_eq!(harness.count(GEM), 0);
        assert_eq!(challenges(&harness)[0], (1, true, true));
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
    }

    #[test]
    fn a_refused_grant_still_finishes_the_challenge() {
        let mut harness = Harness::open(EXPEDITION);
        day(&mut harness, 2);

        assert_eq!(
            finish(&mut harness, DAY_TWO),
            Err(FinishRefusal::Grant(Retcode::FAIL))
        );

        assert_eq!(challenges(&harness)[1], (2, true, true));
        assert_eq!(
            finish(&mut harness, DAY_TWO),
            Err(FinishRefusal::Finished(2))
        );
    }

    #[test]
    fn an_unknown_reward_refuses_the_grant_but_finishes() {
        let mut harness = Harness::open(EXPEDITION);
        let mut tables = activity_tables();
        let unknown = tables
            .expedition_challenges
            .iter()
            .map(|row| ExpeditionChallengeRow {
                reward_id: RewardId(1),
                ..row.clone()
            });
        tables.expedition_challenges = Table::from_rows("challenges", unknown.collect()).unwrap();
        let mut pack = test_pack();
        pack.set_activity(tables);
        harness.world.insert_resource(GameData(Arc::new(pack)));

        assert_eq!(
            finish(&mut harness, DAY_ONE),
            Err(FinishRefusal::Grant(Retcode::FAIL))
        );

        assert_eq!(challenges(&harness)[0], (1, true, true));
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
    }

    #[test]
    fn the_detail_survives_a_relog() {
        let mut harness = Harness::open(EXPEDITION);
        finish(&mut harness, DAY_ONE).unwrap();
        let before = state(&harness);

        harness.relog();

        assert_eq!(state(&harness), before);
    }
}
