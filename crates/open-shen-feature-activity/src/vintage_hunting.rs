//! Official `VintageActivity`'s hunting stages: their opening, start checks, quest count, settle.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig, WatcherId, WatcherKind};
use open_shen_proto::game::{
    SceneGalleryVintageHuntingSettleNotify, VintageHuntingStageData,
    scene_gallery_vintage_hunting_settle_notify::Info,
};
use open_shen_resources::{NewActivityType, ResourcePack, VintageHuntingRow, WatcherTriggerType};
use open_shen_types::{GroupId, PointId, Retcode, UnixMillis};
use tracing::debug;

use crate::dungeon_context::opening_of_type;
use crate::group_bundle::{self, UnregisterGroupBundle};
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::proto::VintageDetailBin;
use crate::quest_content::update_quest_content;
use crate::record::{Activities, read_detail, write_detail};

/// What the world half needs to transfer the player and start the stage's gallery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HuntingStart {
    pub stage_id: u32,
    pub gallery_id: u32,
    /// Official `getVintageHuntingTransferPosAndRot`: point `point_id` of this group's script.
    pub group_id: GroupId,
    pub point_id: PointId,
}

/// Official `execAction`'s `OPEN_VINTAGE_HUNTING_STAGE`: each `openHuntingStage`, then the info.
pub(crate) fn open_stages(world: &mut World, player: Entity, activity: ActivityId, stages: &[u32]) {
    let data = world.resource::<GameData>().0.clone();
    let Some(mut detail) = read_detail::<VintageDetailBin>(world, player, activity) else {
        return;
    };
    for &stage_id in stages {
        if !data.activity().vintage_hunts.contains(stage_id) {
            debug!("vintage {activity:?}: no hunting stage {stage_id}, the open exec stops");
            write_detail(world, player, activity, &detail);
            return;
        }
        let open = &mut detail.open_hunting_stages;
        if let Err(at) = open.binary_search(&stage_id) {
            open.insert(at, stage_id);
        }
    }

    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official `onVintageHuntingStartGalleryReq`'s activity checks; the scene ones are the caller's.
pub fn start_hunting(
    world: &World,
    player: Entity,
    stage_id: u32,
) -> Result<HuntingStart, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Vintage);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    let data = &world.resource::<GameData>().0;
    let row = data.activity().vintage_hunts.get(stage_id);
    let row = row.ok_or(Retcode::FAIL)?;
    let open = detail.open_hunting_stages.binary_search(&stage_id).is_ok();
    if detail.is_content_closed || !open {
        return Err(Retcode::FAIL);
    }

    Ok(HuntingStart {
        stage_id,
        gallery_id: row.gallery_id,
        group_id: row.group_id,
        point_id: row.point_id,
    })
}

/// Official `onPostEnterSceneEvent` once its gallery started: the stage's quest trigger counts.
pub fn hunting_gallery_started(world: &mut World, player: Entity, stage_id: u32) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::Vintage) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().vintage_hunts.get(stage_id) else {
        debug!("vintage {activity:?}: no hunting stage {stage_id}, nothing counted");
        return;
    };

    update_quest_content(world, player, activity, row.quest_trigger_id);
}

/// Official `tryUnregisterHuntingGroupBundle`: a gallery left by a logout keeps its bundles held.
pub(crate) fn unregister_held_bundles(world: &mut World, player: Entity) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let is_registered = group_bundle::reads(world).is_registered;

    for row in data.activity().vintage_hunts.iter() {
        for &bundle_id in &row.group_bundle_id_list {
            if is_registered(world, player, bundle_id) {
                let unregister = UnregisterGroupBundle {
                    uid,
                    bundle_id,
                    force: true,
                };
                request(world, unregister);
            }
        }
    }
}

/// Official `GalleryVintageHuntingStage*SettleEvent`: the notify's oneof and what it leaves out.
#[derive(Clone, Debug, PartialEq)]
pub struct HuntingSettled {
    pub stage_id: u32,
    pub info: Info,
    /// Stage 2's captures without a fight and its capture types.
    pub capture_no_battle_num: u32,
    pub capture_type_num: u32,
    /// Stage 3's weak times this run.
    pub boss_weak_times: u32,
}

