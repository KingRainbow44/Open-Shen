//! Official `GravenInnocenceActivity`: its stage execs, the camp challenges and the detail.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::table::id_set;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    GravenInnocenceCampInfo, GravenInnocenceCampStageInfo, GravenInnocenceCarveInfo,
    GravenInnocenceCarveStageInfo, GravenInnocenceDetailInfo, GravenInnocencePhotoInfo,
    GravenInnocencePhotoObjectInfo, GravenInnocencePhotoStageInfo, GravenInnocenceRaceInfo,
    GravenInnocenceRaceLevelInfo,
};
use open_shen_resources::{
    GravenInnocenceCampStageRow, GravenInnocencePhotoStageRow, NewActivityType, ResourcePack,
    WatcherTriggerType,
};
use open_shen_types::{GroupId, Retcode, SceneId, Uid};
use tracing::debug;

use crate::MAIN_WORLD_SCENE;
use crate::cond::in_own_world;
use crate::dungeon_context::opening_of_type;
use crate::group_bundle;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{GravenCampStageBin, GravenInnocenceDetailBin, GravenPhotoObjectBin};
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    detail,
    ..ActivityKind::base(NewActivityType::GravenInnocence)
};

/// Official `execAction`'s four `OPEN_GRAVEN_INNOCENCE_*` actions, each opening its row id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GravenExec {
    CampStage(u32),
    PhotoStage(u32),
    RaceLevel(u32),
    CarveStage(u32),
}

/// Official opens a stage once; a camp stage or race level also registers its bundle.
pub(crate) fn run_exec(world: &mut World, player: Entity, activity: ActivityId, exec: GravenExec) {
    let Some(mut saved) = read_detail::<GravenInnocenceDetailBin>(world, player, activity) else {
        return debug!("graven innocence {activity:?}: no record for {exec:?}");
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();

    let bundle = match exec {
        GravenExec::CampStage(stage) => {
            let first = tables.graven_camp_stages.get(stage);
            let Some(&level_id) = first.and_then(|row| row.level_id_list.first()) else {
                return debug!("graven innocence {activity:?}: camp stage {stage} has no level");
            };
            if saved.camp_stages.contains_key(&stage) {
                return;
            }
            let bin = GravenCampStageBin {
                level_id,
                ..GravenCampStageBin::default()
            };
            saved.camp_stages.insert(stage, bin);
            camp_bundle(&data, level_id)
        }
        GravenExec::RaceLevel(level) => {
            let Some(row) = tables.graven_race_levels.get(level) else {
                return debug!("graven innocence {activity:?}: race level {level} has no row");
            };
            if saved.race_max_scores.insert(level, 0).is_some() {
                return;
            }
            Some(row.group_link_id)
        }
        GravenExec::PhotoStage(stage) => {
            let exists = tables.graven_photo_stages.get(stage).is_some();
            if !exists || !insert_sorted(&mut saved.open_photo_stages, stage) {
                return;
            }
            None
        }
        GravenExec::CarveStage(stage) => {
            let exists = tables.graven_carve_stages.get(stage).is_some();
            if !exists || !insert_sorted(&mut saved.open_carve_stages, stage) {
                return;
            }
            None
        }
    };

    write_detail(world, player, activity, &saved);
    if let Some(bundle) = bundle {
        group_bundle::register(world, player, activity, bundle);
    }
    send_info(world, player, activity);
    if let (GravenExec::PhotoStage(stage_id), Some(&PlayerUid(uid))) =
        (exec, world.get::<PlayerUid>(player))
    {
        let mark = MarkPhotoStage {
            uid,
            activity,
            stage_id,
        };
        request(world, mark);
    }
}

/// Official marks right after opening a photo stage; this follows the cond's queued registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MarkPhotoStage {
    uid: Uid,
    activity: ActivityId,
    stage_id: u32,
}

impl Intent for MarkPhotoStage {}

pub(crate) fn mark_photo_stage(world: &mut World, intent: MarkPhotoStage) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    update_photo_marks(world, player, intent.activity, intent.stage_id, 0);
}

/// Official `EVENT_GRAVEN_PHOTO_REFRESH_GROUP` with the player's uid, on the bundle's groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefreshPhotoGroups {
    pub uid: Uid,
    pub bundle_id: u32,
}

