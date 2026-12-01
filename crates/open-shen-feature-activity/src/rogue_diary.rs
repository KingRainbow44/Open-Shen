//! Official `RogueDiaryActivity` up to a play's progress: stages, records, the start, the detail.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    RogueDiaryActivityDetailInfo, RogueDiaryDungeonRecord, RogueDiaryProgress, RogueDiaryStageInfo,
    StartRogueDiaryPlayReq, StartRogueDiaryPlayRsp,
};
use open_shen_resources::{NewActivityActionType, NewActivityType};
use open_shen_types::Retcode;
use tracing::debug;

use crate::cond_exec::{CondAction, met_actions};
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{RogueDiaryDetailBin, RogueDiaryProgressBin, RogueDiaryStageBin};
use crate::record::{read_detail, write_detail};
use crate::rogue_diary_run;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_login,
    on_exec,
    detail,
    ..ActivityKind::base(NewActivityType::RogueDiary)
};

/// Official `ROGUE_DIARY_STAGE_DIFFICULTY_NORMAL` to `_INSANE`.
const DIFFICULTIES: std::ops::RangeInclusive<u32> = 1..=3;

/// Official `onLogin`: stage and close execs skipped once, then a closed content's progress goes.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<RogueDiaryDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let stages = &data.activity().roguelike.diary_stages;

    for action in met_actions(world, player, activity) {
        match action {
            CondAction::OpenRogueDiaryStage(stage_id) if stages.contains(stage_id) => {
                insert_stage(&mut detail, stage_id);
            }
            CondAction::Kind(NewActivityActionType::CloseRogueDiaryContent) => {
                detail.is_content_closed = true;
            }
            _ => {}
        }
    }
    if detail.is_content_closed {
        detail.progress = None;
    }

    write_detail(world, player, activity, &detail);
}

/// Official `execAction`'s `CLOSE_ROGUE_DIARY_CONTENT`: its own flag, the info every time.
fn on_exec(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    action: NewActivityActionType,
) -> bool {
    if action != NewActivityActionType::CloseRogueDiaryContent {
        return false;
    }

    if let Some(mut detail) = read_detail::<RogueDiaryDetailBin>(world, player, activity) {
        detail.is_content_closed = true;
        write_detail(world, player, activity, &detail);
        send_info(world, player, activity);
    }
    true
}

/// Official `execAction`'s `OPEN_ROGUE_DIARY_STAGE`: a stage with a row, once, then the info.
pub(crate) fn open_stage(world: &mut World, player: Entity, activity: ActivityId, stage_id: u32) {
    let Some(mut detail) = read_detail::<RogueDiaryDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    if !data.activity().roguelike.diary_stages.contains(stage_id) {
        return debug!("rogue diary {activity:?}: no stage {stage_id} to open");
    }
    if !insert_stage(&mut detail, stage_id) {
        return;
    }

    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// False when the stage was open already.
fn insert_stage(detail: &mut RogueDiaryDetailBin, stage_id: u32) -> bool {
    let at = detail
        .stages
        .partition_point(|stage| stage.stage_id < stage_id);
    if detail
        .stages
        .get(at)
        .is_some_and(|stage| stage.stage_id == stage_id)
    {
        return false;
    }

    let stage = RogueDiaryStageBin {
        stage_id,
        ..RogueDiaryStageBin::default()
    };
    detail.stages.insert(at, stage);
    true
}

/// Official `startRogueDiaryPlay`; a held progress of that stage not yet in a dungeon answers 0.
pub fn start_play(
    world: &mut World,
    player: Entity,
    stage_id: u32,
    difficulty: u32,
) -> Result<(), Retcode> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::RogueDiary)
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    let mut detail =
        read_detail::<RogueDiaryDetailBin>(world, player, activity).unwrap_or_default();
    if detail.is_content_closed {
        return Err(Retcode::ROGUE_DIARY_CONTENT_CLOSED);
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().roguelike.diary_stages.get(stage_id);
    let row = row.ok_or(Retcode::FAIL)?;
    if !DIFFICULTIES.contains(&difficulty) {
        return Err(Retcode::FAIL);
    }
    let stage = detail
        .stages
        .iter_mut()
        .find(|stage| stage.stage_id == stage_id);
    let stage = stage.ok_or(Retcode::FAIL)?;

    if let Some(progress) = &detail.progress {
        let resumable = !progress.is_have_enter_dungeon && progress.stage_id == stage_id;
        if !resumable {
            return Err(Retcode::FAIL);
        }
        rogue_diary_run::send_repair_info(world, player, progress);
        return Ok(());
    }
    let dungeon_id = row.first_dungeon(difficulty).ok_or(Retcode::FAIL)?;
    stage.is_have_try = true;
    let mut progress = RogueDiaryProgressBin {
        stage_id,
        difficulty,
        dungeon_id,
        ..RogueDiaryProgressBin::default()
    };
    rogue_diary_run::fill_new_progress(world, &mut progress);
    rogue_diary_run::send_repair_info(world, player, &progress);
    detail.progress = Some(progress);

    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
    Ok(())
}

