//! The quest menu's quick launch and focus mode.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::props::is_open;
use open_shen_player_core::intent::{TransferDest, TransferPlayer, TransferReason};
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::game as wire;
use open_shen_resources::QuickLaunchRow;
use open_shen_types::{MainQuestId, QuestId, Retcode, Uid};
use tracing::debug;

use crate::event::ParentQuestStateChanged;
use crate::gate::Gate;
use crate::lifecycle::{finished_once, parent_live};
use crate::notify::{self, audience};
use crate::occupancy::mains_in_the_way;
use crate::ops::{self, AcceptSource, QuestOp};
use crate::state::{QuestBook, QuestState};
use crate::{api, tables};

pub(crate) const OPEN_STATE_QUEST_FOCUS: OpenStateId = OpenStateId(4601);

/// The rows name their open state; the excel holding the ids is keyed by number only.
const LAUNCH_OPEN_STATES: [(&str, u32); 12] = [
    ("OPEN_STATE_QUEST_QUICKLAUNCH_NATLAN", 5014),
    ("OPEN_STATE_QUEST_QUICKLAUNCH_NATSAURUS", 5504),
    ("OPEN_STATE_QUEST_QUICKLAUNCH_ESCOFFIER", 5601),
    ("OPEN_STATE_QUEST_QUICKLAUNCH_SKIRK", 5705),
    ("OPEN_STATE_QUEST_QUICKLAUNCH_NK", 5811),
    ("OPEN_STATE_QUEST_QUICKLAUNCH_NODKRAI", 6017),
    ("OPEN_STATE_QUEST_QUICKLAUNCH_DURIN", 6205),
    ("OPEN_STATE_QUEST_QUICKLAUNCH_NEUVILLETTE_SKIN", 6302),
    ("OPEN_STATE_QUEST_QUICKLAUNCH_VARKA", 6401),
    ("OPEN_STATE_QUEST_QUICKLAUNCH_LINNEA", 6508),
    ("OPEN_STATE_QUEST_QUICKLAUNCH_LOHEN", 6601),
    ("OPEN_STATE_QUEST_QUICKLAUNCH_NODKRAI_6_6", 6602),
];

/// The launch list last sent, absent until the login burst.
#[derive(Component, Debug)]
struct SentLaunches(Vec<u32>);

/// An open state name we don't know reads closed.
fn row_open(world: &World, player: Entity, row: &QuickLaunchRow) -> bool {
    LAUNCH_OPEN_STATES
        .iter()
        .find(|(name, _)| *name == row.open_state)
        .is_some_and(|&(_, id)| is_open(world, player, OpenStateId(id)))
}

fn launchable(world: &World, player: Entity) -> Vec<u32> {
    let Some(book) = world.get::<QuestBook>(player) else {
        return Vec::new();
    };

    tables(world)
        .quest()
        .quick_launches
        .iter()
        .filter(|row| row_open(world, player, row) && !finished_once(book, row.main_quest_id))
        .map(|row| row.quest_id.0)
        .collect()
}

fn send_launches(world: &mut World, player: Entity, uid: Uid, launches: Vec<u32>) {
    let notify = wire::QuestQuickLaunchUpdateNotify {
        quest_id_list: launches.clone(),
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
    world.entity_mut(player).insert(SentLaunches(launches));
}

/// The login burst: the launch list always, the focus when one was saved.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = notify::uid(world, player) else {
        return;
    };

    let launches = launchable(world, player);
    send_launches(world, player, uid, launches);
    if let Some(main) = focused(world, player) {
        let notify = focus_notify(Some(main));
        send(world, Recipient::Player(uid), notify);
    }
}

/// Resends the launch list when it changed since the burst.
pub(crate) fn refresh(world: &mut World, player: Entity) {
    let Some(sent) = world.get::<SentLaunches>(player) else {
        return;
    };

    let launches = launchable(world, player);
    if sent.0 == launches {
        return;
    }

    if let Some(uid) = audience(world, player) {
        send_launches(world, player, uid, launches);
    }
}

pub(crate) fn focused(world: &World, player: Entity) -> Option<MainQuestId> {
    world.get::<QuestBook>(player)?.focus
}

