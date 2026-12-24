//! The schedule page: the player plans a dancer's two weeks, and each day plays its quest.

mod run;

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_protobuf::Message;
use open_shen_resources::{QuestTables, ScheduleDayKind};
use open_shen_types::{MainQuestId, QuestId, Retcode, Uid};
use tracing::debug;

use self::run::{HeldBuff, Outcome, Run, Stage};
use crate::event::{ParentQuestStateChanged, QuestStateChanged};
use crate::gate::Gate;
use crate::lifecycle::check_restart;
use crate::proto::{HeldScheduleBuffBin, QuestScheduleBin, ScheduleRunBin};
use crate::state::{ParentQuestState, QuestState};
use crate::vars::set_global_var;
use crate::{api, notify, tables};

pub const SCHEDULE: PersistEntry = PersistEntry {
    tag: "player-quest/schedule",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Schedule>(cx),
    save,
    load,
};

/// Perfect days at no energy, from the item the first ending gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
enum Incentive {
    #[default]
    Locked = 0,
    Off = 1,
    On = 2,
}

/// The component lives from the first day on, through every later run.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
struct Schedule {
    run: Run,
    incentive: Incentive,
    runs_finished: u32,
    schedules_done: BTreeSet<u32>,
    stories_seen: BTreeSet<u32>,
    endings_seen: BTreeSet<u32>,
}

impl Schedule {
    fn incentive(&self) -> bool {
        self.incentive == Incentive::On
    }
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let Some(schedule) = cx.root().get::<Schedule>() else {
        return Ok(());
    };

    let bin = QuestScheduleBin {
        run: Some(run_bin(&schedule.run)),
        incentive: schedule.incentive as u32,
        runs_finished: schedule.runs_finished,
        schedules_done: schedule.schedules_done.iter().copied().collect(),
        stories_seen: schedule.stories_seen.iter().copied().collect(),
        endings_seen: schedule.endings_seen.iter().copied().collect(),
        ..Default::default()
    };
    bin.encode(out);

    Ok(())
}

fn run_bin(run: &Run) -> ScheduleRunBin {
    let buff = |held: &HeldBuff| HeldScheduleBuffBin {
        id: held.id,
        left: held.left,
        ..Default::default()
    };

    ScheduleRunBin {
        day: run.day,
        stage: run.stage as u32,
        white: run.white,
        black: run.black,
        energy: run.energy,
        change: run.change.to_vec(),
        gained_buffs: run.gained_buffs.clone(),
        schedule: run.schedule,
        event: run.event,
        option: run.option,
        outcome: run.outcome.map_or(0, |outcome| outcome as u32),
        story: run.story,
        ending: run.ending,
        is_new_ending: run.is_new_ending,
        picks: run.picks.clone(),
        events: run.events.iter().copied().collect(),
        stories: run.stories.iter().copied().collect(),
        buffs: run.buffs.iter().map(buff).collect(),
        ..Default::default()
    }
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = QuestScheduleBin::decode(bytes)?;
    let Some(run) = bin.run else {
        return Ok(());
    };

    let incentive = match bin.incentive {
        1 => Incentive::Off,
        2 => Incentive::On,
        _ => Incentive::Locked,
    };
    let schedule = Schedule {
        run: run_from(run),
        incentive,
        runs_finished: bin.runs_finished,
        schedules_done: bin.schedules_done.into_iter().collect(),
        stories_seen: bin.stories_seen.into_iter().collect(),
        endings_seen: bin.endings_seen.into_iter().collect(),
    };
    let root = cx.root();
    cx.world().entity_mut(root).insert(schedule);

    Ok(())
}

fn run_from(bin: ScheduleRunBin) -> Run {
    let buffs = bin.buffs.iter();

    Run {
        day: bin.day,
        stage: Stage::from_wire(bin.stage).unwrap_or_default(),
        white: bin.white,
        black: bin.black,
        energy: bin.energy,
        change: bin.change.try_into().unwrap_or_default(),
        gained_buffs: bin.gained_buffs,
        schedule: bin.schedule,
        event: bin.event,
        option: bin.option,
        outcome: Outcome::from_wire(bin.outcome),
        story: bin.story,
        ending: bin.ending,
        is_new_ending: bin.is_new_ending,
        picks: bin.picks,
        events: bin.events.into_iter().collect(),
        stories: bin.stories.into_iter().collect(),
        buffs: buffs
            .map(|held| HeldBuff { id: held.id, left: held.left })
            .collect(),
    }
}