/// Official `onGalleryVintageHuntingStage*SettleEvent`: watchers, the notify, then the record.
pub fn hunting_settled(world: &mut World, player: Entity, settled: &HuntingSettled) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::Vintage) else {
        return;
    };
    let stage_id = settled.stage_id;
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().vintage_hunts.get(stage_id) else {
        return debug!("vintage {activity:?}: no hunting stage {stage_id}, settle dropped");
    };
    let mut detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    if detail.open_hunting_stages.binary_search(&stage_id).is_err() {
        return debug!("vintage {activity:?}: hunting stage {stage_id} not open, settle dropped");
    }
    if matches!(settled.info, Info::ThirdStageInfo(_)) {
        detail.boss_weak_times = detail
            .boss_weak_times
            .saturating_add(settled.boss_weak_times);
        write_detail(world, player, activity, &detail);
    }

    let before = finished_of(world, player, activity, &row.watcher_ids);
    report_settle(world, player, settled, detail.boss_weak_times);
    let after = finished_of(world, player, activity, &row.watcher_ids);

    // Re-read: a watcher's cond exec may have written the detail.
    let mut detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    let value = match &settled.info {
        Info::FirstStageInfo(info) => info.score,
        Info::SecondStageInfo(info) => info.capture_animal_num,
        Info::ThirdStageInfo(info) => info.left_time,
    };
    let record = detail.hunting_records.entry(stage_id).or_default();
    let mut notify = SceneGalleryVintageHuntingSettleNotify {
        stage_id,
        is_new_record: value > record.record_value,
        info: Some(settled.info.clone()),
        ..SceneGalleryVintageHuntingSettleNotify::default()
    };
    if !after.is_subset(&before) {
        notify.has_new_watcher = true;
        notify.finished_watcher_num = u32::try_from(after.len()).unwrap_or(u32::MAX);
        notify.total_watcher_num = u32::try_from(row.watcher_ids.len()).unwrap_or(u32::MAX);
    }
    record.record_value = record.record_value.max(value);
    record.is_finish = true;
    if let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        send(world, Recipient::Player(uid), notify);
    }

    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official `getFinishedWatcherSetWithoutEvent` over the stage row's watchers.
fn finished_of(world: &World, player: Entity, activity: ActivityId, ids: &[u32]) -> BTreeSet<u32> {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let finished = |id: u32| {
        let live = watcher::progress(world, player, WatcherId::new(WatcherKind::Activity, id));
        let done = live.is_some_and(|progress| progress.cur >= progress.total);
        done || record.is_some_and(|record| record.is_watcher_finished(id))
    };

    ids.iter().copied().filter(|id| finished(*id)).collect()
}

/// Official `PlayerWatcherComp::triggerVintageHunting*Event`s for one settle.
fn report_settle(world: &mut World, player: Entity, settled: &HuntingSettled, weak_total: u32) {
    use WatcherTriggerType as T;

    match &settled.info {
        Info::FirstStageInfo(info) => {
            watcher::report_with(world, player, T::VintageHuntingScore, &info.score, at_least);
        }
        Info::SecondStageInfo(info) => {
            let reports = [
                (T::VintageHuntingCaptureNum, info.capture_animal_num),
                (
                    T::VintageHuntingCaptureNoBattleNum,
                    settled.capture_no_battle_num,
                ),
                (T::VintageHuntingCaptureType, settled.capture_type_num),
            ];
            for (kind, value) in reports {
                watcher::report_with(world, player, kind, &value, at_least);
            }
        }
        Info::ThirdStageInfo(info) => {
            if info.is_success {
                let won = |_: &WatcherConfig, _: &()| Some(Step::Add(1));
                watcher::report_with(world, player, T::VintageHuntingFinishBoss, &(), won);
                let left = T::VintageHuntingFinishBossInTime;
                watcher::report_with(world, player, left, &info.left_time, at_least);
            }
            let weak = T::VintageHuntingBossGoWeak;
            watcher::report_with(world, player, weak, &weak_total, at_least);
        }
    }
}

/// Official hunting score, capture, type, in-time and weak watchers: at least `param[0]`.
fn at_least(config: &WatcherConfig, value: &u32) -> Option<Step> {
    let least = config.param(0)?;
    (*value >= least).then_some(Step::Add(1))
}

