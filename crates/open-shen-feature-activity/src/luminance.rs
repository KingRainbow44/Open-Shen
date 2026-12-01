//! Official `LuminanceStoneChallengeActivity`'s stage track, moved on by each stage's bundle.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::LuminanceStoneChallengeActivityDetailInfo;
use open_shen_proto::game::activity_info::Detail;
use open_shen_resources::{
    ActivityCondItem, NewActivityCondType, NewActivityType, TypeName, WatcherTriggerType,
};
use tracing::debug;

use crate::cond::{Notify, update_record_conds};
use crate::dungeon_context::opening_of_type;
use crate::group_bundle;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::LuminanceDetailBin;
use crate::record::{Activities, read_detail, write_detail};
use crate::vintage::day_index;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,
    on_settle: close_content,
    on_login,
    on_daily_refresh,
    cond,
    detail,
    ..ActivityKind::base(NewActivityType::LuminanceStoneChallenge)
};

/// A luminance stone gallery's settle, as official's settle event and the player's world give it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinalGallerySettle {
    pub gallery_id: u32,
    pub final_score: u32,
    /// Official `GALLERY_STOP_CLIENT_INTERRUPT`.
    pub interrupted: bool,
    /// Official `isInMyPlayerWorld`.
    pub in_own_world: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum StageRefusal {
    /// Settled, outside its window, or its content closed.
    Closed,
    /// `stage` is the bundle's stage, `None` when no stage names the bundle.
    NotCurrent { current: u32, stage: Option<u32> },
}

/// Official `findOpenningActivity<LuminanceStoneChallengeActivity>`.
pub fn opening_luminance(world: &World, player: Entity) -> Option<ActivityId> {
    let opening = opening_of_type(world, player, NewActivityType::LuminanceStoneChallenge);
    opening.map(|(activity, _)| activity)
}

/// Official `finishStage`, the bundle already found from the group.
pub fn finish_stage(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    bundle_id: u32,
) -> Result<(), StageRefusal> {
    let now = world.resource::<WallClock>().now();
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let mut detail = read_detail::<LuminanceDetailBin>(world, player, activity)
        .filter(|detail| {
            record.is_some_and(|record| record.is_opening(now)) && !detail.is_content_closed
        })
        .ok_or(StageRefusal::Closed)?;
    let data = world.resource::<GameData>().0.clone();
    let stages = &data.activity().luminance_stages;
    let stage = stages.iter().find(|row| row.bundle_id == bundle_id);
    let stage = stage.map(|row| row.stage_id);
    let current = detail.current_stage_id;
    if stage != Some(current) {
        return Err(StageRefusal::NotCurrent { current, stage });
    }

    // Official reads the final stage from the overall row's scrambled 7.2 field; equal on 7.2.
    let last = stages
        .iter()
        .map(|row| row.stage_id)
        .max()
        .unwrap_or(current);
    let next = stages
        .iter()
        .map(|row| row.stage_id)
        .find(|&id| id > current);
    let changed = if current >= last {
        !std::mem::replace(&mut detail.is_final_gallery_complete, true)
    } else if let Some(next) = next {
        detail.current_stage_id = next;
        true
    } else {
        false
    };
    if !changed {
        debug!("luminance {activity:?}: stage {current} finished again, nothing moves");
        return Ok(());
    }
    write_detail(world, player, activity, &detail);
    update_record_conds(world, player, activity, Notify::Send);
    send_info(world, player, activity);
    register_stage_bundle(world, player, activity);

    Ok(())
}

/// Official `onLuminanceStoneChallengeGallerySettleEvent`: a valid final settle keeps the best.
pub fn final_gallery_settled(world: &mut World, player: Entity, settle: &FinalGallerySettle) {
    let Some(activity) = opening_luminance(world, player) else {
        return;
    };
    let Some(mut detail) = read_detail::<LuminanceDetailBin>(world, player, activity) else {
        return;
    };
    if !is_final_settle_valid(world, activity, &detail, settle) {
        debug!("luminance {activity:?}: settle {settle:?} is not the final gallery's");
        return;
    }

    if settle.final_score > detail.best_score {
        detail.best_score = settle.final_score;
        write_detail(world, player, activity, &detail);
        let kind = WatcherTriggerType::LuminanceStoneChallengeScoreReach;
        watcher::report_with(world, player, kind, &detail.best_score, score_step);
    }
    send_info(world, player, activity);
}