/// The login burst, which also opens the page for a player whose opening quest is long done.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let data = tables(world);
    open(world, player, data.quest());

    if let Some(uid) = notify::uid(world, player) {
        send_info(world, player, uid);
    }
}

fn open(world: &mut World, player: Entity, data: &QuestTables) {
    let start = data.schedule.overall.start_quest;
    let opened = start != QuestId(0) && api::is_quest_finished(world, player, start);
    if opened && world.get::<Schedule>(player).is_none() {
        let schedule = Schedule { run: Run::new(data), ..Schedule::default() };
        world.entity_mut(player).insert(schedule);
    }
}

fn send_info(world: &mut World, player: Entity, uid: Uid) {
    let Some(schedule) = world.get::<Schedule>(player) else {
        return;
    };

    let ids = |set: &BTreeSet<u32>| set.iter().copied().collect();
    let archive = wire::QuestScheduleArchive {
        finished_ending_id_list: ids(&schedule.endings_seen),
        finished_story_id_list: ids(&schedule.stories_seen),
        finished_schedule_id_list: ids(&schedule.schedules_done),
        finished_count: schedule.runs_finished,
        incentive_state: schedule.incentive as u32,
        ..Default::default()
    };
    let info = wire::QuestScheduleInfo {
        archive: Some(archive),
        progress: Some(progress(&schedule.run)),
        ..Default::default()
    };
    let notify = wire::QuestScheduleInfoNotify { info: Some(info), ..Default::default() };
    send(world, Recipient::Player(uid), notify);
}

fn progress(run: &Run) -> wire::QuestScheduleProgress {
    let buff = |held: &HeldBuff| wire::QuestScheduleBuff {
        buff_id: held.id,
        left_count: held.left,
        ..Default::default()
    };
    let [white_change, black_change, energy_change] = run.change;

    wire::QuestScheduleProgress {
        day: run.day,
        stage: run.stage as u32,
        white: run.white,
        black: run.black,
        energy: run.energy,
        white_change,
        black_change,
        energy_change,
        schedule_id: run.schedule,
        event_id: run.event,
        option_index: run.option,
        result: run.outcome.map_or(0, |outcome| outcome as u32),
        story_id: run.story,
        ending_id: run.ending,
        is_new_ending: run.is_new_ending,
        day_schedule_id_list: run.picks.clone(),
        buff_list: run.buffs.iter().map(buff).collect(),
        ..Default::default()
    }
}

fn schedule_mut(world: &mut World, player: Entity) -> Result<Mut<'_, Schedule>, Retcode> {
    world.get_mut::<Schedule>(player).ok_or(Retcode::FAIL)
}

fn logged(uid: Uid, what: &str, done: Result<(), Retcode>) -> i32 {
    if let Err(retcode) = done {
        debug!("{uid}: schedule {what} refused: {retcode}");
    }

    done.err().unwrap_or(Retcode::SUCC).0
}

pub(crate) fn on_select(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestScheduleSelectReq,
) -> wire::QuestScheduleSelectRsp {
    let selected = select(world, ctx.player, req.schedule_id);
    let retcode = logged(ctx.uid, "pick", selected);
    let schedule = world
        .get::<Schedule>(ctx.player)
        .cloned()
        .unwrap_or_default();

    wire::QuestScheduleSelectRsp {
        retcode,
        schedule_id: schedule.run.schedule,
        event_id: schedule.run.event,
        stage: schedule.run.stage as u32,
        ..Default::default()
    }
}

