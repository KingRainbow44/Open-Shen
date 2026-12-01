//! Official `IrodoriActivity`'s master galleries: the start checks, the cutscene flag, the settle.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_resources::{NewActivityType, WatcherTriggerType};
use open_shen_types::{GroupId, PointId, Retcode, SceneId};
use tracing::debug;

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::irodori::MASTER_DIFFICULTIES;
use crate::proto::{IrodoriDetailBin, IrodoriMasterDetailBin};
use crate::record::{read_detail, write_detail};
use crate::vintage::insert_sorted;

/// Official `master_gallery_id_` and `master_level_id_`; never saved.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurrentMasterGallery {
    pub gallery_id: u32,
    pub level_id: u32,
}

/// What the seam needs to start a level's gallery, read off its row and the record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MasterStart {
    pub gallery_id: u32,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub point_id: PointId,
    pub trial_avatar_list: Vec<u32>,
    pub is_cg_viewed: bool,
}

/// Official `IrodoriMasterGallery::onStop`'s result, for the activity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MasterSettled {
    pub gallery_id: u32,
    pub level_id: u32,
    pub difficulty: u32,
    pub is_finish: bool,
    pub finish_time_s: u32,
    /// Official `getSettleReason` 1, 3 or 4: a finish, a death or a timeout, not an interrupt.
    pub is_attempt: bool,
}

/// Official `IrodoriMasterLevelEvent`.
struct MasterLevelEvent {
    level_id: u32,
    difficulty: u32,
    is_finish: bool,
    finish_time_s: u32,
}