impl Intent for RefreshPhotoGroups {}

/// Official `invaildGravenPhotoBundleMark`, from the script: the bundle counts as cleared.
pub fn invalid_photo_bundle(world: &mut World, player: Entity, bundle_id: u32) {
    let opening = opening_of_type(world, player, NewActivityType::GravenInnocence);
    let Some((activity, _)) = opening else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let objects = data.activity().graven_photo_objects.iter();
    let first = objects
        .filter(|object| object.group_bundle_id == bundle_id)
        .map(|object| object.id)
        .min();
    let Some(first) = first else {
        return debug!("graven innocence {activity:?}: no photo object in bundle {bundle_id}");
    };

    let stage_id = photo_stage_of(&data, first).map_or(0, |stage| stage.id);
    update_photo_marks(world, player, activity, stage_id, bundle_id);
}

/// Official `updatePhotoBundleTrackingMark`; its reminders have no 7.2 command id.
fn update_photo_marks(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    stage_id: u32,
    invalid_bundle: u32,
) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let overall = tables.graven_overalls.get(activity.0);
    let stage = tables.graven_photo_stages.get(stage_id);
    let (Some(overall), Some(stage)) = (overall, stage) else {
        return debug!("graven innocence {activity:?}: no rows to mark photo stage {stage_id}");
    };
    let Some(saved) = read_detail::<GravenInnocenceDetailBin>(world, player, activity) else {
        return;
    };
    let objects = &tables.graven_photo_objects;
    let bundles: BTreeSet<u32> = stage
        .object_id_list
        .iter()
        .filter_map(|&object| objects.get(object))
        .map(|object| object.group_bundle_id)
        .filter(|&bundle| bundle != 0)
        .collect();
    let in_stage =
        |object: &&u32| photo_stage_of(&data, **object).map(|row| row.id) == Some(stage_id);
    let kept = saved.photo_objects.keys().filter(in_stage).count();
    let full = u32::try_from(kept).is_ok_and(|kept| kept == stage.object_limit_num);
    let reads = group_bundle::reads(world);
    let own_world = in_own_world(world, player);

    let mut target = None;
    let mut dropped = Vec::new();
    for &bundle in &bundles {
        if !(reads.is_registered)(world, player, bundle) {
            continue;
        }
        let mut members = objects
            .iter()
            .filter(|object| object.group_bundle_id == bundle);
        if full || members.all(|object| saved.photo_objects.contains_key(&object.id)) {
            group_bundle::unregister(world, player, bundle);
            dropped.push(bundle);
            continue;
        }
        let var = &overall.photo_group_var_name;
        let Some(value) = (reads.hint_group_var)(world, player, bundle, var) else {
            continue;
        };

        let cleared = bundle == invalid_bundle || value != 0;
        if target.is_some() || (own_world && cleared) {
            group_bundle::show_mark(world, player, bundle, false);
            group_bundle::activate(world, player, bundle, false);
        } else {
            target = Some(bundle);
        }
    }

    if target.is_none() {
        let mut held = bundles
            .iter()
            .copied()
            .filter(|bundle| !dropped.contains(bundle));
        target = held.find(|&bundle| (reads.is_registered)(world, player, bundle));
        if let (Some(bundle_id), Some(&PlayerUid(uid))) = (target, world.get::<PlayerUid>(player)) {
            request(world, RefreshPhotoGroups { uid, bundle_id });
        }
    }
    if let Some(bundle) = target {
        group_bundle::show_mark(world, player, bundle, true);
        group_bundle::activate(world, player, bundle, true);
    }
}

