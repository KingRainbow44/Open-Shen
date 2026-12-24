use super::*;
use crate::ops::QuestOp;
use crate::testing::{
    FAN_MEETING, Harness, PAGE_NEXT, PAGE_QUEST, PAGE_STORY, REST, SCHEDULE_OPENER, of,
};

/// The first day, open since its quest finished.
fn opened() -> Harness {
    let mut harness = Harness::new();
    harness.push(QuestOp::Accept {
        quest: SCHEDULE_OPENER,
        source: crate::ops::AcceptSource::Gm,
        gate: Gate::Skip,
    });
    harness.push(QuestOp::Finish { quest: SCHEDULE_OPENER });

    harness
}

fn schedule(harness: &Harness) -> &Schedule {
    harness.world.get::<Schedule>(harness.player).unwrap()
}

fn select(harness: &mut Harness, schedule_id: u32) -> wire::QuestScheduleSelectRsp {
    let ctx = harness.ctx();
    let req = wire::QuestScheduleSelectReq { schedule_id, ..Default::default() };

    on_select(&mut harness.world, &ctx, req)
}

fn step(harness: &mut Harness, stage: Stage, is_skip: bool) -> wire::QuestScheduleAdvanceRsp {
    let ctx = harness.ctx();
    let req = wire::QuestScheduleAdvanceReq { stage: stage as u32, is_skip, ..Default::default() };
    let rsp = on_advance(&mut harness.world, &ctx, req);
    harness.settle();

    rsp
}

/// The day's schedule played, its event answered with the first option.
fn play_schedule(harness: &mut Harness, schedule_id: u32) {
    let selected = select(harness, schedule_id);
    step(harness, Stage::SchedulePending, false);
    harness.push(QuestOp::Finish { quest: PAGE_QUEST });
    harness.push(QuestOp::Finish { quest: PAGE_NEXT });

    let ctx = harness.ctx();
    let answer =
        wire::QuestScheduleChooseEventReq { event_id: selected.event_id, ..Default::default() };
    let rsp = on_choose_event(&mut harness.world, &ctx, answer);
    assert_eq!(rsp.stage, Stage::EventDone as u32);
    step(harness, Stage::EventDone, false);
}

/// One day after another up to the last, whose story then ends the run.
fn finish_run(harness: &mut Harness) {
    play_schedule(harness, REST);
    step(harness, Stage::ScheduleResult, false);
    step(harness, Stage::DaySettle, false);
    for _ in 0..2 {
        step(harness, Stage::StoryPending, false);
        harness.push(QuestOp::Finish { quest: PAGE_STORY });
        step(harness, Stage::DaySettle, false);
    }
}

#[test]
fn the_opening_quest_opens_the_first_day() {
    let mut harness = opened();

    let sent: Vec<wire::QuestScheduleInfoNotify> = of(&harness.sent());

    let info = sent.last().unwrap().info.as_ref().unwrap();
    let progress = info.progress.as_ref().unwrap();
    assert_eq!((progress.day, progress.stage), (1, 0));
    assert_eq!(
        (progress.white, progress.black, progress.energy),
        (0, 40, 100)
    );
}

#[test]
fn the_opening_quest_starts_no_day_before_a_pick() {
    let harness = opened();

    assert!(harness.book().quest(PAGE_QUEST).is_none());
}

#[test]
fn a_picked_schedule_starts_its_quest_and_its_end_brings_the_event() {
    let mut harness = opened();

    let selected = select(&mut harness, FAN_MEETING);
    let started = step(&mut harness, Stage::SchedulePending, false);
    let accepted = harness.book().quest(PAGE_QUEST).is_some();
    harness.push(QuestOp::Finish { quest: PAGE_QUEST });
    harness.push(QuestOp::Finish { quest: PAGE_NEXT });

    assert_eq!((selected.stage, selected.event_id), (1, 17));
    assert_eq!(started.stage, Stage::ScheduleActive as u32);
    assert!(accepted);
    assert_eq!(schedule(&harness).run.stage, Stage::EventSelect);
    assert!(schedule(&harness).run.white > 0);
}

#[test]
fn a_repeated_press_moves_the_day_only_once() {
    let mut harness = opened();
    play_schedule(&mut harness, REST);

    let first = step(&mut harness, Stage::ScheduleResult, false);
    let again = step(&mut harness, Stage::ScheduleResult, false);

    assert_eq!((first.retcode, first.stage), (Retcode::SUCC.0, 8));
    assert_eq!((again.retcode, again.stage), (Retcode::FAIL.0, 8));
}

#[test]
fn the_last_story_tells_an_ending_and_puts_incentive_mode_in_reach() {
    let mut harness = opened();
    let ctx = harness.ctx();
    let on = wire::QuestScheduleSetIncentiveReq { is_open: true, ..Default::default() };
    let early = on_set_incentive(&mut harness.world, &ctx, on.clone());

    finish_run(&mut harness);
    let late = on_set_incentive(&mut harness.world, &ctx, on);

    assert_eq!(
        (early.retcode, late.retcode),
        (Retcode::FAIL.0, Retcode::SUCC.0)
    );
    let settles: Vec<wire::QuestScheduleDaySettleNotify> = of(&harness.sent());
    let last = settles.last().unwrap();
    assert_eq!((last.ending_id, last.is_new_ending), (5, true));
    let state = schedule(&harness);
    assert_eq!((state.run.day, state.runs_finished), (1, 1));
    assert_eq!(state.endings_seen, BTreeSet::from([5]));
}

#[test]
fn quests_and_stories_can_be_skipped_only_after_a_whole_run() {
    let mut harness = opened();
    select(&mut harness, REST);
    let first = step(&mut harness, Stage::SchedulePending, true);
    reset(&mut harness.world, harness.player).unwrap();
    finish_run(&mut harness);

    select(&mut harness, REST);
    let later = step(&mut harness, Stage::SchedulePending, true);

    assert_eq!(first.retcode, Retcode::FAIL.0);
    assert_eq!(
        (later.retcode, later.stage),
        (Retcode::SUCC.0, Stage::EventSelect as u32)
    );
}

#[test]
fn a_reset_drops_the_quest_under_way_and_starts_from_the_first_day() {
    let mut harness = opened();
    select(&mut harness, FAN_MEETING);
    step(&mut harness, Stage::SchedulePending, false);

    let ctx = harness.ctx();
    let rsp = on_reset(
        &mut harness.world,
        &ctx,
        wire::QuestScheduleResetReq::default(),
    );
    harness.settle();

    assert_eq!(rsp.retcode, Retcode::SUCC.0);
    assert!(harness.book().quest(PAGE_QUEST).is_none());
    assert_eq!(schedule(&harness).run.stage, Stage::ScheduleSelect);
}