fn focus_notify(main: Option<MainQuestId>) -> wire::QuestFocusModeNotify {
    wire::QuestFocusModeNotify {
        is_focus_mode: main.is_some(),
        focused_parent_quest_id_list: main.map(|main| main.0).into_iter().collect(),
        ..Default::default()
    }
}

fn set_focus(world: &mut World, player: Entity, main: MainQuestId, on: bool) {
    let focus = on.then_some(main);
    let Some(mut book) = world.get_mut::<QuestBook>(player) else {
        return;
    };
    book.focus = focus;

    if let Some(uid) = audience(world, player) {
        send(world, Recipient::Player(uid), focus_notify(focus));
    }
    notify::send_parent_update(world, player, main);
}

/// Ends a focus whose main is no longer a live parent.
pub(crate) fn drop_dangling(world: &mut World, player: Entity) {
    let dangling = world
        .get::<QuestBook>(player)
        .and_then(|book| book.focus.filter(|&main| !parent_live(book, main)));
    if let Some(main) = dangling {
        set_focus(world, player, main, false);
    }
}

pub(crate) fn on_parent_quest_changed(world: &mut World, event: &ParentQuestStateChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    refresh(world, player);
}

fn launch(world: &mut World, player: Entity, quest: QuestId, focus: bool) -> Result<(), Retcode> {
    let data = tables(world);
    let row = data
        .quest()
        .quick_launches
        .get(quest)
        .ok_or(Retcode::QUEST_NOT_EXIST)?;
    if !row_open(world, player, row) {
        return Err(Retcode::QUEST_QUICK_LAUNCH_OPENSTATE_OFF);
    }

    if WorldFacts::of(world, player).in_mp() {
        return Err(Retcode::BAN_OPEARATE_FOCUS);
    }

    let book = world.get::<QuestBook>(player).ok_or(Retcode::FAIL)?;
    let main = row.main_quest_id;
    if finished_once(book, main) {
        return Err(Retcode::FAIL);
    }

    if focus && !is_open(world, player, OPEN_STATE_QUEST_FOCUS) {
        return Err(Retcode::QUEST_FOCUS_OPENSTATE_OFF);
    }

    if book.focus.is_some_and(|held| held != main) {
        return Err(Retcode::QUEST_IN_FOCUS_MODE);
    }

    if focus && !row.skips_accept_conds {
        return Err(Retcode::PARENT_QUEST_CANNOT_START_FOCUS);
    }

    if !parent_live(book, main) {
        // Focused before its accept, else a step on a held NPC never starts.
        hold_focus(world, player, focus.then_some(main));
        let accepted = accept_launched(world, player, row);
        if accepted.is_err() {
            hold_focus(world, player, None);
        }
        accepted?;
    }

    if let (Some((scene_id, point_id)), Some(uid)) = (row.trans_point(), notify::uid(world, player))
    {
        let dest = TransferDest::Point { scene_id, point_id };
        request(
            world,
            TransferPlayer { uid, dest, reason: TransferReason::Quest },
        );
    }

    if focus {
        set_focus(world, player, main, true);
    }

    Ok(())
}

