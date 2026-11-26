//! Official `FungusFighterActivity`'s held fungus and its training and plot dungeon entries.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_quest::intent::{GroupUnload, InitSuite, RegisterDynamicGroup};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ActivityInfoNotify, FungusDetail, FungusFighterDetailInfo, FungusPlotStageDetail,
    FungusTrainingDungeonDetail,
};
use open_shen_protobuf::Message;
use open_shen_resources::{
    FungusCampRow, GroupLinksBundleRow, NewActivityType, ResourcePack, WatcherTriggerType,
};
use open_shen_types::{DungeonId, GroupId, MonsterId, Retcode};
use tracing::warn;

use crate::calendar::schedule_day_index;
use crate::dungeon_context::{ActivityDungeon, DungeonStart, opening_of_type};
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::activity_info;
use crate::kind::ActivityKind;
use crate::proto::{FungusBin, FungusFighterDetailBin};
use crate::quest_content::update_quest_content;
use crate::record::Activities;
use crate::send_to;
use crate::vintage::{group_scene, unregister};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: register_open_camps,
    on_settle: unregister_camps,
    on_login,
    on_daily_refresh,
    detail,
    ..ActivityKind::base(NewActivityType::FungusFighter)
};

/// Official `FungusFighterDungeonContext`, for both the training and the plot dungeons.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FungusFighterDungeon {
    pub fungus_ids: Vec<u32>,
    pub fungus_config_ids: Vec<u32>,
    pub candidates: BTreeSet<u32>,
    pub rand_index: u32,
    pub monster_pool: Vec<u32>,
    pub cur_round: u32,
}

/// Official `isFungusCaptured`: `None` when no fungus row captures as `monster_id`.
pub fn is_captured(
    world: &World,
    player: Entity,
    activity: ActivityId,
    monster_id: MonsterId,
) -> Option<bool> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().fungus.by_capture_monster(monster_id)?;
    let detail = read(world, player, activity).unwrap_or_default();
    Some(find(&detail, row.id).is_some())
}