/// Official `startIrodoriMasterGallery`'s checks up to the scene, which the seam makes.
pub fn start_master(
    world: &World,
    player: Entity,
    level_id: u32,
    difficulty: u32,
) -> Result<MasterStart, Retcode> {
    let activity = opening_irodori(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().irodori_master_levels.get(level_id);
    let row = row.ok_or(Retcode::FAIL)?;
    if !MASTER_DIFFICULTIES.contains(&difficulty) {
        return Err(Retcode::FAIL);
    }

    let detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    if held(&detail, level_id, difficulty).is_none() || !can_start(&detail, level_id, difficulty) {
        return Err(Retcode::FAIL);
    }
    if world.get::<CurrentMasterGallery>(player).is_some() {
        return Err(Retcode::FAIL);
    }

    Ok(MasterStart {
        gallery_id: row.gallery_id,
        scene_id: row.scene_id,
        group_id: row.group_id,
        point_id: row.point_id,
        trial_avatar_list: row.trial_avatar_list.clone(),
        is_cg_viewed: detail.cg_viewed_levels.contains(&level_id),
    })
}

/// Official `isIrodoriMasterDetailLevelCanStart`: 1 and 2 always, a later one past its previous.
fn can_start(detail: &IrodoriDetailBin, level_id: u32, difficulty: u32) -> bool {
    if difficulty == 1 || difficulty == 2 {
        return true;
    }
    let Some(index) = MASTER_DIFFICULTIES
        .iter()
        .position(|&each| each == difficulty)
    else {
        return false;
    };
    let Some(previous) = index.checked_sub(1).map(|index| MASTER_DIFFICULTIES[index]) else {
        return true;
    };

    held(detail, level_id, previous).is_some_and(|held| held.is_finish)
}

fn held(
    detail: &IrodoriDetailBin,
    level_id: u32,
    difficulty: u32,
) -> Option<&IrodoriMasterDetailBin> {
    let mut details = detail.master_details.iter();
    details.find(|held| held.level_id == level_id && held.difficulty == difficulty)
}

fn held_mut(
    detail: &mut IrodoriDetailBin,
    level_id: u32,
    difficulty: u32,
) -> Option<&mut IrodoriMasterDetailBin> {
    let mut details = detail.master_details.iter_mut();
    details.find(|held| held.level_id == level_id && held.difficulty == difficulty)
}

/// After the gallery started: it is the running one, the difficulty is tried, the info goes out.
pub fn master_gallery_started(
    world: &mut World,
    player: Entity,
    level_id: u32,
    difficulty: u32,
    gallery_id: u32,
) {
    let Ok(activity) = opening_irodori(world, player) else {
        return;
    };
    let running = CurrentMasterGallery {
        gallery_id,
        level_id,
    };
    world.entity_mut(player).insert(running);

    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    if let Some(held) = held_mut(&mut detail, level_id, difficulty) {
        held.is_have_try = true;
    }
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official `isCurrentIrodoriMasterGallery`, behind its handler's open Irodori check.
pub fn is_current_master(world: &World, player: Entity, gallery_id: u32, level_id: u32) -> bool {
    let running = CurrentMasterGallery {
        gallery_id,
        level_id,
    };
    let current = world.get::<CurrentMasterGallery>(player);

    opening_irodori(world, player).is_ok() && current == Some(&running)
}

/// Official `onIrodoriMasterGalleryCgEnd`'s flag; no info goes out, as official.
pub fn mark_master_cg_viewed(world: &mut World, player: Entity, level_id: u32) {
    let Ok(activity) = opening_irodori(world, player) else {
        return;
    };
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    let open = detail
        .master_details
        .iter()
        .any(|held| held.level_id == level_id);
    if !open || detail.cg_viewed_levels.contains(&level_id) {
        return;
    }

    insert_sorted(&mut detail.cg_viewed_levels, level_id);
    write_detail(world, player, activity, &detail);
}

/// Official `onStop`'s activity half: the finish recorded, the running gallery cleared, watchers.
pub fn master_settled(world: &mut World, player: Entity, settled: &MasterSettled) {
    let Ok(activity) = opening_irodori(world, player) else {
        return debug!(
            "Irodori master level {} settled with no Irodori open",
            settled.level_id
        );
    };
    if settled.is_finish {
        record_finish(world, player, activity, settled);
    }

    let running = CurrentMasterGallery {
        gallery_id: settled.gallery_id,
        level_id: settled.level_id,
    };
    if world.get::<CurrentMasterGallery>(player) == Some(&running) {
        world.entity_mut(player).remove::<CurrentMasterGallery>();
    }

    if settled.is_attempt {
        let tried = MasterLevelEvent {
            level_id: settled.level_id,
            difficulty: settled.difficulty,
            is_finish: false,
            finish_time_s: 0,
        };
        report(world, player, &tried);
    }
}

/// Official `recordIrodoriMasterFinishData`: the first finish, then the least time.
fn record_finish(world: &mut World, player: Entity, activity: ActivityId, settled: &MasterSettled) {
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    let Some(held) = held_mut(&mut detail, settled.level_id, settled.difficulty) else {
        return;
    };
    held.min_finish_time = if held.is_finish {
        held.min_finish_time.min(settled.finish_time_s)
    } else {
        settled.finish_time_s
    };
    held.is_finish = true;
    write_detail(world, player, activity, &detail);

    let finished = MasterLevelEvent {
        level_id: settled.level_id,
        difficulty: settled.difficulty,
        is_finish: true,
        finish_time_s: settled.finish_time_s,
    };
    report(world, player, &finished);
    send_info(world, player, activity);
}

fn report(world: &mut World, player: Entity, event: &MasterLevelEvent) {
    let kind = WatcherTriggerType::IrodoriFinishMasterStage;
    watcher::report_with(world, player, kind, event, master_step);
}

/// Official `IrodoriFinishMasterStageWatcher`: level, least difficulty, finish, time limit.
fn master_step(config: &WatcherConfig, event: &MasterLevelEvent) -> Option<Step> {
    let least = config.param(1).unwrap_or(0);
    if config.param(0) != Some(event.level_id) || event.difficulty < least {
        return None;
    }
    let wants_finish = config.param(2).unwrap_or(0) != 0;
    if wants_finish != event.is_finish {
        return None;
    }

    let limit = config.param(3).unwrap_or(0);
    let in_time = !wants_finish || limit == 0 || limit >= event.finish_time_s;
    in_time.then_some(Step::Add(1))
}

fn opening_irodori(world: &World, player: Entity) -> Result<ActivityId, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Irodori);
    opening
        .map(|(activity, _)| activity)
        .ok_or(Retcode::ACTIVITY_CLOSE)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::*;

    fn detail(harness: &Harness) -> IrodoriDetailBin {
        read_detail(&harness.world, harness.player, ActivityId(IRODORI)).unwrap()
    }

    fn edit(harness: &mut Harness, edit: impl FnOnce(&mut IrodoriDetailBin)) {
        let mut held = detail(harness);
        edit(&mut held);
        write_detail(
            &mut harness.world,
            harness.player,
            ActivityId(IRODORI),
            &held,
        );
    }

    fn difficulty(harness: &Harness, level_id: u32, difficulty: u32) -> (bool, bool, u32) {
        let held = detail(harness);
        let mut details = held.master_details.iter();
        let found = details.find(|held| (held.level_id, held.difficulty) == (level_id, difficulty));
        let found = found.expect("the difficulty is open");
        (found.is_have_try, found.is_finish, found.min_finish_time)
    }

    fn opened() -> Harness {
        let mut harness = Harness::open(IRODORI);
        harness.advance_to(UnixMillis(
            BEGIN.0 + u64::from(IRODORI_MASTER_DAY - 1) * DAY_MS + 3_600_000,
        ));
        harness
    }

    fn start(harness: &Harness, level_id: u32, difficulty: u32) -> Result<MasterStart, Retcode> {
        start_master(&harness.world, harness.player, level_id, difficulty)
    }

    fn settled(difficulty: u32, is_finish: bool, finish_time_s: u32) -> MasterSettled {
        MasterSettled {
            gallery_id: MASTER_GALLERY,
            level_id: 1,
            difficulty,
            is_finish,
            finish_time_s,
            is_attempt: true,
        }
    }

    #[test]
    fn a_master_start_needs_the_opening_level_its_difficulty_and_no_running_gallery() {
        let mut harness = Harness::open(IRODORI);
        let unopened = start(&harness, 1, 1);
        harness.advance_to(UnixMillis(
            BEGIN.0 + u64::from(IRODORI_MASTER_DAY - 1) * DAY_MS + 3_600_000,
        ));

        assert_eq!(unopened, Err(Retcode::FAIL));
        let started = start(&harness, 1, 1).unwrap();
        assert_eq!(started.gallery_id, MASTER_GALLERY);
        assert_eq!(
            (started.scene_id, started.group_id),
            (SceneId(3), MASTER_GROUP)
        );
        assert_eq!(started.point_id, MASTER_POINT);
        assert_eq!(started.trial_avatar_list, MASTER_TRIALS);
        assert!(!started.is_cg_viewed);
        assert_eq!(start(&harness, 404, 1), Err(Retcode::FAIL));
        assert_eq!(start(&harness, 1, 0), Err(Retcode::FAIL));
        assert_eq!(start(&harness, 1, 4), Err(Retcode::FAIL));
        let player = harness.player;
        master_gallery_started(&mut harness.world, player, 1, 1, MASTER_GALLERY);
        let closed = Harness::new();

        assert_eq!(start(&harness, 1, 2), Err(Retcode::FAIL));
        assert_eq!(start(&closed, 1, 1), Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn the_third_difficulty_needs_the_second_finished() {
        let mut harness = opened();
        let early = (start(&harness, 1, 2).is_ok(), start(&harness, 1, 3).is_ok());

        edit(&mut harness, |held| {
            let second = held
                .master_details
                .iter_mut()
                .find(|held| held.difficulty == 2);
            second.unwrap().is_finish = true;
        });

        assert_eq!(early, (true, false));
        assert!(start(&harness, 1, 3).is_ok());
    }

    #[test]
    fn a_started_master_gallery_is_running_and_tried() {
        let mut harness = opened();
        let player = harness.player;
        harness.sent();

        master_gallery_started(&mut harness.world, player, 1, 2, MASTER_GALLERY);

        assert!(is_current_master(&harness.world, player, MASTER_GALLERY, 1));
        assert!(!is_current_master(
            &harness.world,
            player,
            MASTER_GALLERY,
            2
        ));
        assert!(!is_current_master(&harness.world, player, 17_002, 1));
        assert_eq!(difficulty(&harness, 1, 2), (true, false, 0));
        assert_eq!(difficulty(&harness, 1, 1), (false, false, 0));
        let infos = harness.sent_of::<ActivityInfoNotify>();
        assert!(infos.iter().any(|notify| {
            notify.activity_info.as_ref().map(|info| info.activity_id) == Some(IRODORI)
        }));
    }

    #[test]
    fn a_finished_settle_keeps_the_least_time_and_clears_the_running_gallery() {
        let mut harness = opened();
        let player = harness.player;
        master_gallery_started(&mut harness.world, player, 1, 1, MASTER_GALLERY);

        master_settled(&mut harness.world, player, &settled(1, true, 90));
        let first = difficulty(&harness, 1, 1);
        master_settled(&mut harness.world, player, &settled(1, true, 120));
        let slower = difficulty(&harness, 1, 1);
        master_settled(&mut harness.world, player, &settled(1, true, 60));
        master_settled(&mut harness.world, player, &settled(1, false, 0));

        assert_eq!((first.1, first.2), (true, 90));
        assert_eq!(slower.2, 90);
        assert_eq!(difficulty(&harness, 1, 1), (true, true, 60));
        assert!(!is_current_master(
            &harness.world,
            player,
            MASTER_GALLERY,
            1
        ));
    }

    #[test]
    fn a_master_settle_reports_its_watchers_as_official() {
        let mut harness = opened();
        let player = harness.player;
        let cur = |harness: &Harness| {
            (
                harness.watcher_cur(MASTER_FINISH_WATCHER),
                harness.watcher_cur(MASTER_TRY_WATCHER),
            )
        };

        master_settled(&mut harness.world, player, &settled(1, true, 30));
        let too_easy = cur(&harness);
        master_settled(&mut harness.world, player, &settled(2, true, 90));
        let too_slow = cur(&harness);
        let interrupted = MasterSettled {
            is_attempt: false,
            ..settled(2, false, 0)
        };
        master_settled(&mut harness.world, player, &interrupted);
        let after_interrupt = cur(&harness);
        master_settled(&mut harness.world, player, &settled(3, true, 60));

        assert_eq!(too_easy, (0, 1));
        assert_eq!(too_slow, (0, 2));
        assert_eq!(after_interrupt, too_slow);
        assert_eq!(cur(&harness), (1, 3));
    }

    #[test]
    fn a_viewed_cutscene_is_kept_per_level() {
        let mut harness = opened();
        let player = harness.player;

        mark_master_cg_viewed(&mut harness.world, player, 1);
        mark_master_cg_viewed(&mut harness.world, player, 1);
        harness.relog();

        assert_eq!(detail(&harness).cg_viewed_levels, [1]);
        assert!(start(&harness, 1, 1).unwrap().is_cg_viewed);
    }
}