/// Official `finishPhoto`, big world only; `scene` is the player's current one, `None` if none.
pub fn finish_photo(
    world: &mut World,
    player: Entity,
    scene: Option<SceneId>,
    object_id: u32,
    param: u32,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::GravenInnocence);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let record = world
        .get::<Activities>(player)
        .and_then(|a| a.get(activity));
    if record.is_none_or(|record| record.content_closed) {
        return Err(Retcode::ACTIVITY_CLOSE);
    }
    match scene {
        None => return Err(Retcode::AVATAR_NOT_ON_SCENE),
        Some(scene) if scene != MAIN_WORLD_SCENE => return Err(Retcode::SCENE_GROUP_NOT_MATCH),
        Some(_) => {}
    }

    let data = world.resource::<GameData>().0.clone();
    let stage = photo_stage_of(&data, object_id).ok_or(Retcode::FAIL)?;
    let saved = read_detail::<GravenInnocenceDetailBin>(world, player, activity);
    let mut saved = saved.ok_or(Retcode::FAIL)?;
    if saved.open_photo_stages.binary_search(&stage.id).is_err() {
        return Err(Retcode::FAIL);
    }
    let in_stage =
        |object: &&u32| photo_stage_of(&data, **object).map(|row| row.id) == Some(stage.id);
    let kept = saved.photo_objects.keys().filter(in_stage).count();
    let full = kept >= usize::try_from(stage.object_limit_num).unwrap_or(usize::MAX);
    if full || saved.photo_objects.contains_key(&object_id) {
        return Err(Retcode::FAIL);
    }

    let now_s = world.resource::<WallClock>().now().as_secs();
    let object = GravenPhotoObjectBin {
        param,
        finish_time: u32::try_from(now_s).unwrap_or(u32::MAX),
        ..GravenPhotoObjectBin::default()
    };
    saved.photo_objects.insert(object_id, object);
    write_detail(world, player, activity, &saved);
    let kind = WatcherTriggerType::GravenInnocencePhotoCompleteNum;
    watcher::report_with(world, player, kind, &object_id, photo_step);
    send_info(world, player, activity);
    update_photo_marks(world, player, activity, stage.id, 0);

    Ok(())
}

/// Official `findPhotoStageIdByObjectId`: the first photo stage listing the object.
fn photo_stage_of(data: &ResourcePack, object_id: u32) -> Option<&GravenInnocencePhotoStageRow> {
    let mut stages = data.activity().graven_photo_stages.iter();
    stages.find(|stage| stage.object_id_list.contains(&object_id))
}

/// Official `GravenInnocencePhotoFinishWatcher`: one step when `param[0]` lists the object.
fn photo_step(config: &WatcherConfig, object_id: &u32) -> Option<Step> {
    id_set(config, 0)
        .contains(object_id)
        .then_some(Step::Add(1))
}

/// Official `onChallengeFinishEvent`, for the world owner only (`isInMyPlayerWorld`).
pub fn on_challenge_finished(
    world: &mut World,
    player: Entity,
    group: GroupId,
    challenge_index: u32,
    success: bool,
) {
    if !success {
        return;
    }
    let opening = opening_of_type(world, player, NewActivityType::GravenInnocence);
    let Some((activity, _)) = opening else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let mut levels = tables.graven_camp_levels.iter();
    let level = levels.find(|level| single_group(&data, level.group_link_id) == Some(group));
    let Some(level) = level.filter(|level| level.challenge_index == challenge_index) else {
        return;
    };

    finish_camp_level(world, player, activity, &data, level.id);
}

/// Official `finishCampLevel`: the stage's current level finishes and the next one opens.
fn finish_camp_level(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    data: &ResourcePack,
    level_id: u32,
) {
    let mut stages = data.activity().graven_camp_stages.iter();
    let Some(stage) = stages.find(|stage| stage.level_id_list.contains(&level_id)) else {
        return;
    };
    let Some(mut saved) = read_detail::<GravenInnocenceDetailBin>(world, player, activity) else {
        return;
    };
    let Some(bin) = saved.camp_stages.get_mut(&stage.id) else {
        return debug!("graven innocence {activity:?}: camp level {level_id} on a closed stage");
    };
    if bin.level_id != level_id || bin.is_finished {
        return debug!("graven innocence {activity:?}: camp level {level_id} is not current");
    }

    bin.is_finished = true;
    let at = stage.level_id_list.iter().position(|&id| id == level_id);
    let next = at.and_then(|at| stage.level_id_list.get(at + 1)).copied();
    if let Some(next) = next {
        bin.level_id = next;
        bin.is_finished = false;
    }
    write_detail(world, player, activity, &saved);

    if let Some(bundle) = camp_bundle(data, level_id) {
        group_bundle::unregister(world, player, bundle);
    }
    let kind = WatcherTriggerType::GravenInnocenceCampFinishLevel;
    watcher::report_with(world, player, kind, &level_id, camp_level_step);
    if let Some(bundle) = next.and_then(|next| camp_bundle(data, next)) {
        group_bundle::register(world, player, activity, bundle);
    }
    send_info(world, player, activity);
}