/// Official `fungusCapture`, from the capture gallery's score update.
pub fn capture(world: &mut World, player: Entity, monster_id: MonsterId) -> Result<(), Retcode> {
    let (activity, schedule) = opening(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().fungus;
    let row = tables.by_capture_monster(monster_id);
    let row = row.ok_or(Retcode::FAIL)?;
    let camp = tables.camps.get(row.camp_id).ok_or(Retcode::FAIL)?;
    if !is_open(world, schedule, camp.unlock_day) {
        return Err(Retcode::FAIL);
    }

    hold(world, player, activity, row.id);
    Ok(())
}

/// Official GM `FUNGUS_FIGHTER CAPTURE`: no camp check.
pub fn capture_by_gm(world: &mut World, player: Entity, fungus_id: u32) -> Result<(), Retcode> {
    let (activity, _) = opening(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    if data.activity().fungus.fungus.get(fungus_id).is_none() {
        return Err(Retcode::FAIL);
    }

    hold(world, player, activity, fungus_id);
    Ok(())
}

/// Official GM `FUNGUS_FIGHTER CULTIVATE`: the cultivate event goes out on every call.
pub fn cultivate_by_gm(
    world: &mut World,
    player: Entity,
    cultivate_id: u32,
    step: u32,
) -> Result<(), Retcode> {
    let (activity, _) = opening(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().fungus.cultivates.get(cultivate_id);
    let row = row.ok_or(Retcode::FAIL)?;
    if step < row.min_step {
        return Err(Retcode::FAIL);
    }

    let mut detail = read(world, player, activity).unwrap_or_default();
    let held = detail
        .fungus
        .iter_mut()
        .find(|held| held.id == row.fungus_id);
    let held = held.ok_or(Retcode::FAIL)?;
    if !held.is_cultivate {
        held.is_cultivate = true;
        write(world, player, activity, &detail);
        if row.task_id != 0 {
            update_quest_content(world, player, activity, row.task_id);
        }
        send_info(world, player, activity);
    }

    let kind = WatcherTriggerType::FungusFighterCultivateFungus;
    let cultivated = Cultivated { cultivate_id, step };
    watcher::report_with(world, player, kind, &cultivated, cultivate_step);

    Ok(())
}

/// Official `FungusFighterCultivateFungusEvent`.
struct Cultivated {
    cultivate_id: u32,
    step: u32,
}

/// Official `FungusFighterCultivateFungusWatcher`: `param[0]` the row, `param[1]` a step limit.
fn cultivate_step(config: &WatcherConfig, cultivated: &Cultivated) -> Option<Step> {
    let limit = config.param(1).unwrap_or(0);
    let within = limit == 0 || cultivated.step <= limit;
    (config.param(0) == Some(cultivated.cultivate_id) && within).then_some(Step::Add(1))
}

/// Official `enterFungusFighterTrainingDungeon`'s checks and `fillTrainingDungeonContext`.
pub fn start_training(
    world: &World,
    player: Entity,
    dungeon_id: DungeonId,
) -> Result<DungeonStart, Retcode> {
    let (activity, schedule) = opening(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().fungus.training_dungeons.get(dungeon_id);
    let row = row.ok_or(Retcode::FAIL)?;
    if !is_open(world, schedule, row.unlock_day) {
        return Err(Retcode::FUNGUS_FIGHTER_TRAINING_DUNGEON_NOT_OPEN);
    }

    let detail = read(world, player, activity).unwrap_or_default();
    let cultivated = |id: &&u32| find(&detail, **id).is_some_and(|held| held.is_cultivate);
    let valid = row.valid_fungus_id_list.iter().filter(cultivated);
    let candidates: BTreeSet<u32> = valid.copied().collect();
    let context = FungusFighterDungeon {
        cur_round: u32::from(!candidates.is_empty()),
        candidates,
        ..FungusFighterDungeon::default()
    };
    Ok(DungeonStart {
        dungeon_id,
        context: ActivityDungeon::FungusFighter(context),
        revise_level: None,
    })
}

/// Official `enterFungusFighterPlotDungeon`'s checks and context, ids kept in pick order.
pub fn start_plot(
    world: &World,
    player: Entity,
    dungeon_id: DungeonId,
    fungus_ids: Vec<u32>,
) -> Result<DungeonStart, Retcode> {
    let (activity, schedule) = opening(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().fungus;
    let base = tables.bases.get(activity.0).ok_or(Retcode::FAIL)?;
    if fungus_ids.len() != base.fungus_fighter_team_num as usize {
        return Err(Retcode::FAIL);
    }
    let row = tables.plot_dungeons.get(dungeon_id).ok_or(Retcode::FAIL)?;
    if !is_open(world, schedule, row.unlock_day) {
        return Err(Retcode::FUNGUS_FIGHTER_PLOT_STAGE_NOT_OPEN);
    }

    let detail = read(world, player, activity).unwrap_or_default();
    let mut context = FungusFighterDungeon::default();
    for &id in &fungus_ids {
        if !row.valid_fungus_id_list.contains(&id) {
            return Err(Retcode::FUNGUS_FIGHTER_FUNGUS_ID_CONFIG_NOT_VALID);
        }
        let fungus = tables.fungus.get(id).ok_or(Retcode::FAIL)?;
        let repeated = context.fungus_ids.contains(&id)
            || context.fungus_config_ids.contains(&fungus.config_id);
        if repeated {
            return Err(Retcode::FAIL);
        }
        let cultivated = find(&detail, id).is_some_and(|held| held.is_cultivate);
        if !cultivated && !row.locked_fungus_id_list.contains(&id) {
            return Err(Retcode::FUNGUS_FIGHTER_FUNGUS_NOT_CULTIVATED);
        }
        context.fungus_ids.push(id);
        context.fungus_config_ids.push(fungus.config_id);
    }
    let locked = &row.locked_fungus_id_list;
    if !locked.iter().all(|id| fungus_ids.contains(id)) {
        return Err(Retcode::FAIL);
    }

    Ok(DungeonStart {
        dungeon_id,
        context: ActivityDungeon::FungusFighter(context),
        revise_level: None,
    })
}

/// Official `onLogin` counts finished camps; registering them again is our server-only stand-in.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    register_open_camps(world, player, activity);
    count_finished_camps(world, player, activity);
}

/// Official `updateFinishedCampQuestProgress`: each finished camp's task counts once.
fn count_finished_camps(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
    else {
        return;
    };
    let counted = |task: u32| record.quest_contents.contains_key(&task);
    let detail = read(world, player, activity).unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().fungus;
    let finished = |camp: &FungusCampRow| {
        let mut camp_fungus = tables
            .fungus
            .iter()
            .filter(|row| row.camp_id == camp.camp_id);
        camp_fungus.all(|row| find(&detail, row.id).is_some())
    };
    let tasks: Vec<u32> = tables
        .camps
        .iter()
        .filter(|camp| camp.task_id != 0 && !counted(camp.task_id) && finished(camp))
        .map(|camp| camp.task_id)
        .collect();

    for task in tasks {
        update_quest_content(world, player, activity, task);
    }
}

/// Official `onDailyRefresh` sends the info, so a stage opened today shows without a relog.
fn on_daily_refresh(world: &mut World, player: Entity, activity: ActivityId) {
    register_open_camps(world, player, activity);
    send_info(world, player, activity);
}

/// Official registers each camp's bundle by a server-only exec; its `unlockDay` stands in (079).
fn register_open_camps(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let Some(schedule) = record.map(|record| record.schedule_id) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let camps = data.activity().fungus.camps.iter();
    let open = camps.filter(|camp| is_open(world, schedule, camp.unlock_day));
    let bundles = open.filter_map(|camp| camp_bundle(&data, camp));
    let groups: Vec<(GroupId, u32)> = bundles
        .flat_map(|bundle| {
            bundle
                .group_list
                .iter()
                .map(|&group| (group, bundle.revise_level))
        })
        .collect();

    for (group_id, revise_level) in groups {
        let register = RegisterDynamicGroup {
            uid,
            scene_id: group_scene(world, group_id),
            group_id,
            revise_level,
            suite: InitSuite::Keep,
        };
        request(world, register);
    }
}

/// Every camp's groups, open or not, since the schedule may already be gone.
fn unregister_camps(world: &mut World, player: Entity, _: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let camps = data.activity().fungus.camps.iter();
    let bundles = camps.filter_map(|camp| camp_bundle(&data, camp));
    let groups = bundles.flat_map(|bundle| bundle.group_list.iter().copied());
    unregister(world, player, groups.collect(), GroupUnload::Now);
}

fn camp_bundle<'a>(
    data: &'a ResourcePack,
    camp: &FungusCampRow,
) -> Option<&'a GroupLinksBundleRow> {
    data.exploration()
        .group_link_bundles
        .get(camp.group_link_id)
}

/// The held fungus by id, every plot stage and training dungeon with its open state.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let detail = read(world, player, activity)?;
    let record = world.get::<Activities>(player)?.get(activity)?;
    let schedule = record.schedule_id;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().fungus;
    let fungus = detail.fungus.iter().map(|held| FungusDetail {
        fungus_id: held.id,
        is_cultivate: held.is_cultivate,
        ..FungusDetail::default()
    });
    let plots = tables
        .plot_dungeons
        .iter()
        .map(|row| FungusPlotStageDetail {
            stage_id: row.plot_stage_id,
            is_open: is_open(world, schedule, row.unlock_day),
            ..FungusPlotStageDetail::default()
        });
    let trainings = tables
        .training_dungeons
        .iter()
        .map(|row| FungusTrainingDungeonDetail {
            dungeon_id: row.dungeon_id.0,
            is_open: is_open(world, schedule, row.unlock_day),
            ..FungusTrainingDungeonDetail::default()
        });

    Some(Detail::FungusFighterInfo(FungusFighterDetailInfo {
        fungus_detail_list: fungus.collect(),
        plot_stage_detail_list: plots.collect(),
        training_dungeon_detail_list: trainings.collect(),
        ..FungusFighterDetailInfo::default()
    }))
}

fn opening(world: &World, player: Entity) -> Result<(ActivityId, ActivityScheduleId), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::FungusFighter);
    opening.ok_or(Retcode::ACTIVITY_CLOSE)
}

