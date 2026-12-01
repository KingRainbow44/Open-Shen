//! Official `VintageActivity`'s seek presents: stages of presents, each a group set and a reward.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day, boundaries_crossed};
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_quest::WorldReads;
use open_shen_player_quest::intent::{
    GroupUnload, InitSuite, RegisterDynamicGroup, UnregisterDynamicGroup,
};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ActionReasonType, Retcode, VintageActivityDetailInfo, VintagePresentLevelData,
    VintagePresentStageData,
};
use open_shen_resources::{
    ActivityCondItem, NewActivityCondType, NewActivityType, ResourcePack, TypeName,
    VintagePresentRow, reward,
};
use open_shen_types::{GroupId, ItemLimitType, SceneId, UnixMillis};
use tracing::warn;

use crate::MAIN_WORLD_SCENE;
use crate::cond::{Notify, update_record_conds};
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::VintageDetailBin;
use crate::record::{Activities, read_detail, write_detail};
use crate::{
    group_bundle, vintage_booth, vintage_camp, vintage_hunting, vintage_market, vintage_store,
};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,
    on_settle: close_content,
    on_login,
    on_daily_refresh,
    on_group_bundle_finished: vintage_camp::on_bundle_finished,
    cond,
    detail,
    coins: vintage_market::coins,
    ..ActivityKind::base(NewActivityType::Vintage)
};

#[derive(Debug, PartialEq, Eq)]
pub enum PresentRefusal {
    NoPresent(u32),
    /// The present's stage is not open.
    NotOpen(u32),
    Taken(u32),
    Grant(Retcode),
}

/// Official `findOpenningActivity<VintageActivity>`.
pub fn opening_vintage(world: &World, player: Entity) -> Option<ActivityId> {
    opening_of_type(world, player, NewActivityType::Vintage).map(|(activity, _)| activity)
}

/// Official `finishGroupsByPresentId`: paid, taken, then its groups unloaded once out of range.
pub fn finish_present(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    present_id: u32,
) -> Result<(), PresentRefusal> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().vintage_presents.get(present_id);
    let row = row.ok_or(PresentRefusal::NoPresent(present_id))?;
    let mut detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    if !detail.open_stages.contains(&row.open_order) {
        return Err(PresentRefusal::NotOpen(present_id));
    }
    if detail.taken_presents.contains(&present_id) {
        return Err(PresentRefusal::Taken(present_id));
    }

    let items = reward::items(&data, row.reward_id).map_err(|error| {
        warn!("vintage present {present_id} refused, its reward does not resolve: {error}");
        PresentRefusal::Grant(Retcode::FAIL)
    })?;
    let reason = ActionReason::limited(
        ActionReasonType::VINTAGE_PRESENT,
        ItemLimitType::ACTIVITY_VINTAGE,
    );
    item::check_grant(world, player, &items, reason).map_err(PresentRefusal::Grant)?;
    if item::check_and_record_reward(world, player, row.reward_id, reason.item_limit) {
        item::grant(world, player, &items, reason);
    }

    insert_sorted(&mut detail.taken_presents, present_id);
    write_detail(world, player, activity, &detail);
    if is_stage_taken(&data, &detail, row.open_order) {
        update_record_conds(world, player, activity, Notify::Send);
    }
    // Official also sends `VintagePresentFinishNotify`, which base gives no command.
    send_info(world, player, activity);
    let groups = row.group_id_list.clone();
    unregister(world, player, groups, GroupUnload::WhenOutOfRange);

    Ok(())
}

fn on_start(world: &mut World, player: Entity, activity: ActivityId) {
    open_due_stages(world, player, activity);
    vintage_camp::open_due_camps(world, player, activity);
}

/// Registrations are world runtime state; official keeps them in the scene's save.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    let detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    if !detail.is_content_closed {
        let data = world.resource::<GameData>().0.clone();
        for &stage in &detail.open_stages {
            for group in untaken_groups(&data, &detail, stage) {
                register(world, player, group);
            }
        }
    }
    if !(group_bundle::reads(world).is_relogin)(world, player) {
        vintage_hunting::unregister_held_bundles(world, player);
    }
    open_due_stages(world, player, activity);
    vintage_camp::open_due_camps(world, player, activity);
}

fn on_daily_refresh(world: &mut World, player: Entity, activity: ActivityId) {
    let presents = open_due_stages(world, player, activity);
    let camps = vintage_camp::open_due_camps(world, player, activity);
    if presents || camps {
        send_info(world, player, activity);
    }
}