/// Official `onStartRogueDiaryPlayReq`; the 7.2 client has no command id for it.
pub(crate) fn on_start_play(
    world: &mut World,
    ctx: &HandlerCtx,
    req: StartRogueDiaryPlayReq,
) -> StartRogueDiaryPlayRsp {
    let started = start_play(world, ctx.player, req.stage_id, req.difficulty);
    if let Err(retcode) = started {
        debug!(
            "{} cannot start rogue diary stage {}: {retcode:?}",
            ctx.uid, req.stage_id
        );
    }

    StartRogueDiaryPlayRsp {
        retcode: started.err().unwrap_or(Retcode::SUCC).0,
        ..StartRogueDiaryPlayRsp::default()
    }
}

/// Official `getStageId`, 0 without a progress, as `GetRogueDiaryDungeonStage` reads it.
pub fn progress_stage(world: &World, player: Entity) -> u32 {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::RogueDiary) else {
        return 0;
    };
    let detail = read_detail::<RogueDiaryDetailBin>(world, player, activity);
    let progress = detail.and_then(|detail| detail.progress);
    progress.map_or(0, |progress| progress.stage_id)
}

/// Official `toClient`: every opened stage with its best record, the progress when one is held.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let saved = read_detail::<RogueDiaryDetailBin>(world, player, activity)?;
    let stage = |stage: &RogueDiaryStageBin| RogueDiaryStageInfo {
        stage_id: stage.stage_id,
        is_have_try: stage.is_have_try,
        best_record: Some(RogueDiaryDungeonRecord {
            difficulty: stage.difficulty,
            is_finish: stage.is_finish,
            max_round: stage.round,
            finish_time: stage.finish_time,
            ..RogueDiaryDungeonRecord::default()
        }),
        ..RogueDiaryStageInfo::default()
    };
    let progress = saved.progress.as_ref().map(progress_info);

    Some(Detail::RogueDiaryInfo(RogueDiaryActivityDetailInfo {
        stage_list: saved.stages.iter().map(stage).collect(),
        is_content_closed: saved.is_content_closed,
        is_have_progress: progress.is_some(),
        cur_progress: Some(progress.unwrap_or_default()),
        ..RogueDiaryActivityDetailInfo::default()
    }))
}