/// Official opens camps and stages by server-only execs; the row's day stands in (079).
fn is_open(world: &World, schedule: ActivityScheduleId, unlock_day: u32) -> bool {
    schedule_day_index(world, schedule).is_some_and(|day| day >= unlock_day)
}

fn find(detail: &FungusFighterDetailBin, fungus_id: u32) -> Option<&FungusBin> {
    detail.fungus.iter().find(|held| held.id == fungus_id)
}

/// Holds `fungus_id` with the next capture order unless already held, then the info.
fn hold(world: &mut World, player: Entity, activity: ActivityId, fungus_id: u32) {
    let mut detail = read(world, player, activity).unwrap_or_default();
    let Err(at) = detail
        .fungus
        .binary_search_by_key(&fungus_id, |held| held.id)
    else {
        return;
    };
    detail.capture_order += 1;
    let held = FungusBin {
        id: fungus_id,
        capture_order: detail.capture_order,
        ..FungusBin::default()
    };
    detail.fungus.insert(at, held);
    write(world, player, activity, &detail);

    let kind = WatcherTriggerType::FungusFighterCaptureFungus;
    watcher::report_with(world, player, kind, &fungus_id, capture_step);
    send_info(world, player, activity);
}

/// Official `FungusFighterCaptureFungusWatcher`: `param[0]` the fungus.
fn capture_step(config: &WatcherConfig, fungus_id: &u32) -> Option<Step> {
    (config.param(0) == Some(*fungus_id)).then_some(Step::Add(1))
}