/// Official `closeContent`, its groups unloaded at once.
pub(crate) fn close_content(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<VintageDetailBin>(world, player, activity) else {
        return;
    };
    if detail.is_content_closed {
        return;
    }
    detail.is_content_closed = true;
    write_detail(world, player, activity, &detail);

    let data = world.resource::<GameData>().0.clone();
    let open = detail.open_stages.iter();
    let groups = open.flat_map(|&stage| untaken_groups(&data, &detail, stage));
    unregister(world, player, groups.collect(), GroupUnload::Now);
}

/// Official `NEW_ACTIVITY_COND_FINISH_SEEK_PRESENT_STAGE` and the market's coin A and store.
fn cond(
    world: &World,
    player: Entity,
    activity: ActivityId,
    item: &ActivityCondItem,
) -> Option<bool> {
    let TypeName::Known(cond_type) = &item.cond_type else {
        return None;
    };
    let detail = read_detail::<VintageDetailBin>(world, player, activity)?;
    match cond_type {
        NewActivityCondType::FinishSeekPresentStage => Some(seek_met(world, &detail, item)),
        NewActivityCondType::VintageMarketCoinA => Some(vintage_market::coin_a_met(&detail, item)),
        NewActivityCondType::VintageStoreRound => Some(vintage_store::round_met(&detail, item)),
        NewActivityCondType::VintageStoreRoundSettle => {
            Some(vintage_store::settle_met(world, player, &detail))
        }
        _ => None,
    }
}

/// Every param names a stage whose presents are all taken.
fn seek_met(world: &World, detail: &VintageDetailBin, item: &ActivityCondItem) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let taken = |param: &str| {
        let stage = param.trim().parse::<u32>().ok();
        stage.is_some_and(|stage| is_stage_taken(&data, detail, stage))
    };
    let mut params = item.params.iter().map(|param| &**param);

    !item.params.is_empty() && params.all(taken)
}

/// Every stage of the rows by open order, its presents keyed by place, 1 up by present id.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let detail = read_detail::<VintageDetailBin>(world, player, activity)?;
    let begin = world.get::<Activities>(player)?.get(activity)?.begin;
    let rules = *world.resource::<DailyRules>();
    let data = world.resource::<GameData>().0.clone();
    let mut stages: BTreeMap<u32, VintagePresentStageData> = BTreeMap::new();
    for row in data.activity().vintage_presents.iter() {
        let stage_id = row.open_order;
        let is_open = detail.open_stages.contains(&stage_id);
        let stage = stages
            .entry(stage_id)
            .or_insert_with(|| VintagePresentStageData {
                stage_id,
                is_open,
                is_finish: is_stage_taken(&data, &detail, stage_id),
                open_time: stage_open_time(&data, stage_id, begin, rules),
                ..VintagePresentStageData::default()
            });
        let place = u32::try_from(stage.present_level_map.len()).unwrap_or(u32::MAX) + 1;
        let present = VintagePresentLevelData {
            present_id: row.present_id,
            stage_id,
            is_open,
            is_finish: detail.taken_presents.contains(&row.present_id),
            ..VintagePresentLevelData::default()
        };
        stage.present_level_map.insert(place, present);
    }

    Some(Detail::VintageInfo(VintageActivityDetailInfo {
        present_stage_map: stages,
        camp_stage_map: vintage_camp::stage_map(&data, &detail, begin, rules),
        hunting_stage_map: vintage_hunting::stage_map(&data, &detail, begin, rules),
        booth_data: Some(vintage_booth::booth_data(&detail)),
        market_info: Some(vintage_market::market_info(&data, &detail)),
        is_content_closed: detail.is_content_closed,
        ..VintageActivityDetailInfo::default()
    }))
}

/// Official opens a stage by a server-only exec; here on its rows' first `openDay` (079).
fn open_due_stages(world: &mut World, player: Entity, activity: ActivityId) -> bool {
    let Some(mut detail) = read_detail::<VintageDetailBin>(world, player, activity) else {
        return false;
    };
    if detail.is_content_closed {
        return false;
    }
    let day = day_index(world, player, activity);
    let data = world.resource::<GameData>().0.clone();
    let mut opened = Vec::new();
    for row in data.activity().vintage_presents.iter() {
        let stage = row.open_order;
        let due = day > 0 && row.open_day <= day;
        if due && !detail.open_stages.contains(&stage) && !opened.contains(&stage) {
            opened.push(stage);
        }
    }
    if opened.is_empty() {
        return false;
    }

    for &stage in &opened {
        insert_sorted(&mut detail.open_stages, stage);
    }
    write_detail(world, player, activity, &detail);
    for stage in opened {
        for group in untaken_groups(&data, &detail, stage) {
            register(world, player, group);
        }
    }
    true
}

