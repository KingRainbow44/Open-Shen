//! Official `IrodoriMasterGallery`: an Irodori master level's duel, timed from its cutscene's end.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{SceneGalleryInfo, SceneGalleryIrodoriMasterInfo, scene_gallery_info};
use open_shen_types::{Retcode, Uid};

use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::{Gallery, SettleDetail, StopReason, mark_info, scene_ms, stop};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::SwordWay,
    init,
    can_start: None,
    on_start: None,
    on_stop: None,
    on_player_enter: Some(on_player_enter),
    fill_info: Some(fill_info),
    settle_detail: Some(settle_detail),
    update_score: Some(update_score),
    on_avatar_died: Some(on_avatar_died),
};

/// On the gallery entity from `init`; the seam fills the level with `init_detail`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct IrodoriMaster {
    pub level_id: u32,
    pub difficulty: u32,
    pub is_cg_viewed: bool,
    /// Official `start_time_`: the scene clock when the cutscene ended.
    cg_end_ms: Option<u64>,
    is_finish: bool,
    is_timeout: bool,
    finish_time_s: u32,
}

/// Official `getSettleReason`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MasterSettleReason {
    Finish = 1,
    Fail = 2,
    AvatarDie = 3,
    Timeout = 4,
}

impl MasterSettleReason {
    /// Official reports an unfinished try for every reason but `Fail`.
    pub const fn is_attempt(self) -> bool {
        !matches!(self, Self::Fail)
    }
}

/// Official `toSettleInfo` and the reason `onStop` hands the activity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MasterSettle {
    pub level_id: u32,
    pub difficulty: u32,
    pub is_finish: bool,
    pub finish_time_s: u32,
    pub reason: MasterSettleReason,
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    world.entity_mut(gallery).insert(IrodoriMaster::default());
    Ok(())
}

/// Official `initDetailInfo`.
pub fn init_detail(
    world: &mut World,
    gallery: Entity,
    level_id: u32,
    difficulty: u32,
    is_cg_viewed: bool,
) {
    let Some(mut master) = world.get_mut::<IrodoriMaster>(gallery) else {
        return;
    };
    master.level_id = level_id;
    master.difficulty = difficulty;
    master.is_cg_viewed = is_cg_viewed;

    mark_info(world, gallery);
}

/// Official `onCgEnd`'s clock: true the first time, when the seam raises the ready event.
pub fn cg_end(world: &mut World, gallery: Entity) -> bool {
    let Some(scene) = world.get::<Gallery>(gallery).map(|held| held.scene) else {
        return false;
    };
    let now_ms = scene_ms(world, scene);
    let Some(mut master) = world.get_mut::<IrodoriMaster>(gallery) else {
        return false;
    };
    if master.cg_end_ms.is_some() {
        return false;
    }

    master.cg_end_ms = Some(now_ms);
    true
}

/// Official `updatePlayerScore`: each flag read in turn (a missing one -1), the time, the stop.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let scene = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?.scene;
    let end_ms = scene_ms(world, scene);
    let mut master = world
        .get_mut::<IrodoriMaster>(gallery)
        .ok_or(Retcode::FAIL)?;
    master.is_finish = update.flag("is_finish").ok_or(Retcode::FAIL)?;
    master.is_timeout = update.flag("timeout").ok_or(Retcode::FAIL)?;
    let start_ms = master.cg_end_ms.unwrap_or(0);
    master.finish_time_s = whole_secs_between(start_ms, end_ms);

    stop(world, gallery, StopReason::Finished, false);
    Ok(())
}

/// Rounded up, 0 when the clock has not moved past `start_ms`.
fn whole_secs_between(start_ms: u64, end_ms: u64) -> u32 {
    let elapsed = end_ms.saturating_sub(start_ms);
    u32::try_from(elapsed.div_ceil(1000)).unwrap_or(u32::MAX)
}

/// Official `onPlayerEnter`'s last branch; the owner's own arrival is the game seam's.
fn on_player_enter(world: &mut World, gallery: Entity, uid: Uid) {
    let owner = world.get::<Gallery>(gallery).map(|held| held.owner);
    if owner != Some(uid) {
        stop(world, gallery, StopReason::OtherPlayerEnter, true);
    }
}

fn on_avatar_died(world: &mut World, gallery: Entity, _: Uid) {
    stop(world, gallery, StopReason::AvatarDie, false);
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(master) = world.get::<IrodoriMaster>(gallery) else {
        return;
    };
    let master_info = SceneGalleryIrodoriMasterInfo {
        difficulty: master.difficulty,
        level_id: master.level_id,
        is_cg_viewed: master.is_cg_viewed,
        ..SceneGalleryIrodoriMasterInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::IrodoriMasterInfo(master_info));
}