/// Official `toClient`'s hunting map: every stage row, open from the exec, by stage id.
pub(crate) fn stage_map(
    data: &ResourcePack,
    detail: &VintageDetailBin,
    begin: UnixMillis,
    rules: DailyRules,
) -> BTreeMap<u32, VintageHuntingStageData> {
    let rows = data.activity().vintage_hunts.iter();
    let record = |stage_id| detail.hunting_records.get(&stage_id);
    let stage = |row: &VintageHuntingRow| VintageHuntingStageData {
        stage_id: row.id,
        is_open: detail.open_hunting_stages.binary_search(&row.id).is_ok(),
        open_time: begin_secs_by_open_day(row.open_day, begin, rules),
        record_value: record(row.id).map_or(0, |record| record.record_value),
        is_finish: record(row.id).is_some_and(|record| record.is_finish),
        ..VintageHuntingStageData::default()
    };

    rows.map(|row| (row.id, stage(row))).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_proto::Packet;
    use open_shen_proto::game::activity_info::Detail;
    use open_shen_proto::game::{
        ActivityInfoNotify, VintageHuntingFirstStageSettleInfo,
        VintageHuntingSecondStageSettleInfo, VintageHuntingThirdStageSettleInfo,
    };

    use super::*;
    use crate::info::activity_info;
    use crate::proto::VintageHuntingRecordBin;
    use crate::testing::*;

    fn open(harness: &mut Harness, stages: &[u32]) {
        let player = harness.player;
        open_stages(&mut harness.world, player, ActivityId(VINTAGE), stages);
        harness.settle();
    }

    fn opened(harness: &Harness) -> Vec<u32> {
        let detail =
            read_detail::<VintageDetailBin>(&harness.world, harness.player, ActivityId(VINTAGE));
        detail.unwrap_or_default().open_hunting_stages
    }

    #[test]
    fn the_open_exec_opens_each_listed_stage_and_resends_the_info() {
        let mut harness = Harness::open(VINTAGE);

        open(&mut harness, &[HUNTING_LATE_STAGE, HUNTING_STAGE]);
        open(&mut harness, &[HUNTING_STAGE]);

        assert_eq!(opened(&harness), [HUNTING_STAGE, HUNTING_LATE_STAGE]);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 2);
    }

    #[test]
    fn the_open_exec_stops_at_a_stage_without_a_row_and_sends_nothing() {
        let mut harness = Harness::open(VINTAGE);

        open(&mut harness, &[HUNTING_STAGE, 404, HUNTING_LATE_STAGE]);

        assert_eq!(opened(&harness), [HUNTING_STAGE]);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 0);
    }

    #[test]
    fn start_hunting_names_the_gallery_and_group_point_of_an_open_stage() {
        let mut harness = Harness::open(VINTAGE);
        open(&mut harness, &[HUNTING_STAGE]);

        let start = start_hunting(&harness.world, harness.player, HUNTING_STAGE);

        let expected = HuntingStart {
            stage_id: HUNTING_STAGE,
            gallery_id: HUNTING_GALLERY,
            group_id: HUNTING_GROUP,
            point_id: HUNTING_POINT,
        };
        assert_eq!(start, Ok(expected));
    }

    #[test]
    fn start_hunting_is_refused_closed_or_unopened() {
        let closed = Harness::new();
        let refused = start_hunting(&closed.world, closed.player, HUNTING_STAGE);
        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));

        let mut harness = Harness::open(VINTAGE);
        open(&mut harness, &[HUNTING_STAGE]);
        let start = |stage_id| start_hunting(&harness.world, harness.player, stage_id);
        assert_eq!(start(HUNTING_LATE_STAGE), Err(Retcode::FAIL));
        assert_eq!(start(404), Err(Retcode::FAIL));
    }

    #[test]
    fn a_login_forces_out_every_held_hunting_bundle_and_a_relogin_keeps_them() {
        let mut harness = Harness::open(VINTAGE);
        let mut caught = harness.world.resource_mut::<Caught>();
        caught.held.extend(HUNTING_BUNDLES);
        caught.relogin = true;
        caught.unregistered_bundles.clear();

        harness.relog();
        assert!(harness.caught().unregistered_bundles.is_empty());

        harness.world.resource_mut::<Caught>().relogin = false;
        harness.relog();

        let forced = HUNTING_BUNDLES.map(|bundle_id| UnregisterGroupBundle {
            uid: UID,
            bundle_id,
            force: true,
        });
        assert_eq!(harness.caught().unregistered_bundles, forced);
    }

    #[test]
    fn a_login_leaves_a_hunting_bundle_nobody_holds() {
        let mut harness = Harness::open(VINTAGE);
        let mut caught = harness.world.resource_mut::<Caught>();
        caught.held.insert(HUNTING_BUNDLES[1]);
        caught.unregistered_bundles.clear();

        harness.relog();

        assert_eq!(harness.unregistered_bundles(), [HUNTING_BUNDLES[1]]);
    }

    #[test]
    fn a_started_hunting_gallery_counts_its_quest_trigger_each_time() {
        let mut harness = Harness::open(VINTAGE);
        let player = harness.player;

        hunting_gallery_started(&mut harness.world, player, HUNTING_STAGE);
        hunting_gallery_started(&mut harness.world, player, HUNTING_STAGE);
        hunting_gallery_started(&mut harness.world, player, 404);
        harness.settle();

        let counts = harness.record(VINTAGE).quest_contents;
        assert_eq!(counts, BTreeMap::from([(HUNTING_TRIGGER, 2)]));
        assert_eq!(harness.caught().trigger_updates.len(), 2);
        let mut closed = Harness::new();
        let player = closed.player;
        hunting_gallery_started(&mut closed.world, player, HUNTING_STAGE);
        closed.settle();
        assert!(closed.caught().trigger_updates.is_empty());
    }

    #[test]
    fn the_detail_lists_every_hunting_stage() {
        let mut harness = Harness::open(VINTAGE);
        open(&mut harness, &[HUNTING_STAGE]);

        let info = activity_info(&harness.world, harness.player, ActivityId(VINTAGE));

        let Some(Detail::VintageInfo(detail)) = info.unwrap().detail else {
            panic!("no vintage detail");
        };
        let stages: Vec<_> = detail
            .hunting_stage_map
            .values()
            .map(|stage| {
                (
                    stage.stage_id,
                    stage.is_open,
                    stage.is_finish,
                    stage.record_value,
                )
            })
            .collect();
        let expected = [
            (HUNTING_STAGE, true, false, 0),
            (HUNTING_LATE_STAGE, false, false, 0),
            (HUNTING_BOSS_STAGE, false, false, 0),
        ];
        assert_eq!(stages, expected);
        let map = &detail.hunting_stage_map;
        assert!(map[&HUNTING_STAGE].open_time < map[&HUNTING_LATE_STAGE].open_time);
    }

    fn first(stage_id: u32, score: u32) -> HuntingSettled {
        let info = VintageHuntingFirstStageSettleInfo {
            score,
            timid_cnt: 2,
            ..VintageHuntingFirstStageSettleInfo::default()
        };
        HuntingSettled {
            stage_id,
            info: Info::FirstStageInfo(info),
            capture_no_battle_num: 0,
            capture_type_num: 0,
            boss_weak_times: 0,
        }
    }

    fn third(left_time: u32, is_success: bool, boss_weak_times: u32) -> HuntingSettled {
        let info = VintageHuntingThirdStageSettleInfo {
            left_time,
            is_success,
            ..VintageHuntingThirdStageSettleInfo::default()
        };
        HuntingSettled {
            stage_id: HUNTING_BOSS_STAGE,
            info: Info::ThirdStageInfo(info),
            capture_no_battle_num: 0,
            capture_type_num: 0,
            boss_weak_times,
        }
    }

    fn settle(
        harness: &mut Harness,
        settled: &HuntingSettled,
    ) -> Vec<SceneGalleryVintageHuntingSettleNotify> {
        let player = harness.player;
        hunting_settled(&mut harness.world, player, settled);
        harness.settle();
        harness.sent_of::<SceneGalleryVintageHuntingSettleNotify>()
    }

    fn of<M: TryFrom<Packet>>(packets: &[Packet]) -> Vec<M> {
        let packets = packets.iter().cloned();
        packets
            .filter_map(|packet| M::try_from(packet).ok())
            .collect()
    }

    fn record(harness: &Harness, stage_id: u32) -> Option<VintageHuntingRecordBin> {
        let detail =
            read_detail::<VintageDetailBin>(&harness.world, harness.player, ActivityId(VINTAGE));
        detail
            .unwrap_or_default()
            .hunting_records
            .get(&stage_id)
            .cloned()
    }

    #[test]
    fn a_first_stage_settle_keeps_the_best_score_and_notifies_a_new_record() {
        let mut harness = Harness::open(VINTAGE);
        open(&mut harness, &[HUNTING_STAGE]);
        harness.sent();

        let best = settle(&mut harness, &first(HUNTING_STAGE, 300));
        let player = harness.player;
        hunting_settled(&mut harness.world, player, &first(HUNTING_STAGE, 200));
        harness.settle();
        let packets = harness.sent();
        let worse: Vec<SceneGalleryVintageHuntingSettleNotify> = of(&packets);
        let infos: Vec<ActivityInfoNotify> = of(&packets);

        assert!(best[0].is_new_record);
        assert!(!worse[0].is_new_record);
        assert_eq!(worse[0].stage_id, HUNTING_STAGE);
        let Some(Info::FirstStageInfo(info)) = &worse[0].info else {
            panic!("no first stage info");
        };
        assert_eq!((info.score, info.timid_cnt), (200, 2));
        let expected = VintageHuntingRecordBin {
            record_value: 300,
            is_finish: true,
            ..VintageHuntingRecordBin::default()
        };
        assert_eq!(record(&harness, HUNTING_STAGE), Some(expected));
        assert_eq!(infos.len(), 1);
    }

    #[test]
    fn a_settle_finishing_a_row_watcher_reports_the_watcher_counts() {
        let mut harness = Harness::open(VINTAGE);
        open(&mut harness, &[HUNTING_STAGE]);

        let short = settle(&mut harness, &first(HUNTING_STAGE, 499));
        let reached = settle(&mut harness, &first(HUNTING_STAGE, 500));
        let again = settle(&mut harness, &first(HUNTING_STAGE, 600));

        assert!(!short[0].has_new_watcher);
        assert_eq!(short[0].total_watcher_num, 0);
        let counts = |notify: &SceneGalleryVintageHuntingSettleNotify| {
            let num = (notify.finished_watcher_num, notify.total_watcher_num);
            (notify.has_new_watcher, num)
        };
        assert_eq!(counts(&reached[0]), (true, (1, 2)));
        assert_eq!(counts(&again[0]), (false, (0, 0)));
        assert_eq!(harness.watcher_cur(HUNTING_SCORE_WATCHER), 1);
    }

    #[test]
    fn a_third_stage_settle_adds_weak_times_and_counts_a_success() {
        let mut harness = Harness::open(VINTAGE);
        open(&mut harness, &[HUNTING_BOSS_STAGE]);

        settle(&mut harness, &third(40, false, 2));
        let lost = harness.watcher_cur(HUNTING_BOSS_WATCHER);
        let won = settle(&mut harness, &third(30, true, 1));

        assert_eq!(lost, 0);
        assert_eq!(harness.watcher_cur(HUNTING_BOSS_WATCHER), 1);
        assert_eq!(harness.watcher_cur(HUNTING_WEAK_WATCHER), 1);
        let detail =
            read_detail::<VintageDetailBin>(&harness.world, harness.player, ActivityId(VINTAGE));
        assert_eq!(detail.unwrap().boss_weak_times, 3);
        assert!(!won[0].is_new_record);
        assert_eq!(
            record(&harness, HUNTING_BOSS_STAGE).unwrap().record_value,
            40
        );
    }

    #[test]
    fn a_settle_of_an_unopened_stage_or_closed_vintage_does_nothing() {
        let mut closed = Harness::new();
        let nothing = settle(&mut closed, &first(HUNTING_STAGE, 900));
        assert!(nothing.is_empty());

        let mut harness = Harness::open(VINTAGE);
        open(&mut harness, &[HUNTING_STAGE]);
        harness.sent();
        let unopened = settle(&mut harness, &first(HUNTING_LATE_STAGE, 900));
        let unknown = settle(&mut harness, &first(404, 900));

        assert!(unopened.is_empty() && unknown.is_empty());
        assert_eq!(record(&harness, HUNTING_LATE_STAGE), None);
        assert_eq!(harness.watcher_cur(HUNTING_SCORE_WATCHER), 0);
    }

    #[test]
    fn a_second_stage_settle_records_its_captures() {
        let mut harness = Harness::open(VINTAGE);
        open(&mut harness, &[HUNTING_LATE_STAGE]);
        let info = VintageHuntingSecondStageSettleInfo {
            capture_animal_num: 4,
            total_num: 9,
            animal_count_map: [(28_020_310, 4)].into(),
            ..VintageHuntingSecondStageSettleInfo::default()
        };
        let settled = HuntingSettled {
            stage_id: HUNTING_LATE_STAGE,
            info: Info::SecondStageInfo(info),
            capture_no_battle_num: 1,
            capture_type_num: 1,
            boss_weak_times: 0,
        };

        let sent = settle(&mut harness, &settled);

        assert!(sent[0].is_new_record);
        assert_eq!(
            record(&harness, HUNTING_LATE_STAGE).unwrap().record_value,
            4
        );
    }

    #[test]
    fn the_detail_shows_each_stage_record() {
        let mut harness = Harness::open(VINTAGE);
        open(&mut harness, &[HUNTING_STAGE]);
        settle(&mut harness, &first(HUNTING_STAGE, 350));

        let info = activity_info(&harness.world, harness.player, ActivityId(VINTAGE));

        let Some(Detail::VintageInfo(detail)) = info.unwrap().detail else {
            panic!("no vintage detail");
        };
        let shown = &detail.hunting_stage_map[&HUNTING_STAGE];
        assert_eq!((shown.record_value, shown.is_finish), (350, true));
        assert!(!detail.hunting_stage_map[&HUNTING_LATE_STAGE].is_finish);
    }
}