/// Official `getDayIndexAfterStart`: 1 on the reset day of the begin, 0 before it.
pub(crate) fn day_index(world: &World, player: Entity, activity: ActivityId) -> u32 {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let Some(begin) = record.map(|record| record.begin) else {
        return 0;
    };
    let now = world.resource::<WallClock>().now();
    if now < begin {
        return 0;
    }

    boundaries_crossed(begin, now, *world.resource::<DailyRules>()) + 1
}

/// `begin_secs_by_open_day` of the stage's lowest `openDay`.
fn stage_open_time(data: &ResourcePack, stage: u32, begin: UnixMillis, rules: DailyRules) -> u32 {
    let open_day = stage_rows(data, stage).map(|row| row.open_day).min();
    begin_secs_by_open_day(open_day.unwrap_or(1), begin, rules)
}

fn stage_rows(data: &ResourcePack, stage: u32) -> impl Iterator<Item = &VintagePresentRow> {
    let rows = data.activity().vintage_presents.iter();
    rows.filter(move |row| row.open_order == stage)
}

fn untaken_groups(data: &ResourcePack, detail: &VintageDetailBin, stage: u32) -> Vec<GroupId> {
    let rows = stage_rows(data, stage);
    let untaken = rows.filter(|row| !detail.taken_presents.contains(&row.present_id));
    untaken
        .flat_map(|row| row.group_id_list.iter().copied())
        .collect()
}

/// Official `updatePresentDataState`'s stage finish: every present of the stage taken.
fn is_stage_taken(data: &ResourcePack, detail: &VintageDetailBin, stage: u32) -> bool {
    let mut rows = stage_rows(data, stage).peekable();
    rows.peek().is_some() && rows.all(|row| detail.taken_presents.contains(&row.present_id))
}

/// Official `registerGroups(groups, 0, 0)`: revise level 0, the group's saved suite kept.
pub(crate) fn register(world: &mut World, player: Entity, group: GroupId) {
    register_revised(world, player, group, 0);
}

/// Official `registerGroups(groups, revise_level, 0)`.
pub(crate) fn register_revised(
    world: &mut World,
    player: Entity,
    group: GroupId,
    revise_level: u32,
) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let register = RegisterDynamicGroup {
        uid,
        scene_id: group_scene(world, group),
        group_id: group,
        revise_level,
        suite: InitSuite::Keep,
    };
    request(world, register);
}

/// Official `getGroupSceneMap`: one unregistration per scene.
pub(crate) fn unregister(
    world: &mut World,
    player: Entity,
    groups: Vec<GroupId>,
    unload: GroupUnload,
) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let mut by_scene: BTreeMap<SceneId, Vec<GroupId>> = BTreeMap::new();
    for group in groups {
        by_scene
            .entry(group_scene(world, group))
            .or_default()
            .push(group);
    }

    for (scene_id, groups) in by_scene {
        let unregister = UnregisterDynamicGroup {
            uid,
            scene_id,
            groups,
            unload,
        };
        request(world, unregister);
    }
}

/// Official `getSceneIdByGroupId`.
pub(crate) fn group_scene(world: &World, group: GroupId) -> SceneId {
    let reads = WorldReads::of(world);
    // A group no loaded scene script lists; every 7.2 present group but one is in 3.
    (reads.group_scene)(world, group).unwrap_or(MAIN_WORLD_SCENE)
}