/// Official `isFinalGalleryStartOrSettleValid`, the final stage being the highest stage id.
fn is_final_settle_valid(
    world: &World,
    activity: ActivityId,
    detail: &LuminanceDetailBin,
    settle: &FinalGallerySettle,
) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let mut overalls = tables.luminance_overalls.iter();
    let Some(overall) = overalls.find(|row| row.activity_id == activity.0) else {
        return false;
    };
    let last = tables.luminance_stages.iter().map(|row| row.stage_id).max();
    let at_final = !detail.is_content_closed && last == Some(detail.current_stage_id);
    let early_quit = settle.interrupted && !detail.is_final_gallery_complete;

    at_final && overall.final_gallery_id == settle.gallery_id && settle.in_own_world && !early_quit
}

/// Official `LuminanceStoneChallengeReachScoreWatcher`: the new best against `param[0]`.
fn score_step(config: &WatcherConfig, best_score: &u32) -> Option<Step> {
    (*best_score >= config.param(0)?).then_some(Step::Add(1))
}

/// Official `onPreStart`.
fn on_start(world: &mut World, player: Entity, activity: ActivityId) {
    let detail = LuminanceDetailBin {
        current_stage_id: lowest_stage(world),
        ..LuminanceDetailBin::default()
    };
    write_detail(world, player, activity, &detail);
    register_stage_bundle(world, player, activity);
}

/// A record opened before this kind existed, or with an unreadable detail, is at stage 0.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<LuminanceDetailBin>(world, player, activity) else {
        return;
    };
    if detail.current_stage_id == 0 && !detail.is_content_closed {
        detail.current_stage_id = lowest_stage(world);
        write_detail(world, player, activity, &detail);
    }

    register_stage_bundle(world, player, activity);
}

/// Official registers each stage's bundle by server-only execs (079); here from its `dayIndex`.
fn register_stage_bundle(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(detail) = read_detail::<LuminanceDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let stages = &data.activity().luminance_stages;
    let Some(stage) = stages.get(detail.current_stage_id) else {
        return;
    };
    if detail.is_content_closed || day_index(world, player, activity) < stage.day_index {
        return;
    }

    group_bundle::register(world, player, activity, stage.bundle_id);
}

fn on_daily_refresh(world: &mut World, player: Entity, activity: ActivityId) {
    on_login(world, player, activity);
    send_info(world, player, activity);
}

/// Official `getInitialStageConfig`, 1 without rows.
fn lowest_stage(world: &World) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let first = data.activity().luminance_stages.iter().next();
    first.map_or(1, |row| row.stage_id)
}

fn close_content(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<LuminanceDetailBin>(world, player, activity) else {
        return;
    };
    detail.is_content_closed = true;
    write_detail(world, player, activity, &detail);
}

fn cond(
    world: &World,
    player: Entity,
    activity: ActivityId,
    item: &ActivityCondItem,
) -> Option<bool> {
    use NewActivityCondType as Cond;

    let TypeName::Known(cond_type) = item.cond_type else {
        return None;
    };
    let detail = read_detail::<LuminanceDetailBin>(world, player, activity)?;
    let current = i64::from(detail.current_stage_id);
    let held = match cond_type {
        Cond::CurrentLuminanceStoneChallengeStage => item.param(0) == Some(current),
        Cond::LuminanceStoneChallengeStageGreatEqual => {
            item.param(0).is_some_and(|stage| current >= stage)
        }
        Cond::LuminanceStoneChallengeFinalGalleryComplete => detail.is_final_gallery_complete,
        _ => return None,
    };

    Some(held)
}

fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let detail = read_detail::<LuminanceDetailBin>(world, player, activity)?;

    Some(Detail::LuminanceStoneChallengeInfo(
        LuminanceStoneChallengeActivityDetailInfo {
            current_stage_id: detail.current_stage_id,
            is_final_gallery_complete: detail.is_final_gallery_complete,
            is_content_closed: detail.is_content_closed,
            best_score: detail.best_score,
            ..LuminanceStoneChallengeActivityDetailInfo::default()
        },
    ))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::group_bundle::{BundleTold, RegisterGroupBundle};
    use crate::info::activity_info;
    use crate::proto::LuminanceDetailBin;
    use crate::record::{CondState, read_detail};
    use crate::testing::*;

    fn state(harness: &Harness) -> LuminanceDetailBin {
        read_detail(&harness.world, harness.player, ActivityId(LUMINANCE)).unwrap()
    }

    fn finish(harness: &mut Harness, bundle_id: u32) -> Result<(), StageRefusal> {
        let player = harness.player;
        let finished = finish_stage(&mut harness.world, player, ActivityId(LUMINANCE), bundle_id);
        harness.settle();
        finished
    }

    fn met(harness: &Harness) -> Vec<u32> {
        harness.record(LUMINANCE).conds_in(CondState::Met)
    }

    #[test]
    fn a_started_record_is_at_the_lowest_stage() {
        let harness = Harness::open(LUMINANCE);

        assert_eq!(state(&harness).current_stage_id, 1);
        let opening = opening_luminance(&harness.world, harness.player);
        assert_eq!(opening, Some(ActivityId(LUMINANCE)));
        let banner = Harness::open(BANNER);
        assert_eq!(opening_luminance(&banner.world, banner.player), None);
    }

    #[test]
    fn finishing_the_current_stages_bundle_moves_to_the_next_stage() {
        let mut harness = Harness::open(LUMINANCE);

        assert_eq!(finish(&mut harness, STAGE_BUNDLES[0]), Ok(()));

        assert_eq!(state(&harness).current_stage_id, 2);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let detail = infos.iter().find_map(|notify| {
            match notify.activity_info.as_ref()?.detail.as_ref()? {
                Detail::LuminanceStoneChallengeInfo(detail) => Some(detail.current_stage_id),
                _ => None,
            }
        });
        assert_eq!(detail, Some(2));
    }

    #[test]
    fn a_bundle_of_another_stage_or_no_stage_is_refused() {
        let mut harness = Harness::open(LUMINANCE);

        assert_eq!(
            finish(&mut harness, STAGE_BUNDLES[1]),
            Err(StageRefusal::NotCurrent {
                current: 1,
                stage: Some(2)
            })
        );
        assert_eq!(
            finish(&mut harness, 7),
            Err(StageRefusal::NotCurrent {
                current: 1,
                stage: None
            })
        );
        assert_eq!(state(&harness).current_stage_id, 1);
    }

    #[test]
    fn the_final_stage_completes_the_final_gallery_once() {
        let mut harness = Harness::open(LUMINANCE);
        finish(&mut harness, STAGE_BUNDLES[0]).unwrap();
        finish(&mut harness, STAGE_BUNDLES[1]).unwrap();
        assert_eq!(state(&harness).current_stage_id, 3);
        harness.sent();

        assert_eq!(finish(&mut harness, STAGE_BUNDLES[2]), Ok(()));
        assert_eq!(state(&harness).current_stage_id, 3);
        assert!(state(&harness).is_final_gallery_complete);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);

        assert_eq!(finish(&mut harness, STAGE_BUNDLES[2]), Ok(()));
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
    }

    #[test]
    fn a_settled_record_refuses_the_finish() {
        let mut harness = Harness::open(LUMINANCE);
        harness.apply_next(Vec::new());

        assert!(state(&harness).is_content_closed);
        assert_eq!(
            finish(&mut harness, STAGE_BUNDLES[0]),
            Err(StageRefusal::Closed)
        );
    }

    #[test]
    fn a_record_without_a_stage_gets_the_lowest_at_login() {
        let mut harness = Harness::open(LUMINANCE);
        let player = harness.player;
        let fresh = LuminanceDetailBin::default();
        write_detail(&mut harness.world, player, ActivityId(LUMINANCE), &fresh);

        harness.relog();

        assert_eq!(state(&harness).current_stage_id, 1);
        assert_eq!(finish(&mut harness, STAGE_BUNDLES[0]), Ok(()));
    }

    #[test]
    fn a_record_without_a_stage_gets_the_lowest_at_the_daily_refresh() {
        let mut harness = Harness::open(LUMINANCE);
        let player = harness.player;
        let fresh = LuminanceDetailBin::default();
        write_detail(&mut harness.world, player, ActivityId(LUMINANCE), &fresh);

        harness.advance_to(UnixMillis(NOW.0 + DAY_MS));

        assert_eq!(state(&harness).current_stage_id, 1);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let sent = infos.iter().find_map(|notify| {
            match notify.activity_info.as_ref()?.detail.as_ref()? {
                Detail::LuminanceStoneChallengeInfo(detail) => Some(detail.current_stage_id),
                _ => None,
            }
        });
        assert_eq!(sent, Some(1));
    }

    #[test]
    fn the_current_stage_registers_its_bundle_from_its_day() {
        let mut harness = Harness::open(LUMINANCE);
        assert_eq!(harness.registered_bundles(), [STAGE_BUNDLES[0]]);

        finish(&mut harness, STAGE_BUNDLES[0]).unwrap();
        assert_eq!(harness.registered_bundles(), [STAGE_BUNDLES[0]]);

        harness.advance_to(UnixMillis(NOW.0 + DAY_MS));
        assert_eq!(harness.registered_bundles(), STAGE_BUNDLES[..2]);
        let registered = RegisterGroupBundle {
            uid: UID,
            bundle_id: STAGE_BUNDLES[1],
            activity_id: LUMINANCE,
            told: BundleTold::Nobody,
        };
        assert_eq!(harness.caught().bundles[1], registered);
    }

    #[test]
    fn the_stage_conds_read_the_current_stage() {
        let mut harness = Harness::open(LUMINANCE);
        assert!(met(&harness).is_empty());

        finish(&mut harness, STAGE_BUNDLES[0]).unwrap();
        assert_eq!(met(&harness), [COND_STAGE_TWO, COND_STAGE_TWO_UP]);

        finish(&mut harness, STAGE_BUNDLES[1]).unwrap();
        finish(&mut harness, STAGE_BUNDLES[2]).unwrap();
        assert_eq!(met(&harness), [COND_STAGE_TWO_UP, COND_FINAL_GALLERY]);
        let info = activity_info(&harness.world, harness.player, ActivityId(LUMINANCE));
        let Some(Detail::LuminanceStoneChallengeInfo(detail)) = info.unwrap().detail else {
            panic!("no luminance detail");
        };
        assert_eq!(
            (detail.current_stage_id, detail.is_final_gallery_complete),
            (3, true)
        );
    }

    fn at_final_stage(harness: &mut Harness) {
        let [first, second, _] = STAGE_BUNDLES;
        finish(harness, first).unwrap();
        finish(harness, second).unwrap();
        harness.sent();
    }

    fn final_settle(final_score: u32) -> FinalGallerySettle {
        FinalGallerySettle {
            gallery_id: LUMINANCE_FINAL_GALLERY,
            final_score,
            interrupted: false,
            in_own_world: true,
        }
    }

    fn settle_gallery(harness: &mut Harness, settle: FinalGallerySettle) -> usize {
        let player = harness.player;
        final_gallery_settled(&mut harness.world, player, &settle);
        harness.settle();
        harness.sent_of::<ActivityInfoNotify>().len()
    }

    #[test]
    fn the_final_gallery_keeps_the_best_score_and_resends_the_record() {
        let mut harness = Harness::open(LUMINANCE);
        at_final_stage(&mut harness);

        assert_eq!(settle_gallery(&mut harness, final_settle(2500)), 1);
        assert_eq!(settle_gallery(&mut harness, final_settle(1800)), 1);
        harness.relog();

        assert_eq!(state(&harness).best_score, 2500);
        let info = activity_info(&harness.world, harness.player, ActivityId(LUMINANCE)).unwrap();
        let Some(Detail::LuminanceStoneChallengeInfo(detail)) = info.detail else {
            panic!("no luminance detail");
        };
        assert_eq!(detail.best_score, 2500);
    }

    #[test]
    fn a_score_counts_only_from_the_final_gallery_of_the_final_stage_at_home() {
        let mut harness = Harness::open(LUMINANCE);
        let early = settle_gallery(&mut harness, final_settle(900));
        at_final_stage(&mut harness);

        let other_gallery = FinalGallerySettle {
            gallery_id: 19_002,
            ..final_settle(1000)
        };
        let away = FinalGallerySettle {
            in_own_world: false,
            ..final_settle(1100)
        };
        let quit = FinalGallerySettle {
            interrupted: true,
            ..final_settle(1200)
        };
        let refused =
            [other_gallery, away, quit].map(|settle| settle_gallery(&mut harness, settle));

        assert_eq!((early, refused), (0, [0, 0, 0]));
        assert_eq!(state(&harness).best_score, 0);
    }

    #[test]
    fn a_quit_counts_once_the_final_gallery_is_complete() {
        let mut harness = Harness::open(LUMINANCE);
        at_final_stage(&mut harness);
        finish(&mut harness, STAGE_BUNDLES[2]).unwrap();
        let quit = FinalGallerySettle {
            interrupted: true,
            ..final_settle(1300)
        };

        settle_gallery(&mut harness, quit);

        assert_eq!(state(&harness).best_score, 1300);
    }

    #[test]
    fn the_score_watcher_counts_a_best_at_or_over_its_target() {
        let mut params: [Box<str>; 5] = Default::default();
        params[0] = "3000".into();
        let config = WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::LuminanceStoneChallengeScoreReach),
            params,
            progress: 1,
        };

        let steps = [2999, 3000, 4100].map(|best| score_step(&config, &best));

        assert_eq!(steps, [None, Some(Step::Add(1)), Some(Step::Add(1))]);
    }
}