/// Official `RogueDiaryRuntimeMgr::toClient`: the cards only before the dungeon is entered.
fn progress_info(progress: &RogueDiaryProgressBin) -> RogueDiaryProgress {
    let cards = if progress.is_have_enter_dungeon {
        Vec::new()
    } else {
        progress.optional_cards.clone()
    };

    RogueDiaryProgress {
        stage_id: progress.stage_id,
        difficulty: progress.difficulty,
        is_enter_dungeon: progress.is_have_enter_dungeon,
        optional_card_list: cards,
        cur_round: progress.cur_round,
        ..RogueDiaryProgress::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{NewActivityRow, ResourcePack, RogueDiaryStageRow, Table, TypeName};

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    const DIARY: u32 = 2013;

    fn pack() -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: DIARY,
            activity_type: TypeName::Known(NewActivityType::RogueDiary),
            ..NewActivityRow::default()
        });
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let stage = |id, normal_dungeon_id_list, hard_dungeon_id_list| RogueDiaryStageRow {
            id,
            normal_dungeon_id_list,
            hard_dungeon_id_list,
            insane_dungeon_id_list: vec![7616],
            ..RogueDiaryStageRow::default()
        };
        let stages = vec![
            stage(1, vec![7601], vec![7604]),
            stage(2, vec![7605], vec![]),
        ];
        tables.roguelike.diary_stages = Table::from_rows("diary stages", stages).unwrap();

        let mut pack = test_pack();
        pack.set_activity(tables);
        pack
    }

    fn opened(stages: &[u32]) -> Harness {
        let mut harness = Harness::open_in(DIARY, pack());
        for &stage_id in stages {
            let player = harness.player;
            open_stage(&mut harness.world, player, ActivityId(DIARY), stage_id);
        }
        harness
    }

    fn start(harness: &mut Harness, stage_id: u32, difficulty: u32) -> Result<(), Retcode> {
        let player = harness.player;
        start_play(&mut harness.world, player, stage_id, difficulty)
    }

    fn diary_detail(harness: &Harness) -> RogueDiaryActivityDetailInfo {
        let info = activity_info(&harness.world, harness.player, ActivityId(DIARY));
        let Some(Detail::RogueDiaryInfo(detail)) = info.and_then(|info| info.detail) else {
            panic!("no rogue diary detail");
        };
        detail
    }

    #[test]
    fn the_open_exec_lists_a_stage_with_a_row_once_with_its_empty_record() {
        let mut harness = opened(&[]);
        let player = harness.player;

        open_stage(&mut harness.world, player, ActivityId(DIARY), 9);
        open_stage(&mut harness.world, player, ActivityId(DIARY), 2);
        open_stage(&mut harness.world, player, ActivityId(DIARY), 2);

        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
        let detail = diary_detail(&harness);
        let stages: Vec<(u32, bool)> = detail
            .stage_list
            .iter()
            .map(|stage| (stage.stage_id, stage.is_have_try))
            .collect();
        assert_eq!(stages, [(2, false)]);
        assert!(!detail.is_have_progress);
    }

    #[test]
    fn a_start_creates_the_progress_on_the_difficultys_first_dungeon() {
        let mut harness = opened(&[1, 2]);

        assert_eq!(start(&mut harness, 1, 2), Ok(()));

        let detail = diary_detail(&harness);
        assert!(detail.is_have_progress && detail.stage_list[0].is_have_try);
        let progress = detail.cur_progress.unwrap();
        assert_eq!((progress.stage_id, progress.difficulty), (1, 2));
        assert!(!progress.is_enter_dungeon);
        let player = harness.player;
        assert_eq!(progress_stage(&harness.world, player), 1);
        let saved = read_detail::<RogueDiaryDetailBin>(&harness.world, player, ActivityId(DIARY));
        assert_eq!(saved.unwrap().progress.unwrap().dungeon_id, 7604);
    }

    #[test]
    fn a_held_progress_answers_its_own_stage_again_and_refuses_another() {
        let mut harness = opened(&[1, 2]);
        start(&mut harness, 1, 1).unwrap();

        assert_eq!(start(&mut harness, 1, 3), Ok(()));
        assert_eq!(start(&mut harness, 2, 1), Err(Retcode::FAIL));
        let progress = diary_detail(&harness).cur_progress.unwrap();
        assert_eq!((progress.stage_id, progress.difficulty), (1, 1));
    }

    #[test]
    fn a_start_runs_officials_checks() {
        let mut harness = opened(&[1, 2]);

        assert_eq!(start(&mut harness, 9, 1), Err(Retcode::FAIL));
        assert_eq!(start(&mut harness, 1, 0), Err(Retcode::FAIL));
        assert_eq!(start(&mut harness, 1, 4), Err(Retcode::FAIL));
        assert_eq!(start(&mut harness, 2, 2), Err(Retcode::FAIL));
        let mut unopened = opened(&[]);
        assert_eq!(start(&mut unopened, 1, 1), Err(Retcode::FAIL));
        let mut closed = Harness::new();
        assert_eq!(start(&mut closed, 1, 1), Err(Retcode::ACTIVITY_CLOSE));

        let player = harness.player;
        let close = NewActivityActionType::CloseRogueDiaryContent;
        assert!(on_exec(
            &mut harness.world,
            player,
            ActivityId(DIARY),
            close
        ));
        let refused = start(&mut harness, 1, 1);
        assert_eq!(refused, Err(Retcode::ROGUE_DIARY_CONTENT_CLOSED));
        assert!(diary_detail(&harness).is_content_closed);
    }

    #[test]
    fn a_login_after_the_content_closed_drops_the_progress() {
        let mut harness = opened(&[1]);
        start(&mut harness, 1, 1).unwrap();
        let player = harness.player;
        let close = NewActivityActionType::CloseRogueDiaryContent;
        on_exec(&mut harness.world, player, ActivityId(DIARY), close);
        assert!(diary_detail(&harness).is_have_progress);

        harness.relog();

        let detail = diary_detail(&harness);
        assert!(!detail.is_have_progress);
        assert_eq!(progress_stage(&harness.world, harness.player), 0);
    }
}