fn accept_launched(world: &mut World, player: Entity, row: &QuickLaunchRow) -> Result<(), Retcode> {
    let quest = row.quest_id;
    let accepted = if row.skips_accept_conds {
        api::force_accept(world, player, quest, Gate::Honour)
    } else {
        api::accept(world, player, quest, AcceptSource::Cond)
    };
    accepted.map_err(|error| {
        debug!("quick launch of {quest} refused: {error:?}");
        Retcode::FAIL
    })?;

    if !started(world, player, quest) {
        debug!("quick launch of {quest} left it unstarted");
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// Sets the focus without telling the client.
fn hold_focus(world: &mut World, player: Entity, focus: Option<MainQuestId>) {
    if let Some(mut book) = world.get_mut::<QuestBook>(player) {
        book.focus = focus;
    }
}

/// False for a step its accept refused at the drain or its chapter keeps waiting.
fn started(world: &World, player: Entity, quest: QuestId) -> bool {
    world
        .get::<QuestBook>(player)
        .and_then(|book| book.quest(quest))
        .is_some_and(|live| live.state != QuestState::Unstarted)
}

pub(crate) fn on_quick_launch(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestQuickLaunchReq,
) -> wire::QuestQuickLaunchRsp {
    let launched = launch(
        world,
        ctx.player,
        QuestId(req.quest_id),
        req.is_enter_focus_mode,
    );

    wire::QuestQuickLaunchRsp {
        retcode: launched.err().unwrap_or(Retcode::SUCC).0,
        quest_id: req.quest_id,
        is_enter_focus_mode: req.is_enter_focus_mode,
        ..Default::default()
    }
}

/// Whether `main` may take the focus, from any main that has it.
pub(crate) fn can_focus(world: &World, player: Entity, main: MainQuestId) -> Result<(), Retcode> {
    if !is_open(world, player, OPEN_STATE_QUEST_FOCUS) {
        return Err(Retcode::QUEST_FOCUS_OPENSTATE_OFF);
    }

    if WorldFacts::of(world, player).in_mp() {
        return Err(Retcode::BAN_OPEARATE_FOCUS);
    }

    let book = world.get::<QuestBook>(player).ok_or(Retcode::FAIL)?;
    if !parent_live(book, main) {
        return Err(Retcode::PARENT_QUEST_NOT_EXIST);
    }

    if book.focus == Some(main) {
        return Err(Retcode::QUEST_IN_FOCUS_MODE);
    }

    Ok(())
}

/// The focus switch asks first: success opens the dialog naming the quests it would pause.
pub(crate) fn on_focus_check(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestFocusCheckReq,
) -> wire::QuestFocusCheckRsp {
    let main = MainQuestId(req.parent_quest_id);
    let checked = can_focus(world, ctx.player, main);

    let mut affected = mains_in_the_way(world, ctx.player, main);
    affected.extend(focused(world, ctx.player).filter(|&held| held != main));

    wire::QuestFocusCheckRsp {
        retcode: checked.err().unwrap_or(Retcode::SUCC).0,
        parent_quest_id: req.parent_quest_id,
        is_show_tip: req.is_show_tip,
        affected_parent_quest_id_list: affected.iter().map(|main| main.0).collect(),
        ..Default::default()
    }
}

/// The dialog's Enable. A main that had the focus loses it, as the dialog warned.
pub(crate) fn on_focus_start(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestFocusStartReq,
) -> wire::QuestFocusStartRsp {
    let main = MainQuestId(req.parent_quest_id);
    let started = can_focus(world, ctx.player, main);
    match started {
        Ok(()) => enter(world, ctx.player, main),
        Err(retcode) => debug!("{} cannot focus main {main}: {retcode}", ctx.uid),
    }

    wire::QuestFocusStartRsp {
        retcode: started.err().unwrap_or(Retcode::SUCC).0,
        parent_quest_id: req.parent_quest_id,
        ..Default::default()
    }
}

/// Focuses `main` and starts its steps that waited on an NPC or place.
pub(crate) fn enter(world: &mut World, player: Entity, main: MainQuestId) {
    let before = focused(world, player);
    set_focus(world, player, main, true);
    if let Some(before) = before {
        notify::send_parent_update(world, player, before);
    }

    let waiting: Vec<QuestId> = world
        .get::<QuestBook>(player)
        .into_iter()
        .flat_map(|book| book.quests())
        .filter(|live| live.main == main && live.state == QuestState::Unstarted)
        .map(|live| live.id)
        .collect();
    let starts = waiting.into_iter().map(|quest| QuestOp::Start { quest });
    ops::push_all(world, player, starts);
}

pub(crate) fn on_focus_quit(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestFocusQuitReq,
) -> wire::QuestFocusQuitRsp {
    let retcode = match focused(world, ctx.player) {
        Some(main) => {
            set_focus(world, ctx.player, main, false);
            Retcode::SUCC
        }
        None => Retcode::QUEST_NOT_IN_FOCUS_MODE,
    };

    wire::QuestFocusQuitRsp {
        retcode: retcode.0,
        reason: req.reason,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::open_state;
    use open_shen_types::{PointId, SceneId};

    use super::*;
    use crate::persist::{from_bin, to_bin};
    use crate::testing::{
        HIGH_QUEST, HOLDER_MAIN, HOLDER_QUEST, Harness, MAIN, NEXT, PLACE_WAITER,
        PLACE_WAITER_MAIN, PLAIN_LAUNCH_OPEN_STATE, QUEST, QUICK_LAUNCH_OPEN_STATE, REWIND,
        TestHandlers, UID, of,
    };

    fn open(harness: &mut Harness, id: u32) {
        open_state::set(&mut harness.world, harness.player, OpenStateId(id), 1);
        harness.settle();
    }

    fn launch(harness: &mut Harness, focus: bool) -> Retcode {
        launch_of(harness, QUEST, focus)
    }

    fn launch_of(harness: &mut Harness, quest: QuestId, focus: bool) -> Retcode {
        let req = wire::QuestQuickLaunchReq {
            quest_id: quest.0,
            is_enter_focus_mode: focus,
            ..Default::default()
        };
        let ctx = harness.ctx();
        let rsp = on_quick_launch(&mut harness.world, &ctx, req);
        harness.settle();

        Retcode(rsp.retcode)
    }

    fn quit(harness: &mut Harness) -> Retcode {
        let ctx = harness.ctx();
        let rsp = on_focus_quit(&mut harness.world, &ctx, wire::QuestFocusQuitReq::default());
        harness.settle();

        Retcode(rsp.retcode)
    }

    /// Both open states open and the focus entered on `MAIN`, packets dropped.
    fn focused_harness() -> Harness {
        let mut harness = Harness::new();
        open(&mut harness, QUICK_LAUNCH_OPEN_STATE);
        open(&mut harness, OPEN_STATE_QUEST_FOCUS.0);
        assert_eq!(launch(&mut harness, true), Retcode::SUCC);
        harness.sent();

        harness
    }

    fn launch_lists(harness: &mut Harness) -> Vec<Vec<u32>> {
        let sent = harness.sent();
        of::<wire::QuestQuickLaunchUpdateNotify>(&sent)
            .into_iter()
            .map(|notify| notify.quest_id_list)
            .collect()
    }

    fn focus_notifies(harness: &mut Harness) -> Vec<(bool, Vec<u32>)> {
        let sent = harness.sent();
        of::<wire::QuestFocusModeNotify>(&sent)
            .into_iter()
            .map(|notify| (notify.is_focus_mode, notify.focused_parent_quest_id_list))
            .collect()
    }

    fn check(harness: &mut Harness, main: MainQuestId) -> wire::QuestFocusCheckRsp {
        let ctx = harness.ctx();
        let req = wire::QuestFocusCheckReq {
            parent_quest_id: main.0,
            is_show_tip: true,
            ..Default::default()
        };

        on_focus_check(&mut harness.world, &ctx, req)
    }

    fn start(harness: &mut Harness, main: MainQuestId) -> Retcode {
        let ctx = harness.ctx();
        let req = wire::QuestFocusStartReq { parent_quest_id: main.0, ..Default::default() };
        let rsp = on_focus_start(&mut harness.world, &ctx, req);
        harness.settle();

        Retcode(rsp.retcode)
    }

    fn accept_as_gm(harness: &mut Harness, quest: QuestId) {
        let gate = Gate::Honour;
        harness.push(QuestOp::Accept { quest, source: AcceptSource::Gm, gate });
    }

    /// `PLACE_WAITER` waits on the place `HOLDER_QUEST` holds, focus open.
    fn waiting_harness() -> Harness {
        let mut harness = Harness::new();
        open(&mut harness, OPEN_STATE_QUEST_FOCUS.0);
        accept_as_gm(&mut harness, HOLDER_QUEST);
        accept_as_gm(&mut harness, PLACE_WAITER);
        harness.sent();

        harness
    }

    #[test]
    fn a_focus_check_names_the_quest_in_the_way_and_changes_nothing() {
        let mut harness = waiting_harness();

        let rsp = check(&mut harness, PLACE_WAITER_MAIN);

        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        assert_eq!(rsp.affected_parent_quest_id_list, vec![HOLDER_MAIN.0]);
        assert!(rsp.is_show_tip);
        assert_eq!(harness.book().focus, None);
    }

    #[test]
    fn a_focus_start_starts_the_step_that_waited_on_a_held_place() {
        let mut harness = waiting_harness();
        let state = |harness: &Harness| harness.book().quest(PLACE_WAITER).unwrap().state;
        assert_eq!(state(&harness), QuestState::Unstarted);

        assert_eq!(start(&mut harness, PLACE_WAITER_MAIN), Retcode::SUCC);

        assert_eq!(state(&harness), QuestState::Unfinished);
        assert_eq!(
            focus_notifies(&mut harness),
            vec![(true, vec![PLACE_WAITER_MAIN.0])]
        );
    }

    #[test]
    fn a_focus_start_takes_the_focus_from_another_main() {
        let mut harness = waiting_harness();
        start(&mut harness, HOLDER_MAIN);

        let warned = check(&mut harness, PLACE_WAITER_MAIN).affected_parent_quest_id_list;
        assert_eq!(start(&mut harness, PLACE_WAITER_MAIN), Retcode::SUCC);

        assert_eq!(warned, vec![HOLDER_MAIN.0]);
        assert_eq!(harness.book().focus, Some(PLACE_WAITER_MAIN));
    }

    #[test]
    fn a_focus_start_is_refused_when_closed_when_not_live_and_when_held() {
        let mut closed = Harness::with_live_quest();
        let mut harness = focused_harness();

        assert_eq!(start(&mut closed, MAIN), Retcode::QUEST_FOCUS_OPENSTATE_OFF);
        assert_eq!(start(&mut harness, MAIN), Retcode::QUEST_IN_FOCUS_MODE);
        assert_eq!(
            start(&mut harness, HOLDER_MAIN),
            Retcode::PARENT_QUEST_NOT_EXIST
        );
    }

    #[test]
    fn the_launch_list_holds_a_row_once_its_open_state_opens() {
        let mut harness = Harness::new();
        notify_all(&mut harness.world, harness.player);
        assert_eq!(launch_lists(&mut harness), vec![Vec::<u32>::new()]);

        open(&mut harness, QUICK_LAUNCH_OPEN_STATE);

        assert_eq!(launch_lists(&mut harness), vec![vec![QUEST.0]]);
    }

    #[test]
    fn a_finished_main_leaves_the_launch_list() {
        let mut harness = Harness::with_live_quest();
        open(&mut harness, QUICK_LAUNCH_OPEN_STATE);
        notify_all(&mut harness.world, harness.player);
        harness.sent();

        harness.push(QuestOp::Finish { quest: QUEST });
        harness.push(QuestOp::Finish { quest: NEXT });

        assert_eq!(launch_lists(&mut harness), vec![Vec::<u32>::new()]);
    }

    #[test]
    fn a_launch_with_its_open_state_closed_is_refused() {
        let mut harness = Harness::new();

        assert_eq!(
            launch(&mut harness, false),
            Retcode::QUEST_QUICK_LAUNCH_OPENSTATE_OFF
        );
        assert!(harness.book().quest(QUEST).is_none());
    }

    #[test]
    fn a_launch_accepts_its_quest_and_moves_the_player_to_its_point() {
        let mut harness = Harness::new();
        open(&mut harness, QUICK_LAUNCH_OPEN_STATE);

        assert_eq!(launch(&mut harness, false), Retcode::SUCC);

        let moved = TransferPlayer {
            uid: UID,
            dest: TransferDest::Point { scene_id: SceneId(3), point_id: PointId(1340) },
            reason: TransferReason::Quest,
        };
        assert!(harness.book().quest(QUEST).is_some());
        assert!(harness.intents().contains(&format!("{moved:?}")));
        assert_eq!(harness.book().focus, None);
    }

    #[test]
    fn a_focus_launch_with_the_focus_open_state_closed_is_refused() {
        let mut harness = Harness::new();
        open(&mut harness, QUICK_LAUNCH_OPEN_STATE);

        assert_eq!(
            launch(&mut harness, true),
            Retcode::QUEST_FOCUS_OPENSTATE_OFF
        );
        assert!(harness.book().quest(QUEST).is_none());
    }

    #[test]
    fn a_focus_launch_enters_focus_and_marks_the_parent() {
        let mut harness = Harness::new();
        open(&mut harness, QUICK_LAUNCH_OPEN_STATE);
        open(&mut harness, OPEN_STATE_QUEST_FOCUS.0);
        harness.sent();

        assert_eq!(launch(&mut harness, true), Retcode::SUCC);

        let sent = harness.sent();
        let focus = of::<wire::QuestFocusModeNotify>(&sent);
        let parents = of::<wire::FinishedParentQuestUpdateNotify>(&sent);
        assert_eq!(harness.book().focus, Some(MAIN));
        assert_eq!(focus[0].focused_parent_quest_id_list, vec![MAIN.0]);
        assert!(focus[0].is_focus_mode);
        assert!(parents.last().unwrap().parent_quest_list[0].is_focus_mode);
    }

    #[test]
    fn a_launch_of_a_row_without_the_skip_flag_honours_its_accept_conds() {
        let mut harness = Harness::new();
        open(&mut harness, PLAIN_LAUNCH_OPEN_STATE);
        harness.handlers(TestHandlers::Refuse);

        assert_eq!(launch_of(&mut harness, REWIND, false), Retcode::FAIL);
        assert!(harness.book().quest(REWIND).is_none());

        harness.handlers(TestHandlers::Accept);

        assert_eq!(launch_of(&mut harness, REWIND, false), Retcode::SUCC);
        assert!(harness.book().quest(REWIND).is_some());
    }

    #[test]
    fn a_focus_launch_of_a_row_without_the_skip_flag_is_refused() {
        let mut harness = Harness::new();
        open(&mut harness, PLAIN_LAUNCH_OPEN_STATE);
        open(&mut harness, OPEN_STATE_QUEST_FOCUS.0);

        assert_eq!(
            launch_of(&mut harness, REWIND, true),
            Retcode::PARENT_QUEST_CANNOT_START_FOCUS
        );
        assert!(harness.book().quest(REWIND).is_none());
        assert_eq!(harness.book().focus, None);
    }

    #[test]
    fn a_second_main_cannot_take_the_focus() {
        let mut harness = Harness::new();
        open(&mut harness, QUICK_LAUNCH_OPEN_STATE);
        open(&mut harness, OPEN_STATE_QUEST_FOCUS.0);
        let player = harness.player;
        harness.world.get_mut::<QuestBook>(player).unwrap().focus = Some(MainQuestId(902));

        assert_eq!(launch(&mut harness, true), Retcode::QUEST_IN_FOCUS_MODE);
        assert!(harness.book().quest(QUEST).is_none());
    }

    #[test]
    fn a_launch_of_another_main_is_refused_while_one_is_focused() {
        let mut harness = focused_harness();
        open(&mut harness, PLAIN_LAUNCH_OPEN_STATE);

        assert_eq!(
            launch_of(&mut harness, REWIND, false),
            Retcode::QUEST_IN_FOCUS_MODE
        );
        assert!(harness.book().quest(REWIND).is_none());
    }

    #[test]
    fn a_launch_is_refused_while_another_player_is_in_the_world() {
        let mut harness = Harness::new();
        open(&mut harness, QUICK_LAUNCH_OPEN_STATE);
        open(&mut harness, OPEN_STATE_QUEST_FOCUS.0);
        harness.set_players(2);

        assert_eq!(launch(&mut harness, true), Retcode::BAN_OPEARATE_FOCUS);
        assert!(harness.book().quest(QUEST).is_none());
    }

    #[test]
    fn a_launch_whose_step_cannot_start_answers_fail() {
        let mut harness = Harness::new();
        open(&mut harness, PLAIN_LAUNCH_OPEN_STATE);

        assert_eq!(launch_of(&mut harness, HIGH_QUEST, false), Retcode::FAIL);
        let state = harness.book().quest(HIGH_QUEST).map(|quest| quest.state);
        assert_eq!(state, Some(QuestState::Unstarted));
    }

    #[test]
    fn a_launch_of_a_quest_without_a_row_is_refused() {
        let mut harness = Harness::new();
        open(&mut harness, QUICK_LAUNCH_OPEN_STATE);

        assert_eq!(
            launch_of(&mut harness, NEXT, false),
            Retcode::QUEST_NOT_EXIST
        );
        assert!(harness.book().quest(NEXT).is_none());
    }

    #[test]
    fn a_launch_of_a_finished_main_answers_fail() {
        let mut harness = Harness::with_finished_parent();
        open(&mut harness, QUICK_LAUNCH_OPEN_STATE);

        assert_eq!(launch(&mut harness, false), Retcode::FAIL);
        assert!(harness.book().quest(QUEST).is_none());
    }

    #[test]
    fn a_launch_of_a_live_main_accepts_nothing_again() {
        let mut harness = Harness::with_live_quest();
        open(&mut harness, QUICK_LAUNCH_OPEN_STATE);
        harness.clear_events();

        assert_eq!(launch(&mut harness, false), Retcode::SUCC);
        assert!(harness.quest_states().is_empty());
    }

    #[test]
    fn quitting_leaves_the_focus_and_a_second_quit_is_refused() {
        let mut harness = focused_harness();

        assert_eq!(quit(&mut harness), Retcode::SUCC);
        assert_eq!(focus_notifies(&mut harness), vec![(false, Vec::new())]);
        assert_eq!(harness.book().focus, None);
        assert_eq!(quit(&mut harness), Retcode::QUEST_NOT_IN_FOCUS_MODE);
    }

    #[test]
    fn the_focused_main_finishing_ends_the_focus() {
        let mut harness = focused_harness();

        harness.push(QuestOp::Finish { quest: QUEST });
        harness.push(QuestOp::Finish { quest: NEXT });

        assert_eq!(harness.book().focus, None);
        assert_eq!(focus_notifies(&mut harness), vec![(false, Vec::new())]);
    }

    #[test]
    fn the_focused_main_failing_ends_the_focus() {
        let mut harness = focused_harness();

        harness.push(QuestOp::Fail { quest: QUEST });

        assert!(harness.book().parent(MAIN).is_none());
        assert_eq!(harness.book().focus, None);
    }

    #[test]
    fn cancelling_the_focused_main_ends_the_focus() {
        let mut harness = focused_harness();

        harness.push(QuestOp::CancelParent { main: MAIN });

        assert_eq!(harness.book().focus, None);
    }

    #[test]
    fn clearing_the_focused_main_ends_the_focus() {
        let mut harness = focused_harness();

        api::clear_parent(&mut harness.world, harness.player, MAIN).unwrap();
        harness.settle();

        assert_eq!(harness.book().focus, None);
    }

    #[test]
    fn a_restart_whose_accepts_are_refused_ends_the_focus() {
        let mut harness = focused_harness();
        harness.handlers(TestHandlers::Refuse);

        api::restart_parent(&mut harness.world, harness.player, MAIN).unwrap();
        harness.settle();

        assert!(harness.book().parent(MAIN).is_none());
        assert_eq!(harness.book().focus, None);
        assert_eq!(focus_notifies(&mut harness), vec![(false, Vec::new())]);
    }

    #[test]
    fn a_restart_that_accepts_again_keeps_the_focus() {
        let mut harness = focused_harness();

        api::restart_parent(&mut harness.world, harness.player, MAIN).unwrap();
        harness.settle();

        assert!(harness.book().quest(QUEST).is_some());
        assert_eq!(harness.book().focus, Some(MAIN));
    }

    #[test]
    fn a_login_drops_a_saved_focus_whose_main_is_not_live() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness.world.get_mut::<QuestBook>(player).unwrap().focus = Some(MainQuestId(902));

        harness.login();
        notify_all(&mut harness.world, player);

        assert_eq!(harness.book().focus, None);
        assert!(focus_notifies(&mut harness).is_empty());
    }

    #[test]
    fn the_login_burst_carries_a_saved_focus() {
        let mut harness = focused_harness();

        notify_all(&mut harness.world, harness.player);

        assert_eq!(focus_notifies(&mut harness), vec![(true, vec![MAIN.0])]);
    }

    #[test]
    fn a_relog_keeps_a_launched_step_whose_accept_conds_do_not_hold() {
        let mut harness = focused_harness();
        harness.handlers(TestHandlers::Refuse);
        let saved = to_bin(harness.book());
        let book = from_bin(saved, harness.data().quest()).unwrap();
        harness.world.entity_mut(harness.player).insert(book);

        harness.login();

        let state = harness.book().quest(QUEST).map(|quest| quest.state);
        assert_eq!(state, Some(QuestState::Unfinished));
        assert_eq!(harness.book().focus, Some(MAIN));
    }
}