fn read(world: &World, player: Entity, activity: ActivityId) -> Option<FungusFighterDetailBin> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let detail = FungusFighterDetailBin::decode(&record.detail[..]).unwrap_or_else(|error| {
        warn!("fungus fighter {activity:?}: unreadable detail, read as fresh: {error}");
        FungusFighterDetailBin::default()
    });
    Some(detail)
}

fn write(world: &mut World, player: Entity, activity: ActivityId, detail: &FungusFighterDetailBin) {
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_types::{SceneId, UnixMillis};

    use super::*;
    use crate::testing::*;

    fn open(harness: &mut Harness) {
        harness.apply_next(vec![month(1, FUNGUS)]);
        harness.sent();
    }

    fn held(harness: &Harness) -> Vec<(u32, bool, u32)> {
        let detail = FungusFighterDetailBin::decode(&harness.record(FUNGUS).detail[..]).unwrap();
        let fungus = detail.fungus.into_iter();
        fungus
            .map(|held| (held.id, held.is_cultivate, held.capture_order))
            .collect()
    }

    fn day(harness: &mut Harness, day: u64) {
        harness.advance_to(UnixMillis(BEGIN.0 + (day - 1) * DAY_MS + 3_600_000));
    }

    fn capture_monster(harness: &mut Harness, monster: MonsterId) -> Result<(), Retcode> {
        let player = harness.player;
        let captured = capture(&mut harness.world, player, monster);
        harness.settle();
        captured
    }

    fn gm(harness: &mut Harness, fungus: &[u32], cultivate: bool) {
        let player = harness.player;
        for &id in fungus {
            capture_by_gm(&mut harness.world, player, id).unwrap();
            if cultivate {
                let row = cultivate_row(harness, id);
                cultivate_by_gm(&mut harness.world, player, row, 1).unwrap();
            }
        }
        harness.settle();
        harness.sent();
    }

    fn cultivate_row(harness: &Harness, fungus_id: u32) -> u32 {
        let data = harness.world.resource::<GameData>().0.clone();
        let mut rows = data.activity().fungus.cultivates.iter();
        let row = rows.find(|row| row.fungus_id == fungus_id);
        row.expect("the test pack has a cultivate row per cultivated fungus")
            .cultivate_id
    }

    fn cultivate(harness: &mut Harness, cultivate_id: u32, step: u32) -> Result<(), Retcode> {
        let player = harness.player;
        let cultivated = cultivate_by_gm(&mut harness.world, player, cultivate_id, step);
        harness.settle();
        cultivated
    }

    fn registered_groups(harness: &Harness) -> Vec<GroupId> {
        let registered = harness.caught().registered.iter();
        registered.map(|intent| intent.group_id).collect()
    }

    fn context(start: DungeonStart) -> FungusFighterDungeon {
        match start.context {
            ActivityDungeon::FungusFighter(context) => context,
            other => panic!("not a fungus fighter context: {other:?}"),
        }
    }

    #[test]
    fn capture_holds_a_fungus_of_an_open_camp_once() {
        let mut harness = Harness::new();
        open(&mut harness);

        assert_eq!(capture_monster(&mut harness, FUNGUS_ONE_MONSTER), Ok(()));
        assert_eq!(capture_monster(&mut harness, FUNGUS_FIVE_MONSTER), Ok(()));
        assert_eq!(capture_monster(&mut harness, FUNGUS_ONE_MONSTER), Ok(()));

        assert_eq!(held(&harness), [(1, false, 1), (5, false, 2)]);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        assert_eq!(infos.len(), 2, "one info per new fungus");
    }

    #[test]
    fn a_new_capture_moves_its_fungus_watcher_once() {
        let mut harness = Harness::new();
        open(&mut harness);
        let watcher_id = WatcherId::new(WatcherKind::Activity, FUNGUS_CAPTURE_WATCHER);
        let cur = |harness: &Harness| {
            let progress = watcher::progress(&harness.world, harness.player, watcher_id);
            progress.map_or(0, |progress| progress.cur)
        };

        gm(&mut harness, &[2], false);
        assert_eq!(cur(&harness), 0);
        capture_monster(&mut harness, FUNGUS_ONE_MONSTER).unwrap();
        assert_eq!(cur(&harness), 1);
        capture_monster(&mut harness, FUNGUS_ONE_MONSTER).unwrap();
        gm(&mut harness, &[1], false);

        assert_eq!(cur(&harness), 1);
    }

    #[test]
    fn capture_refuses_a_closed_camp_an_unknown_monster_or_no_activity() {
        let mut closed = Harness::new();
        let refused = capture_monster(&mut closed, FUNGUS_ONE_MONSTER);
        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));

        let mut harness = Harness::new();
        open(&mut harness);
        let late_camp = capture_monster(&mut harness, FUNGUS_TWO_MONSTER);
        assert_eq!(late_camp, Err(Retcode::FAIL));
        let no_camp_row = capture_monster(&mut harness, FUNGUS_NO_CAMP_MONSTER);
        assert_eq!(no_camp_row, Err(Retcode::FAIL));
        let unknown = capture_monster(&mut harness, MonsterId(21_010_101));
        assert_eq!(unknown, Err(Retcode::FAIL));
        assert_eq!(held(&harness), []);

        day(&mut harness, 2);
        assert_eq!(capture_monster(&mut harness, FUNGUS_TWO_MONSTER), Ok(()));
        assert_eq!(held(&harness), [(2, false, 1)]);
    }

    #[test]
    fn is_captured_reads_the_record_by_capture_monster() {
        let mut harness = Harness::new();
        open(&mut harness);
        capture_monster(&mut harness, FUNGUS_ONE_MONSTER).unwrap();

        let (world, player) = (&harness.world, harness.player);
        let activity = ActivityId(FUNGUS);
        assert_eq!(
            is_captured(world, player, activity, FUNGUS_ONE_MONSTER),
            Some(true)
        );
        assert_eq!(
            is_captured(world, player, activity, FUNGUS_FIVE_MONSTER),
            Some(false)
        );
        let unknown = is_captured(world, player, activity, MonsterId(21_010_101));
        assert_eq!(unknown, None);
    }

    #[test]
    fn gm_capture_skips_the_camp_and_cultivate_needs_a_held_fungus() {
        let mut harness = Harness::new();
        open(&mut harness);
        let player = harness.player;

        assert_eq!(capture_by_gm(&mut harness.world, player, 2), Ok(()));
        assert_eq!(capture_by_gm(&mut harness.world, player, 2), Ok(()));
        assert_eq!(
            capture_by_gm(&mut harness.world, player, 404),
            Err(Retcode::FAIL)
        );
        assert_eq!(cultivate(&mut harness, 5, 1), Ok(()));
        assert_eq!(cultivate(&mut harness, 4, 1), Err(Retcode::FAIL));

        assert_eq!(held(&harness), [(2, true, 1)]);
    }

    #[test]
    fn gm_cultivation_counts_the_cultivate_task_once() {
        let mut harness = Harness::new();
        open(&mut harness);
        gm(&mut harness, &[1, 2], true);

        cultivate(&mut harness, 1, 1).unwrap();

        let counts = harness.record(FUNGUS).quest_contents;
        assert_eq!(counts, BTreeMap::from([(FUNGUS_CULTIVATE_TASK, 1)]));
        let published = &harness.caught().trigger_updates;
        assert_eq!(published.len(), 1);
    }

    #[test]
    fn gm_cultivation_refuses_an_unknown_row_or_a_step_under_its_min() {
        let mut harness = Harness::new();
        open(&mut harness);
        gm(&mut harness, &[1], false);

        assert_eq!(cultivate(&mut harness, 404, 1), Err(Retcode::FAIL));
        assert_eq!(cultivate(&mut harness, 1, 0), Err(Retcode::FAIL));

        assert_eq!(held(&harness), [(1, false, 1)]);
    }

    #[test]
    fn every_gm_cultivation_moves_the_watchers_its_row_and_step_match() {
        let mut harness = Harness::new();
        open(&mut harness);
        gm(&mut harness, &[1], false);
        let cur = |harness: &Harness, watcher: u32| {
            let watcher_id = WatcherId::new(WatcherKind::Activity, watcher);
            let progress = watcher::progress(&harness.world, harness.player, watcher_id);
            progress.map_or(0, |progress| progress.cur)
        };

        cultivate(&mut harness, 1, 9).unwrap();
        assert_eq!(cur(&harness, FUNGUS_CULTIVATE_WATCHER), 1);
        assert_eq!(cur(&harness, FUNGUS_CULTIVATE_STEP_WATCHER), 0);
        cultivate(&mut harness, 1, 7).unwrap();
        cultivate(&mut harness, 2, 1).unwrap_err();

        assert_eq!(cur(&harness, FUNGUS_CULTIVATE_WATCHER), 2);
        assert_eq!(cur(&harness, FUNGUS_CULTIVATE_STEP_WATCHER), 1);
        assert_eq!(cur(&harness, FUNGUS_OTHER_CULTIVATE_WATCHER), 0);
    }

    #[test]
    fn start_training_takes_the_held_cultivated_valid_fungus_as_candidates() {
        let mut harness = Harness::new();
        open(&mut harness);
        let start = |harness: &Harness| {
            start_training(&harness.world, harness.player, TRAINING_DUNGEON).unwrap()
        };

        let empty = context(start(&harness));
        assert_eq!(empty, FungusFighterDungeon::default());

        gm(&mut harness, &[1, 2, 5], true);
        gm(&mut harness, &[9], false);
        let started = start(&harness);

        assert_eq!(started.dungeon_id, TRAINING_DUNGEON);
        assert_eq!(started.revise_level, None);
        let context = context(started);
        assert_eq!(context.candidates, BTreeSet::from([1, 5]));
        assert_eq!(context.cur_round, 1);
        assert_eq!((context.rand_index, context.monster_pool.len()), (0, 0));
    }

    #[test]
    fn start_training_refuses_no_activity_an_unknown_dungeon_or_a_closed_stage() {
        let closed = Harness::new();
        let refused = start_training(&closed.world, closed.player, TRAINING_DUNGEON);
        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));

        let mut harness = Harness::new();
        open(&mut harness);
        let start =
            |harness: &Harness, dungeon| start_training(&harness.world, harness.player, dungeon);
        assert_eq!(start(&harness, PLOT_DUNGEON), Err(Retcode::FAIL));
        let not_open = Err(Retcode::FUNGUS_FIGHTER_TRAINING_DUNGEON_NOT_OPEN);
        assert_eq!(start(&harness, LATE_TRAINING_DUNGEON), not_open);

        day(&mut harness, 2);
        assert!(start(&harness, LATE_TRAINING_DUNGEON).is_ok());
    }

    #[test]
    fn start_plot_keeps_the_picked_fungus_and_their_config_ids() {
        let mut harness = Harness::new();
        open(&mut harness);
        gm(&mut harness, &[5, 9, 10], true);

        let picks = vec![9, 1, 5, 10];
        let started = start_plot(&harness.world, harness.player, PLOT_DUNGEON, picks).unwrap();

        assert_eq!(started.dungeon_id, PLOT_DUNGEON);
        let context = context(started);
        assert_eq!(context.fungus_ids, [9, 1, 5, 10]);
        assert_eq!(
            context.fungus_config_ids,
            [10_001_031, 10_001_023, 10_001_027, 10_001_032]
        );
        assert_eq!(context.cur_round, 0);
    }

    #[test]
    fn start_plot_refuses_each_bad_pick_with_officials_retcode() {
        let closed = Harness::new();
        let refused = start_plot(
            &closed.world,
            closed.player,
            PLOT_DUNGEON,
            vec![1, 5, 9, 10],
        );
        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));

        let mut harness = Harness::new();
        open(&mut harness);
        gm(&mut harness, &[2, 5, 9, 10], true);
        let start = |dungeon, picks: &[u32]| {
            start_plot(&harness.world, harness.player, dungeon, picks.to_vec())
        };

        assert_eq!(start(PLOT_DUNGEON, &[1, 5, 9]), Err(Retcode::FAIL));
        assert_eq!(start(TRAINING_DUNGEON, &[1, 5, 9, 10]), Err(Retcode::FAIL));
        let stage_closed = Err(Retcode::FUNGUS_FIGHTER_PLOT_STAGE_NOT_OPEN);
        assert_eq!(start(LATE_PLOT_DUNGEON, &[1, 5, 9, 10]), stage_closed);
        let not_valid = Err(Retcode::FUNGUS_FIGHTER_FUNGUS_ID_CONFIG_NOT_VALID);
        assert_eq!(start(PLOT_DUNGEON, &[1, 5, 9, 3]), not_valid);
        assert_eq!(start(PLOT_DUNGEON, &[1, 5, 5, 10]), Err(Retcode::FAIL));
        assert_eq!(start(PLOT_DUNGEON, &[1, 5, 9, 12]), Err(Retcode::FAIL));
        assert_eq!(start(PLOT_DUNGEON, &[2, 5, 9, 10]), Err(Retcode::FAIL));
        gm(&mut harness, &[1], false);
        let uncultivated = Err(Retcode::FUNGUS_FIGHTER_FUNGUS_NOT_CULTIVATED);
        let start = |picks: &[u32]| {
            start_plot(&harness.world, harness.player, PLOT_DUNGEON, picks.to_vec())
        };
        assert!(
            start(&[1, 5, 9, 10]).is_ok(),
            "a locked fungus needs no cultivation"
        );
        assert_eq!(start(&[11, 5, 9, 10]), uncultivated);
    }

    #[test]
    fn the_detail_lists_held_fungus_and_stages() {
        let mut harness = Harness::new();
        open(&mut harness);
        gm(&mut harness, &[5], true);
        gm(&mut harness, &[1], false);

        let detail = detail(&harness.world, harness.player, ActivityId(FUNGUS));

        let Some(Detail::FungusFighterInfo(info)) = detail else {
            panic!("no fungus fighter detail: {detail:?}");
        };
        let fungus = info.fungus_detail_list.iter();
        let fungus: Vec<_> = fungus
            .map(|held| (held.fungus_id, held.is_cultivate))
            .collect();
        assert_eq!(fungus, [(1, false), (5, true)]);
        let plots = info.plot_stage_detail_list.iter();
        let plots: Vec<_> = plots.map(|stage| (stage.stage_id, stage.is_open)).collect();
        assert_eq!(plots, [(PLOT_STAGE, true), (LATE_PLOT_STAGE, false)]);
        let trainings = info.training_dungeon_detail_list.iter();
        let trainings: Vec<_> = trainings
            .map(|dungeon| (DungeonId(dungeon.dungeon_id), dungeon.is_open))
            .collect();
        let expected = [(TRAINING_DUNGEON, true), (LATE_TRAINING_DUNGEON, false)];
        assert_eq!(trainings, expected);
    }

    #[test]
    fn the_open_camps_register_their_bundle_groups_until_settle() {
        let mut harness = Harness::open(FUNGUS);

        let register = RegisterDynamicGroup {
            uid: UID,
            scene_id: SceneId(3),
            group_id: CAMP_ONE_GROUP,
            revise_level: CAMP_ONE_REVISE,
            suite: InitSuite::Keep,
        };
        assert_eq!(harness.caught().registered, [register]);

        day(&mut harness, 2);
        let groups = registered_groups(&harness);
        assert_eq!(groups, [CAMP_ONE_GROUP, CAMP_ONE_GROUP, LATE_CAMP_GROUP]);

        harness.world.resource_mut::<Caught>().registered.clear();
        harness.relog();
        assert_eq!(
            registered_groups(&harness),
            [CAMP_ONE_GROUP, LATE_CAMP_GROUP]
        );

        harness.apply_next(Vec::new());
        let unregistered = &harness.caught().unregistered;
        let groups: Vec<GroupId> = unregistered
            .iter()
            .flat_map(|intent| intent.groups.clone())
            .collect();
        assert_eq!(groups, [CAMP_ONE_GROUP, LATE_CAMP_GROUP]);
        assert!(
            unregistered
                .iter()
                .all(|intent| intent.unload == GroupUnload::Now)
        );
    }

    #[test]
    fn a_login_before_the_first_calendar_registers_the_camps_once_it_lands() {
        let mut before = Harness::open(FUNGUS);
        let mut harness = Harness::restored(&before.extract());
        assert_eq!(registered_groups(&harness), []);

        harness.apply_next(vec![month(1, FUNGUS)]);

        assert_eq!(registered_groups(&harness), [CAMP_ONE_GROUP]);
    }

    #[test]
    fn the_daily_refresh_sends_the_newly_open_stages() {
        let mut harness = Harness::new();
        open(&mut harness);

        day(&mut harness, 2);

        let infos = harness.sent_of::<ActivityInfoNotify>();
        let fungus = infos
            .iter()
            .filter_map(|notify| notify.activity_info.as_ref());
        let fungus: Vec<_> = fungus.filter(|info| info.activity_id == FUNGUS).collect();
        assert_eq!(fungus.len(), 1);
        let Some(Detail::FungusFighterInfo(detail)) = &fungus[0].detail else {
            panic!("no fungus fighter detail: {:?}", fungus[0].detail);
        };
        let mut trainings = detail.training_dungeon_detail_list.iter();
        let late = trainings.find(|dungeon| DungeonId(dungeon.dungeon_id) == LATE_TRAINING_DUNGEON);
        assert!(late.is_some_and(|dungeon| dungeon.is_open));
    }

    #[test]
    fn a_login_counts_each_finished_camp_s_task_once() {
        let mut harness = Harness::new();
        open(&mut harness);
        gm(&mut harness, &[1, 5, 9, 2], false);

        harness.login();
        assert!(harness.record(FUNGUS).quest_contents.is_empty());

        gm(&mut harness, &[11], false);
        harness.login();
        harness.login();

        let counts = harness.record(FUNGUS).quest_contents;
        assert_eq!(counts, BTreeMap::from([(FUNGUS_CAMP_TASK, 1)]));
        let published = &harness.caught().trigger_updates;
        assert_eq!(published.len(), 1);
        assert_eq!(published[0].key, FUNGUS_CAMP_TASK);
    }
}
