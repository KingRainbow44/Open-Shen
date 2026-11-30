//! Official `GravenInnocenceActivity`: its stage execs, the camp challenges and the detail.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    GravenInnocenceCampInfo, GravenInnocenceCampStageInfo, GravenInnocenceCarveInfo,
    GravenInnocenceCarveStageInfo, GravenInnocenceDetailInfo, GravenInnocencePhotoInfo,
    GravenInnocencePhotoStageInfo, GravenInnocenceRaceInfo, GravenInnocenceRaceLevelInfo,
};
use open_shen_resources::{
    GravenInnocenceCampStageRow, NewActivityType, ResourcePack, WatcherTriggerType,
};
use open_shen_types::GroupId;
use tracing::debug;

use crate::dungeon_context::opening_of_type;
use crate::group_bundle;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{GravenCampStageBin, GravenInnocenceDetailBin};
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

/// Official `toClient`; the photo objects, carve edits and coins are not built.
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
        GRAVEN, GRAVEN_CAMP_BUNDLES, GRAVEN_CAMP_GROUPS, GRAVEN_CAMP_WATCHERS, GRAVEN_RACE_BUNDLE,
        Harness,
    };

    const CAMP_INDEX: u32 = 99;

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
}