/// Official `GravenInnocenceCampFinishLevelWatcher`: one step when `param[0]` is the level.
fn camp_level_step(config: &WatcherConfig, &level_id: &u32) -> Option<Step> {
    (config.param(0) == Some(level_id)).then_some(Step::Add(1))
}

fn camp_bundle(data: &ResourcePack, level_id: u32) -> Option<u32> {
    let level = data.activity().graven_camp_levels.get(level_id)?;
    Some(level.group_link_id)
}

/// Official `findCampLevelIdByGroupId` reads only a bundle of exactly one group.
fn single_group(data: &ResourcePack, bundle_id: u32) -> Option<GroupId> {
    let bundle = data.exploration().group_link_bundles.get(bundle_id)?;
    match bundle.group_list.as_slice() {
        [group] => Some(*group),
        _ => None,
    }
}

fn insert_sorted(ids: &mut Vec<u32>, id: u32) -> bool {
    let Err(at) = ids.binary_search(&id) else {
        return false;
    };
    ids.insert(at, id);

    true
}

/// Official `toClient`; the carve edits and coins are not built.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let saved = read_detail::<GravenInnocenceDetailBin>(world, player, activity)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();

    let camp_stage = |row: &GravenInnocenceCampStageRow| {
        let first = row.level_id_list.first().copied().unwrap_or_default();
        let bin = saved.camp_stages.get(&row.id);
        GravenInnocenceCampStageInfo {
            stage_id: row.id,
            is_open: bin.is_some(),
            level_id: bin.map_or(first, |bin| bin.level_id),
            is_finished: bin.is_some_and(|bin| bin.is_finished),
            ..GravenInnocenceCampStageInfo::default()
        }
    };
    let race_level = |id: u32| GravenInnocenceRaceLevelInfo {
        level_id: id,
        is_open: saved.race_max_scores.contains_key(&id),
        max_score: saved.race_max_scores.get(&id).copied().unwrap_or_default(),
        ..GravenInnocenceRaceLevelInfo::default()
    };
    let photo_stage = |id: u32| GravenInnocencePhotoStageInfo {
        stage_id: id,
        is_open: saved.open_photo_stages.contains(&id),
        ..GravenInnocencePhotoStageInfo::default()
    };
    let photo_object =
        |(&object_id, object): (&u32, &GravenPhotoObjectBin)| GravenInnocencePhotoObjectInfo {
            object_id,
            param: object.param,
            finish_time: object.finish_time,
            ..GravenInnocencePhotoObjectInfo::default()
        };
    let carve_stage = |id: u32| GravenInnocenceCarveStageInfo {
        stage_id: id,
        is_open: saved.open_carve_stages.contains(&id),
        ..GravenInnocenceCarveStageInfo::default()
    };

    let info = GravenInnocenceDetailInfo {
        is_content_closed: record.content_closed,
        camp_info: Some(GravenInnocenceCampInfo {
            stage_info_list: tables.graven_camp_stages.iter().map(camp_stage).collect(),
            ..GravenInnocenceCampInfo::default()
        }),
        race_info: Some(GravenInnocenceRaceInfo {
            level_info_list: tables
                .graven_race_levels
                .iter()
                .map(|row| race_level(row.id))
                .collect(),
            ..GravenInnocenceRaceInfo::default()
        }),
        photo_info: Some(GravenInnocencePhotoInfo {
            stage_info_list: tables
                .graven_photo_stages
                .iter()
                .map(|row| photo_stage(row.id))
                .collect(),
            object_info_list: saved.photo_objects.iter().map(photo_object).collect(),
            ..GravenInnocencePhotoInfo::default()
        }),
        carve_info: Some(GravenInnocenceCarveInfo {
            stage_info_list: tables
                .graven_carve_stages
                .iter()
                .map(|row| carve_stage(row.id))
                .collect(),
            ..GravenInnocenceCarveInfo::default()
        }),
        ..GravenInnocenceDetailInfo::default()
    };

    Some(Detail::GravenInnocenceInfo(info))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;

    use super::*;
    use crate::testing::{
        Caught, GRAVEN, GRAVEN_CAMP_BUNDLES, GRAVEN_CAMP_GROUPS, GRAVEN_CAMP_WATCHERS,
        GRAVEN_PHOTO_BUNDLES, GRAVEN_PHOTO_WATCHER, GRAVEN_RACE_BUNDLE, Harness,
    };

    const CAMP_INDEX: u32 = 99;

    fn photo(harness: &mut Harness, object_id: u32) -> Result<(), Retcode> {
        let player = harness.player;
        let scene = Some(MAIN_WORLD_SCENE);
        let taken = finish_photo(
            &mut harness.world,
            player,
            scene,
            object_id,
            object_id + 100,
        );
        harness.settle();

        taken
    }

    fn photo_objects(harness: &Harness) -> Vec<(u32, u32)> {
        let objects = saved(harness).photo_objects.into_iter();
        objects.map(|(object, bin)| (object, bin.param)).collect()
    }

    fn exec(harness: &mut Harness, exec: GravenExec) {
        let player = harness.player;
        run_exec(&mut harness.world, player, ActivityId(GRAVEN), exec);
        harness.settle();
    }

    fn finish(harness: &mut Harness, group: GroupId, index: u32, success: bool) {
        let player = harness.player;
        on_challenge_finished(&mut harness.world, player, group, index, success);
        harness.settle();
    }

    /// Both photo bundles registered by the cond, then stage 1 opened, as 2015's exec lists them.
    fn open_photos(harness: &mut Harness, hint_vars: &[(u32, i64)]) {
        let player = harness.player;
        let mut caught = harness.world.resource_mut::<Caught>();
        caught.hint_vars.extend(hint_vars.iter().copied());

        for bundle in GRAVEN_PHOTO_BUNDLES {
            group_bundle::register(&mut harness.world, player, ActivityId(GRAVEN), bundle);
        }
        let stage = GravenExec::PhotoStage(1);
        run_exec(&mut harness.world, player, ActivityId(GRAVEN), stage);
        harness.settle();
    }

    fn marks(harness: &Harness) -> Vec<(u32, bool)> {
        let marks = harness.caught().bundle_marks.iter();
        marks.map(|mark| (mark.bundle_id, mark.shown)).collect()
    }

    fn activations(harness: &Harness) -> Vec<(u32, bool)> {
        let activations = harness.caught().bundle_activations.iter();
        activations
            .map(|change| (change.bundle_id, change.activated))
            .collect()
    }

    fn refreshes(harness: &Harness) -> Vec<u32> {
        let refreshes = harness.caught().photo_refreshes.iter();
        refreshes.map(|refresh| refresh.bundle_id).collect()
    }

    fn saved(harness: &Harness) -> GravenInnocenceDetailBin {
        read_detail(&harness.world, harness.player, ActivityId(GRAVEN)).unwrap()
    }

    fn camp(harness: &Harness, stage: u32) -> Option<(u32, bool)> {
        let saved = saved(harness);
        let bin = saved.camp_stages.get(&stage)?;
        Some((bin.level_id, bin.is_finished))
    }

    #[test]
    fn the_execs_open_each_stage_once_and_register_its_bundle() {
        let mut harness = Harness::open(GRAVEN);

        exec(&mut harness, GravenExec::CampStage(1));
        exec(&mut harness, GravenExec::RaceLevel(1));
        exec(&mut harness, GravenExec::PhotoStage(1));
        exec(&mut harness, GravenExec::CarveStage(1));
        exec(&mut harness, GravenExec::CampStage(1));
        let sent = harness.sent_of::<ActivityInfoNotify>().len();
        harness.relog();

        assert_eq!(sent, 4);
        let expected = vec![GRAVEN_CAMP_BUNDLES[0], GRAVEN_RACE_BUNDLE];
        assert_eq!(harness.registered_bundles(), expected);
        assert_eq!(camp(&harness, 1), Some((1, false)));
        let saved = saved(&harness);
        assert_eq!(
            saved.race_max_scores.into_iter().collect::<Vec<_>>(),
            [(1, 0)]
        );
        assert_eq!(
            (saved.open_photo_stages, saved.open_carve_stages),
            (vec![1], vec![1])
        );
    }

    #[test]
    fn a_stage_without_a_row_opens_nothing() {
        let mut harness = Harness::open(GRAVEN);

        exec(&mut harness, GravenExec::CampStage(9));
        exec(&mut harness, GravenExec::RaceLevel(9));
        exec(&mut harness, GravenExec::PhotoStage(9));
        exec(&mut harness, GravenExec::CarveStage(9));

        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        assert!(harness.registered_bundles().is_empty());
        assert_eq!(saved(&harness), GravenInnocenceDetailBin::default());
    }

    #[test]
    fn a_won_camp_challenge_finishes_its_level_and_opens_the_next() {
        let mut harness = Harness::open(GRAVEN);
        exec(&mut harness, GravenExec::CampStage(1));

        finish(&mut harness, GRAVEN_CAMP_GROUPS[0], CAMP_INDEX, true);
        let after_first = camp(&harness, 1);
        finish(&mut harness, GRAVEN_CAMP_GROUPS[1], CAMP_INDEX, true);

        assert_eq!(after_first, Some((2, false)));
        assert_eq!(camp(&harness, 1), Some((2, true)));
        let registered = vec![GRAVEN_CAMP_BUNDLES[0], GRAVEN_CAMP_BUNDLES[1]];
        assert_eq!(harness.registered_bundles(), registered);
        assert_eq!(harness.unregistered_bundles(), registered);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 3);
    }

    #[test]
    fn a_finished_camp_level_moves_its_own_watcher_only() {
        let mut harness = Harness::open(GRAVEN);
        exec(&mut harness, GravenExec::CampStage(1));
        let watchers = |harness: &Harness| GRAVEN_CAMP_WATCHERS.map(|id| harness.watcher_cur(id));

        finish(&mut harness, GRAVEN_CAMP_GROUPS[0], CAMP_INDEX, true);
        let after_first = watchers(&harness);
        finish(&mut harness, GRAVEN_CAMP_GROUPS[0], CAMP_INDEX, true);

        assert_eq!(after_first, [1, 0]);
        assert_eq!(watchers(&harness), [1, 0]);
    }

    #[test]
    fn a_closed_content_still_finishes_a_won_camp_level() {
        let mut harness = Harness::open(GRAVEN);
        exec(&mut harness, GravenExec::CampStage(1));
        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        let record = activities.records.get_mut(&ActivityId(GRAVEN)).unwrap();
        record.content_closed = true;

        finish(&mut harness, GRAVEN_CAMP_GROUPS[0], CAMP_INDEX, true);

        assert_eq!(camp(&harness, 1), Some((2, false)));
    }

    #[test]
    fn a_lost_wrong_or_unopened_camp_challenge_finishes_nothing() {
        let mut harness = Harness::open(GRAVEN);

        finish(&mut harness, GRAVEN_CAMP_GROUPS[0], CAMP_INDEX, true);
        exec(&mut harness, GravenExec::CampStage(1));
        finish(&mut harness, GRAVEN_CAMP_GROUPS[0], CAMP_INDEX, false);
        finish(&mut harness, GRAVEN_CAMP_GROUPS[0], CAMP_INDEX + 1, true);
        finish(&mut harness, GRAVEN_CAMP_GROUPS[1], CAMP_INDEX, true);

        assert_eq!(camp(&harness, 1), Some((1, false)));
        assert!(harness.unregistered_bundles().is_empty());
    }

    #[test]
    fn the_detail_lists_every_stage_with_its_state() {
        let mut harness = Harness::open(GRAVEN);
        exec(&mut harness, GravenExec::CampStage(1));
        exec(&mut harness, GravenExec::PhotoStage(1));

        let Some(Detail::GravenInnocenceInfo(info)) =
            detail(&harness.world, harness.player, ActivityId(GRAVEN))
        else {
            panic!("no graven innocence detail");
        };

        let camps = info.camp_info.unwrap().stage_info_list;
        let camps: Vec<_> = camps
            .iter()
            .map(|stage| {
                (
                    stage.stage_id,
                    stage.is_open,
                    stage.level_id,
                    stage.is_finished,
                )
            })
            .collect();
        assert_eq!(camps, [(1, true, 1, false), (2, false, 3, false)]);
        let races = info.race_info.unwrap().level_info_list;
        let races: Vec<_> = races
            .iter()
            .map(|level| (level.level_id, level.is_open, level.max_score))
            .collect();
        assert_eq!(races, [(1, false, 0)]);
        let photos = info.photo_info.unwrap().stage_info_list;
        let photos: Vec<_> = photos
            .iter()
            .map(|stage| (stage.stage_id, stage.is_open))
            .collect();
        assert_eq!(photos, [(1, true)]);
        let carves = info.carve_info.unwrap().stage_info_list;
        let carves: Vec<_> = carves
            .iter()
            .map(|stage| (stage.stage_id, stage.is_open))
            .collect();
        assert_eq!(carves, [(1, false)]);
        assert!(!info.is_content_closed);
    }

    #[test]
    fn a_photo_of_an_open_stage_is_kept_once_and_moves_its_watcher() {
        let mut harness = Harness::open(GRAVEN);
        exec(&mut harness, GravenExec::PhotoStage(1));
        harness.sent();

        let first = photo(&mut harness, 22);
        let again = photo(&mut harness, 22);
        let sent = harness.sent_of::<ActivityInfoNotify>().len();
        harness.relog();

        assert_eq!((first, again), (Ok(()), Err(Retcode::FAIL)));
        assert_eq!(sent, 1);
        assert_eq!(photo_objects(&harness), [(22, 122)]);
        assert_eq!(harness.watcher_cur(GRAVEN_PHOTO_WATCHER), 1);
    }

    #[test]
    fn a_stage_takes_photos_up_to_its_object_limit() {
        let mut harness = Harness::open(GRAVEN);
        exec(&mut harness, GravenExec::PhotoStage(1));

        let taken = [22, 24, 23].map(|object| photo(&mut harness, object));

        assert_eq!(taken, [Ok(()), Ok(()), Err(Retcode::FAIL)]);
        assert_eq!(photo_objects(&harness), [(22, 122), (24, 124)]);
        assert_eq!(harness.watcher_cur(GRAVEN_PHOTO_WATCHER), 1);
    }

    #[test]
    fn a_photo_of_an_unknown_object_or_an_unopened_stage_fails() {
        let mut harness = Harness::open(GRAVEN);

        let unopened = photo(&mut harness, 22);
        exec(&mut harness, GravenExec::PhotoStage(1));
        let unknown = photo(&mut harness, 99);

        assert_eq!(
            (unopened, unknown),
            (Err(Retcode::FAIL), Err(Retcode::FAIL))
        );
        assert!(photo_objects(&harness).is_empty());
    }

    #[test]
    fn a_photo_is_refused_outside_the_big_world_and_without_a_scene() {
        let mut harness = Harness::open(GRAVEN);
        exec(&mut harness, GravenExec::PhotoStage(1));
        let player = harness.player;

        let elsewhere = finish_photo(&mut harness.world, player, Some(SceneId(5)), 22, 0);
        let nowhere = finish_photo(&mut harness.world, player, None, 22, 0);

        assert_eq!(elsewhere, Err(Retcode::SCENE_GROUP_NOT_MATCH));
        assert_eq!(nowhere, Err(Retcode::AVATAR_NOT_ON_SCENE));
        assert!(photo_objects(&harness).is_empty());
    }

    #[test]
    fn a_photo_needs_the_opening_activity_with_its_content_open() {
        let mut closed = Harness::new();
        let mut harness = Harness::open(GRAVEN);
        exec(&mut harness, GravenExec::PhotoStage(1));
        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        let record = activities.records.get_mut(&ActivityId(GRAVEN)).unwrap();
        record.content_closed = true;

        let without = photo(&mut closed, 22);
        let content_closed = photo(&mut harness, 22);

        assert_eq!(without, Err(Retcode::ACTIVITY_CLOSE));
        assert_eq!(content_closed, Err(Retcode::ACTIVITY_CLOSE));
        assert!(photo_objects(&harness).is_empty());
    }

    #[test]
    fn the_detail_lists_each_photographed_object() {
        let mut harness = Harness::open(GRAVEN);
        exec(&mut harness, GravenExec::PhotoStage(1));
        photo(&mut harness, 23).unwrap();

        let Some(Detail::GravenInnocenceInfo(info)) =
            detail(&harness.world, harness.player, ActivityId(GRAVEN))
        else {
            panic!("no graven innocence detail");
        };

        let objects = info.photo_info.unwrap().object_info_list;
        let objects: Vec<_> = objects
            .iter()
            .map(|object| (object.object_id, object.param))
            .collect();
        assert_eq!(objects, [(23, 123)]);
    }

    #[test]
    fn an_opened_photo_stage_marks_its_first_held_bundle_and_hides_the_rest() {
        let mut harness = Harness::open(GRAVEN);
        let [first, second] = GRAVEN_PHOTO_BUNDLES;

        open_photos(&mut harness, &[(first, 0), (second, 0)]);

        assert_eq!(marks(&harness), [(second, false), (first, true)]);
        assert_eq!(activations(&harness), [(second, false), (first, true)]);
        assert!(refreshes(&harness).is_empty());
    }

    #[test]
    fn a_cleared_photo_bundle_is_hidden_and_the_next_one_marked() {
        let mut harness = Harness::open(GRAVEN);
        let [first, second] = GRAVEN_PHOTO_BUNDLES;

        open_photos(&mut harness, &[(first, 1), (second, 0)]);

        assert_eq!(marks(&harness), [(first, false), (second, true)]);
        assert_eq!(activations(&harness), [(first, false), (second, true)]);
    }

    #[test]
    fn with_every_photo_bundle_cleared_the_first_is_marked_and_its_groups_refreshed() {
        let mut harness = Harness::open(GRAVEN);
        let [first, second] = GRAVEN_PHOTO_BUNDLES;

        open_photos(&mut harness, &[(first, 1), (second, 1)]);

        let expected = [(first, false), (second, false), (first, true)];
        assert_eq!(marks(&harness), expected);
        assert_eq!(refreshes(&harness), [first]);
    }

    #[test]
    fn a_photo_bundle_whose_hint_group_is_not_found_is_left_alone() {
        let mut harness = Harness::open(GRAVEN);
        let [_, second] = GRAVEN_PHOTO_BUNDLES;

        open_photos(&mut harness, &[(second, 0)]);

        assert_eq!(marks(&harness), [(second, true)]);
    }

    #[test]
    fn a_fully_photographed_bundle_is_unregistered_and_the_next_marked() {
        let mut harness = Harness::open(GRAVEN);
        let [first, second] = GRAVEN_PHOTO_BUNDLES;
        open_photos(&mut harness, &[(first, 0), (second, 0)]);

        photo(&mut harness, 22).unwrap();

        assert_eq!(harness.unregistered_bundles(), [first]);
        let expected = [(second, false), (first, true), (second, true)];
        assert_eq!(marks(&harness), expected);
    }

    #[test]
    fn a_photo_stage_at_its_limit_unregisters_every_bundle() {
        let mut harness = Harness::open(GRAVEN);
        let [first, second] = GRAVEN_PHOTO_BUNDLES;
        open_photos(&mut harness, &[(first, 0), (second, 0)]);
        photo(&mut harness, 22).unwrap();
        let marked = marks(&harness);

        photo(&mut harness, 23).unwrap();

        assert_eq!(harness.unregistered_bundles(), [first, second]);
        assert_eq!(marks(&harness), marked);
        assert!(refreshes(&harness).is_empty());
    }

    #[test]
    fn a_bundle_the_script_invalidates_counts_as_cleared() {
        let mut harness = Harness::open(GRAVEN);
        let [first, second] = GRAVEN_PHOTO_BUNDLES;
        open_photos(&mut harness, &[(first, 0), (second, 0)]);
        let player = harness.player;

        invalid_photo_bundle(&mut harness.world, player, first);
        harness.settle();

        let expected = [
            (second, false),
            (first, true),
            (first, false),
            (second, true),
        ];
        assert_eq!(marks(&harness), expected);
    }
}