pub(crate) fn insert_sorted(ids: &mut Vec<u32>, id: u32) {
    if let Err(at) = ids.binary_search(&id) {
        ids.insert(at, id);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_quest::WorldReads;
    use open_shen_player_quest::intent::{GroupUnload, InitSuite, RegisterDynamicGroup};
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_types::{GroupId, SceneId, UnixMillis};

    use super::*;
    use crate::info::activity_info;
    use crate::proto::VintageDetailBin;
    use crate::record::{CondState, read_detail};
    use crate::testing::*;

    fn state(harness: &Harness) -> VintageDetailBin {
        read_detail(&harness.world, harness.player, ActivityId(VINTAGE)).unwrap()
    }

    fn registered_groups(harness: &Harness) -> Vec<GroupId> {
        let registered = harness.caught().registered.iter();
        registered.map(|intent| intent.group_id).collect()
    }

    fn day(harness: &mut Harness, day: u64) {
        harness.advance_to(UnixMillis(BEGIN.0 + (day - 1) * DAY_MS + 3_600_000));
    }

    fn finish(harness: &mut Harness, present_id: u32) -> Result<(), PresentRefusal> {
        let player = harness.player;
        let finished = finish_present(&mut harness.world, player, ActivityId(VINTAGE), present_id);
        harness.settle();
        finished
    }

    #[test]
    fn a_present_stage_opens_on_its_open_day_and_loads_its_groups() {
        let mut harness = Harness::open(VINTAGE);

        assert_eq!(state(&harness).open_stages, [1]);
        let register = RegisterDynamicGroup {
            uid: UID,
            scene_id: SceneId(3),
            group_id: PRESENT_GROUPS[0],
            revise_level: 0,
            suite: InitSuite::Keep,
        };
        assert_eq!(harness.caught().registered[0], register);
        assert_eq!(registered_groups(&harness), PRESENT_GROUPS[..2]);
        let opening = opening_vintage(&harness.world, harness.player);
        assert_eq!(opening, Some(ActivityId(VINTAGE)));

        day(&mut harness, 2);
        assert_eq!(state(&harness).open_stages, [1]);

        day(&mut harness, 3);
        assert_eq!(state(&harness).open_stages, [1, 2]);
        assert_eq!(registered_groups(&harness), PRESENT_GROUPS);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        assert!(infos.iter().any(|notify| {
            notify
                .activity_info
                .as_ref()
                .is_some_and(|info| info.activity_id == VINTAGE)
        }));
    }

    #[test]
    fn login_registers_the_open_untaken_presents_again() {
        let mut harness = Harness::open(VINTAGE);
        finish(&mut harness, 1).unwrap();
        harness.world.resource_mut::<Caught>().registered.clear();

        harness.relog();

        assert_eq!(registered_groups(&harness), [PRESENT_GROUPS[1]]);
    }

    #[test]
    fn finishing_a_present_pays_it_once_and_unloads_its_groups() {
        let mut harness = Harness::open(VINTAGE);

        assert_eq!(finish(&mut harness, 1), Ok(()));

        assert_eq!(harness.count(GEM), 5);
        assert_eq!(state(&harness).taken_presents, [1]);
        let unregistered = &harness.caught().unregistered;
        assert_eq!(unregistered.len(), 1);
        assert_eq!(unregistered[0].groups, [PRESENT_GROUPS[0]]);
        assert_eq!(unregistered[0].unload, GroupUnload::WhenOutOfRange);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);

        assert_eq!(finish(&mut harness, 1), Err(PresentRefusal::Taken(1)));
        assert_eq!(harness.count(GEM), 5);
    }

    #[test]
    fn a_present_of_a_closed_stage_or_no_row_is_refused() {
        let mut harness = Harness::open(VINTAGE);

        assert_eq!(finish(&mut harness, 3), Err(PresentRefusal::NotOpen(3)));
        assert_eq!(finish(&mut harness, 99), Err(PresentRefusal::NoPresent(99)));
        assert!(harness.caught().unregistered.is_empty());
        let banner = Harness::open(BANNER);
        assert_eq!(opening_vintage(&banner.world, banner.player), None);
    }

    #[test]
    fn a_full_bag_refuses_the_present_and_keeps_it_open() {
        let mut harness = Harness::open(VINTAGE);

        assert_eq!(
            finish(&mut harness, 2),
            Err(PresentRefusal::Grant(Retcode::FAIL))
        );

        assert!(state(&harness).taken_presents.is_empty());
        assert!(harness.caught().unregistered.is_empty());
    }

    #[test]
    fn the_last_present_of_a_stage_meets_its_seek_cond() {
        let mut harness = Harness::open(VINTAGE);
        day(&mut harness, 3);
        assert!(
            !harness
                .record(VINTAGE)
                .conds_in(CondState::Met)
                .contains(&COND_SEEK)
        );

        finish(&mut harness, 3).unwrap();

        assert!(
            harness
                .record(VINTAGE)
                .conds_in(CondState::Met)
                .contains(&COND_SEEK)
        );
    }

    #[test]
    fn the_seek_cond_needs_every_stage_it_names_taken() {
        let mut harness = Harness::open(VINTAGE);
        let seek = |harness: &Harness, params: &[&str]| {
            let item = ActivityCondItem {
                cond_type: TypeName::Known(NewActivityCondType::FinishSeekPresentStage),
                params: params.iter().map(|param| (*param).into()).collect(),
            };
            cond(&harness.world, harness.player, ActivityId(VINTAGE), &item)
        };
        day(&mut harness, 3);
        finish(&mut harness, 3).unwrap();

        assert_eq!(seek(&harness, &["2"]), Some(true));
        assert_eq!(seek(&harness, &["2", "1"]), Some(false));
        assert_eq!(seek(&harness, &["2", "9"]), Some(false));
        assert_eq!(seek(&harness, &["2", "x"]), Some(false));
        assert_eq!(seek(&harness, &[]), Some(false));

        let mut detail = state(&harness);
        detail.taken_presents = vec![1, 2, 3];
        let player = harness.player;
        write_detail(&mut harness.world, player, ActivityId(VINTAGE), &detail);
        assert_eq!(seek(&harness, &["2", "1"]), Some(true));
    }

    #[test]
    fn a_present_group_of_another_scene_registers_and_unloads_in_that_scene() {
        let mut harness = Harness::open(VINTAGE);
        harness.world.insert_resource(WorldReads {
            group_scene: |_, group| (group == PRESENT_GROUPS[1]).then_some(SceneId(1004)),
            ..WorldReads::default()
        });
        harness.world.resource_mut::<Caught>().registered.clear();

        harness.relog();

        let registered = harness.caught().registered.iter();
        let registered: Vec<(SceneId, GroupId)> = registered
            .map(|intent| (intent.scene_id, intent.group_id))
            .collect();
        let expected = [
            (SceneId(3), PRESENT_GROUPS[0]),
            (SceneId(1004), PRESENT_GROUPS[1]),
        ];
        assert_eq!(registered, expected);

        harness.apply_next(Vec::new());

        let unregistered = harness.caught().unregistered.iter();
        let unregistered: Vec<(SceneId, Vec<GroupId>)> = unregistered
            .map(|intent| (intent.scene_id, intent.groups.clone()))
            .collect();
        let expected = [
            (SceneId(3), vec![PRESENT_GROUPS[0]]),
            (SceneId(1004), vec![PRESENT_GROUPS[1]]),
        ];
        assert_eq!(unregistered, expected);
    }

    #[test]
    fn settling_closes_the_content_and_unloads_the_open_presents_now() {
        let mut harness = Harness::open(VINTAGE);
        finish(&mut harness, 1).unwrap();
        harness.world.resource_mut::<Caught>().unregistered.clear();

        harness.apply_next(Vec::new());

        let unregistered = &harness.caught().unregistered;
        assert_eq!(unregistered.len(), 1);
        assert_eq!(unregistered[0].groups, [PRESENT_GROUPS[1]]);
        assert_eq!(unregistered[0].unload, GroupUnload::Now);
        assert!(state(&harness).is_content_closed);
    }

    #[test]
    fn the_detail_lists_every_stage_and_present() {
        let mut harness = Harness::open(VINTAGE);
        finish(&mut harness, 1).unwrap();

        let info = activity_info(&harness.world, harness.player, ActivityId(VINTAGE));
        let Some(Detail::VintageInfo(detail)) = info.unwrap().detail else {
            panic!("no vintage detail");
        };

        let stages: Vec<(u32, u32, bool, bool)> = detail
            .present_stage_map
            .iter()
            .map(|(key, stage)| (*key, stage.stage_id, stage.is_open, stage.is_finish))
            .collect();
        assert_eq!(stages, [(1, 1, true, false), (2, 2, false, false)]);
        let begin = u32::try_from(BEGIN.as_secs()).unwrap();
        let open_times: Vec<u32> = detail
            .present_stage_map
            .values()
            .map(|stage| stage.open_time)
            .collect();
        assert_eq!(open_times, [begin, begin + 2 * 86_400]);
        let first = &detail.present_stage_map[&1].present_level_map;
        let presents: Vec<(u32, u32, bool, bool)> = first
            .iter()
            .map(|(index, present)| {
                (
                    *index,
                    present.present_id,
                    present.is_open,
                    present.is_finish,
                )
            })
            .collect();
        assert_eq!(presents, [(1, 1, true, true), (2, 2, true, false)]);
        assert_eq!(
            detail.present_stage_map[&2].present_level_map[&1].present_id,
            3
        );
        assert!(!detail.is_content_closed);
    }
}