/// Official `getSettleReason` with `toSettleInfo`'s level, difficulty, finish and time.
fn settle_detail(world: &World, gallery: Entity, reason: StopReason) -> SettleDetail {
    let Some(master) = world.get::<IrodoriMaster>(gallery) else {
        return SettleDetail::None;
    };
    let settle_reason = match reason {
        StopReason::Finished if master.is_finish => MasterSettleReason::Finish,
        StopReason::Finished if master.is_timeout => MasterSettleReason::Timeout,
        StopReason::AvatarDie => MasterSettleReason::AvatarDie,
        _ => MasterSettleReason::Fail,
    };

    SettleDetail::IrodoriMaster(MasterSettle {
        level_id: master.level_id,
        difficulty: master.difficulty,
        is_finish: master.is_finish,
        finish_time_s: master.finish_time_s,
        reason: settle_reason,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::game::SceneGalleryInfoNotify;

    use super::*;
    use crate::GallerySettled;
    use crate::gallery::{find, start, update_player_score};
    use crate::testing::*;

    fn started() -> (Harness, Entity) {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, MASTER).unwrap();
        init_detail(&mut harness.world, gallery, 1, 2, true);
        harness.settle();
        harness.drain();
        (harness, gallery)
    }

    fn flags(is_finish: Option<bool>, timeout: Option<bool>) -> ScoreUpdate {
        let mut update = ScoreUpdate {
            uid: Some(OWNER),
            ..ScoreUpdate::default()
        };
        if let Some(is_finish) = is_finish {
            update.flags.insert("is_finish".to_owned(), is_finish);
        }
        if let Some(timeout) = timeout {
            update.flags.insert("timeout".to_owned(), timeout);
        }
        update
    }

    fn settled(harness: &Harness) -> (StopReason, SettleDetail) {
        let settled = harness.events::<GallerySettled>();
        let [one] = settled.as_slice() else {
            panic!("one settle expected, got {settled:?}");
        };
        (one.result.reason, one.result.detail.clone())
    }

    fn master_settle(harness: &Harness) -> MasterSettle {
        match settled(harness).1 {
            SettleDetail::IrodoriMaster(settle) => settle,
            other => panic!("not a master settle: {other:?}"),
        }
    }

    #[test]
    fn a_score_update_needs_both_flags_and_stops_finished() {
        let (mut harness, gallery) = started();

        let half = update_player_score(&mut harness.world, gallery, &flags(Some(true), None));
        let other = update_player_score(&mut harness.world, gallery, &flags(None, Some(false)));
        harness.settle();
        let running = find(&harness.world, harness.scene(), MASTER).is_some();
        let both = flags(Some(true), Some(false));
        update_player_score(&mut harness.world, gallery, &both).unwrap();
        harness.settle();

        assert_eq!((half, other), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
        assert!(running);
        let settle = master_settle(&harness);
        assert_eq!(settled(&harness).0, StopReason::Finished);
        assert_eq!((settle.level_id, settle.difficulty), (1, 2));
        assert!(settle.is_finish);
        assert_eq!(settle.reason, MasterSettleReason::Finish);
    }

    #[test]
    fn the_finish_time_counts_whole_seconds_from_the_cutscene_end() {
        let (mut harness, gallery) = started();
        harness.advance(Duration::from_secs(5));
        assert!(cg_end(&mut harness.world, gallery));

        harness.advance(Duration::from_millis(61_200));
        let both = flags(Some(true), Some(false));
        update_player_score(&mut harness.world, gallery, &both).unwrap();
        harness.settle();

        assert_eq!(master_settle(&harness).finish_time_s, 62);
    }

    #[test]
    fn the_cutscene_ends_once() {
        let (mut harness, gallery) = started();

        let first = cg_end(&mut harness.world, gallery);
        let again = cg_end(&mut harness.world, gallery);

        assert_eq!((first, again), (true, false));
    }

    fn settled_after(stop_with: impl FnOnce(&mut Harness, Entity)) -> MasterSettleReason {
        let (mut harness, gallery) = started();
        stop_with(&mut harness, gallery);
        harness.settle();
        master_settle(&harness).reason
    }

    fn scored(harness: &mut Harness, gallery: Entity, is_finish: bool, timeout: bool) {
        let update = flags(Some(is_finish), Some(timeout));
        update_player_score(&mut harness.world, gallery, &update).unwrap();
    }

    #[test]
    fn each_stop_reason_settles_as_official() {
        let timeout = settled_after(|harness, gallery| scored(harness, gallery, false, true));
        let failed = settled_after(|harness, gallery| scored(harness, gallery, false, false));
        let died = settled_after(|harness, _| harness.wipe_team(OWNER));
        let left = settled_after(|harness, gallery| {
            stop(
                &mut harness.world,
                gallery,
                StopReason::OwnerLeaveScene,
                true,
            );
        });

        assert_eq!(timeout, MasterSettleReason::Timeout);
        assert_eq!(failed, MasterSettleReason::Fail);
        assert_eq!(died, MasterSettleReason::AvatarDie);
        assert_eq!(left, MasterSettleReason::Fail);
        assert!(!MasterSettleReason::Fail.is_attempt());
        assert!(MasterSettleReason::Timeout.is_attempt());
    }

    #[test]
    fn another_player_entering_stops_it_and_the_owner_does_not() {
        let (mut harness, gallery) = started();

        harness.transfer(OWNER, BIG_WORLD);
        let running = find(&harness.world, harness.scene(), MASTER) == Some(gallery);
        harness.add_guest();
        harness.settle();

        assert!(running);
        assert_eq!(settled(&harness).0, StopReason::OtherPlayerEnter);
    }

    #[test]
    fn the_info_carries_the_level_difficulty_and_cutscene_flag() {
        let (mut harness, gallery) = started();

        crate::gallery::mark_info(&mut harness.world, gallery);
        harness.settle();

        let infos = harness.sent::<SceneGalleryInfoNotify>();
        let info = infos.last().unwrap().1.gallery_info.clone().unwrap();
        let Some(scene_gallery_info::Info::IrodoriMasterInfo(master)) = info.info else {
            panic!("{info:?}");
        };
        assert_eq!(
            (master.level_id, master.difficulty, master.is_cg_viewed),
            (1, 2, true)
        );
    }
}