fn select(world: &mut World, player: Entity, id: u32) -> Result<(), Retcode> {
    let data = tables(world);
    let quests = data.quest();
    if quests.schedule.operations.get(id).is_none() {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }

    let mut schedule = schedule_mut(world, player)?;
    let day = quests.schedule.days.get(schedule.run.day);
    let is_training = day.is_some_and(|day| day.kind == ScheduleDayKind::TrainingDay);
    if schedule.run.stage != Stage::ScheduleSelect || !is_training {
        return Err(Retcode::FAIL);
    }

    schedule.run.schedule = id;
    schedule.run.stage = Stage::SchedulePending;
    let planned = schedule.clone();
    let mut rng = world.resource_mut::<WorldRng>();
    let event = planned
        .run
        .draw_event(quests, planned.incentive(), &mut rng);
    schedule_mut(world, player)?.run.event = event;

    Ok(())
}

pub(crate) fn on_choose_event(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestScheduleChooseEventReq,
) -> wire::QuestScheduleChooseEventRsp {
    let chosen = choose_event(world, ctx.player, &req);
    let retcode = logged(ctx.uid, "event answer", chosen);
    let schedule = world
        .get::<Schedule>(ctx.player)
        .cloned()
        .unwrap_or_default();

    wire::QuestScheduleChooseEventRsp {
        retcode,
        stage: schedule.run.stage as u32,
        option_index: schedule.run.option,
        ..Default::default()
    }
}

fn choose_event(
    world: &mut World,
    player: Entity,
    req: &wire::QuestScheduleChooseEventReq,
) -> Result<(), Retcode> {
    let data = tables(world);
    let mut schedule = schedule_mut(world, player)?;
    let run = &mut schedule.run;
    let expected = run.stage == Stage::EventSelect && run.event == req.event_id;
    if !expected || !run.answer(data.quest(), req.option_index) {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

pub(crate) fn on_advance(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestScheduleAdvanceReq,
) -> wire::QuestScheduleAdvanceRsp {
    let advanced = advance(world, ctx.player, &req);
    let retcode = logged(ctx.uid, "step", advanced);
    let schedule = world
        .get::<Schedule>(ctx.player)
        .cloned()
        .unwrap_or_default();

    wire::QuestScheduleAdvanceRsp {
        retcode,
        stage: schedule.run.stage as u32,
        result: schedule.run.outcome.map_or(0, |outcome| outcome as u32),
        story_id: schedule.run.story,
        ..Default::default()
    }
}

/// The client names the stage it leaves, so a repeated press moves nothing.
fn advance(
    world: &mut World,
    player: Entity,
    req: &wire::QuestScheduleAdvanceReq,
) -> Result<(), Retcode> {
    let data = tables(world);
    let quests = data.quest();
    let mut schedule = schedule_mut(world, player)?;
    if req.stage != schedule.run.stage as u32 {
        return Err(Retcode::FAIL);
    }

    match schedule.run.stage {
        Stage::SchedulePending if req.is_skip => skip_schedule(world, player, quests),
        Stage::SchedulePending => {
            let id = schedule.run.schedule;
            let row = quests.schedule.operations.get(id);
            let row = row.ok_or(Retcode::NOT_FOUND_CONFIG)?;
            start(world, player, row.parent_quest_id, row.start_quest_id)?;
            schedule_mut(world, player)?.run.stage = Stage::ScheduleActive;
            Ok(())
        }
        Stage::EventDone => {
            schedule.run.stage = Stage::ScheduleResult;
            Ok(())
        }
        Stage::ScheduleResult => {
            let story = schedule.run.next_story(quests, schedule.incentive());
            schedule.run.story = story.map_or(0, |row| row.story_id);
            if story.is_some() {
                schedule.run.stage = Stage::StoryPending;
            } else {
                settle(world, player, quests);
            }
            Ok(())
        }
        Stage::StoryPending if req.is_skip => skip_story(world, player, quests),
        Stage::StoryPending => start_story(world, player, quests),
        Stage::DaySettle => {
            next_day(world, player, quests);
            Ok(())
        }
        Stage::ScheduleSelect | Stage::ScheduleActive | Stage::EventSelect | Stage::StoryActive => {
            Err(Retcode::FAIL)
        }
    }
}

/// Every run plays the same quests again, so the last run's steps go first.
fn start(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    quest: QuestId,
) -> Result<(), Retcode> {
    let refused = |error| {
        debug!("schedule quest {quest} was refused: {error:?}");
        Retcode::FAIL
    };
    check_restart(world, player, quest).map_err(refused)?;
    api::clear_parent(world, player, main)?;

    api::force_accept(world, player, quest, Gate::Honour).map_err(refused)
}

fn skip_schedule(world: &mut World, player: Entity, data: &QuestTables) -> Result<(), Retcode> {
    if schedule_mut(world, player)?.runs_finished == 0 {
        return Err(Retcode::FAIL);
    }

    perform(world, player, data);

    Ok(())
}

fn perform(world: &mut World, player: Entity, data: &QuestTables) {
    let Some(mut schedule) = world.get::<Schedule>(player).cloned() else {
        return;
    };
    let Some(row) = data.schedule.operations.get(schedule.run.schedule) else {
        return;
    };

    let incentive = schedule.incentive();
    let mut rng = world.resource_mut::<WorldRng>();
    schedule.run.perform(data, row, incentive, &mut rng);
    schedule.schedules_done.insert(row.schedule_id);
    world.entity_mut(player).insert(schedule);
}

fn start_story(world: &mut World, player: Entity, data: &QuestTables) -> Result<(), Retcode> {
    let run = &schedule_mut(world, player)?.run;
    let row = data.schedule.stories.get(run.story);
    let ending = run
        .is_final_day(data)
        .then(|| run.reached_ending(data))
        .flatten();
    let row = row.ok_or(Retcode::NOT_FOUND_CONFIG)?;

    start(world, player, row.parent_quest_id, row.start_quest_id)?;
    if let Some(ending) = ending {
        set_global_var(world, player, ending.global_var, ending.var_value);
    }

    let mut schedule = schedule_mut(world, player)?;
    schedule.run.stage = Stage::StoryActive;
    schedule.run.ending = ending.map_or(0, |ending| ending.id);

    Ok(())
}

fn skip_story(world: &mut World, player: Entity, data: &QuestTables) -> Result<(), Retcode> {
    let mut schedule = schedule_mut(world, player)?;
    let story = schedule.run.story;
    let row = data.schedule.stories.get(story);
    let row = row.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if !row.can_skip || !schedule.stories_seen.contains(&story) {
        return Err(Retcode::FAIL);
    }

    schedule.run.apply(data, row.change);
    for buff in &row.buffs {
        schedule.run.gain_buff(data, *buff);
    }
    schedule.run.stories.insert(story);
    settle(world, player, data);

    Ok(())
}

/// The day's totals, which the client shows before it asks for the next day.
fn settle(world: &mut World, player: Entity, data: &QuestTables) {
    let Ok(mut schedule) = schedule_mut(world, player) else {
        return;
    };
    let ending = schedule.run.ending;
    schedule.run.is_new_ending = ending != 0 && schedule.endings_seen.insert(ending);
    schedule.run.stage = Stage::DaySettle;
    // A day a story filled has no schedule, and the week list wants one entry a day.
    let filled = data
        .schedule
        .days
        .get(schedule.run.day)
        .is_some_and(|day| day.story != 0);
    if filled {
        schedule.run.picks.push(0);
    }

    let run = schedule.run.clone();
    let [white_change, black_change, energy_change] = run.change;
    let notify = wire::QuestScheduleDaySettleNotify {
        stage: run.stage as u32,
        white: run.white,
        black: run.black,
        energy: run.energy,
        white_change,
        black_change,
        energy_change,
        buff_id_list: run.gained_buffs,
        ending_id: run.ending,
        is_new_ending: run.is_new_ending,
        ..Default::default()
    };
    if let Some(uid) = notify::audience(world, player) {
        send(world, Recipient::Player(uid), notify);
    }
}

/// The day after the last one is the first of a new run, with incentive mode in reach.
fn next_day(world: &mut World, player: Entity, data: &QuestTables) {
    let Ok(mut schedule) = schedule_mut(world, player) else {
        return;
    };
    if schedule.run.is_final_day(data) {
        schedule.run = Run::new(data);
        schedule.runs_finished += 1;
        if schedule.incentive == Incentive::Locked {
            schedule.incentive = Incentive::Off;
        }
    } else {
        let day = schedule.run.day + 1;
        schedule.run.enter_day(data, day);
    }

    if let Some(uid) = notify::audience(world, player) {
        send_info(world, player, uid);
    }
}

pub(crate) fn on_reset(
    world: &mut World,
    ctx: &HandlerCtx,
    _: wire::QuestScheduleResetReq,
) -> wire::QuestScheduleResetRsp {
    let reset = reset(world, ctx.player);
    if reset.is_ok() {
        send_info(world, ctx.player, ctx.uid);
    }

    wire::QuestScheduleResetRsp {
        retcode: logged(ctx.uid, "reset", reset),
        ..Default::default()
    }
}

/// A quest of the day under way goes with the run it belonged to.
fn reset(world: &mut World, player: Entity) -> Result<(), Retcode> {
    let data = tables(world);
    let quests = data.quest();
    let run = &schedule_mut(world, player)?.run;
    if let Some(main) = main_under_way(run, quests) {
        api::clear_parent(world, player, main)?;
    }

    schedule_mut(world, player)?.run = Run::new(quests);

    Ok(())
}

fn main_under_way(run: &Run, data: &QuestTables) -> Option<MainQuestId> {
    let rows = &data.schedule;
    match run.stage {
        Stage::ScheduleActive => rows
            .operations
            .get(run.schedule)
            .map(|row| row.parent_quest_id),
        Stage::StoryActive => rows.stories.get(run.story).map(|row| row.parent_quest_id),
        _ => None,
    }
}

pub(crate) fn on_set_incentive(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestScheduleSetIncentiveReq,
) -> wire::QuestScheduleSetIncentiveRsp {
    let set = set_incentive(world, ctx.player, req.is_open);
    let schedule = world.get::<Schedule>(ctx.player);

    wire::QuestScheduleSetIncentiveRsp {
        is_open: schedule.is_some_and(Schedule::incentive),
        retcode: logged(ctx.uid, "incentive mode", set),
        ..Default::default()
    }
}

fn set_incentive(world: &mut World, player: Entity, is_open: bool) -> Result<(), Retcode> {
    let mut schedule = schedule_mut(world, player)?;
    if schedule.incentive == Incentive::Locked {
        return Err(Retcode::FAIL);
    }
    schedule.incentive = if is_open {
        Incentive::On
    } else {
        Incentive::Off
    };

    Ok(())
}

pub(crate) fn on_quest_changed(world: &mut World, event: &QuestStateChanged) {
    let data = tables(world);
    let start = data.quest().schedule.overall.start_quest;
    if event.quest_id != start || event.state != QuestState::Finished {
        return;
    }

    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        open(world, player, data.quest());
        send_info(world, player, event.uid);
    }
}

/// The day's quest finished, which moves the day on.
pub(crate) fn on_parent_quest_changed(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state != ParentQuestState::Finished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let data = tables(world);
    let quests = data.quest();
    let Some(schedule) = world.get::<Schedule>(player) else {
        return;
    };
    if main_under_way(&schedule.run, quests) != Some(event.main_id) {
        return;
    }

    if schedule.run.stage == Stage::ScheduleActive {
        perform(world, player, quests);
        send_info(world, player, event.uid);
    } else {
        finish_story(world, player, quests);
    }
}

fn finish_story(world: &mut World, player: Entity, data: &QuestTables) {
    let Some(mut schedule) = world.get::<Schedule>(player).cloned() else {
        return;
    };
    let story = schedule.run.story;
    let effects = data.schedule.story_effects.iter();
    for row in effects.filter(|row| row.story_id == story) {
        if api::is_quest_finished(world, player, row.quest_id) {
            schedule.run.apply(data, row.change);
            for buff in &row.buff_list {
                schedule.run.gain_buff(data, *buff);
            }
        }
    }

    schedule.run.stories.insert(story);
    schedule.stories_seen.insert(story);
    world.entity_mut(player).insert(schedule);
    settle(world, player, data);
}

#[cfg(test)]
mod tests;
