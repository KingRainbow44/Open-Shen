//! NPC talks after official `PlayerTalkComp`: finished talks, first-met NPCs and the talk execs.

use std::collections::BTreeSet;
use std::str::FromStr;

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::{QuestCond, QuestCondType, QuestContent, TalkExec, TalkExecType};
use open_shen_types::{MainQuestId, Retcode, TalkId};
use tracing::{debug, warn};

use crate::cond::CondCx;
use crate::content::{ContentCx, ContentEvent, Step, first_is};
use crate::event::TalkFinished;
use crate::exec::ExecError;
use crate::handler::{Needs, Provenance};
use crate::notify::{audience, uid};
use crate::reads::WorldReads;
use crate::tables;
use crate::trigger::{accept_by_cond, update};
use crate::vars::{
    VarOp, VarWrite, parent_var, quest_global_var, set_global_var, write_quest_vars,
};

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct TalkBook {
    /// Only `TALK_EXEC_SAVE_TALK_ID` adds one, as official.
    pub(crate) finished: BTreeSet<TalkId>,
    /// `NpcFirstMetExcelConfigData` ids, not NPC ids.
    pub(crate) met_npcs: BTreeSet<u32>,
    /// Not saved: the talk whose finish is running, read by the `COMPLETE_TALK` cond.
    pub(crate) current: Option<TalkId>,
}

pub struct TalkCx<'w> {
    pub world: &'w mut World,
    pub player: Entity,
    pub talk: TalkId,
}

pub struct TalkExecHandler {
    pub kind: TalkExecType,
    pub needs: Needs,
    pub provenance: Provenance,
    pub run: fn(&mut TalkCx, &TalkExec) -> Result<(), ExecError>,
}

const fn official(
    kind: TalkExecType,
    run: fn(&mut TalkCx, &TalkExec) -> Result<(), ExecError>,
) -> TalkExecHandler {
    TalkExecHandler {
        kind,
        needs: Needs::Core,
        provenance: Provenance::Official,
        run,
    }
}

/// Sorted by kind, the enum's declaration order; a test keeps it so.
pub(crate) static TALK_EXECS: &[TalkExecHandler] = &[
    official(TalkExecType::SetQuestVar, set_quest_var),
    official(TalkExecType::IncQuestVar, inc_quest_var),
    official(TalkExecType::DecQuestVar, dec_quest_var),
    official(TalkExecType::SetQuestGlobalVar, set_quest_global_var),
    official(TalkExecType::IncQuestGlobalVar, inc_quest_global_var),
    official(TalkExecType::DecQuestGlobalVar, dec_quest_global_var),
    official(TalkExecType::SaveTalkId, save_talk_id),
];

pub fn talk_exec_handler(kind: TalkExecType) -> Option<&'static TalkExecHandler> {
    let index = TALK_EXECS
        .binary_search_by(|handler| handler.kind.cmp(&kind))
        .ok()?;
    Some(&TALK_EXECS[index])
}

/// Official `PlayerTalkComp::onTalk`; a failed talk keeps `current` set, as official does.
pub fn on_talk(world: &mut World, player: Entity, talk: TalkId) -> Result<(), Retcode> {
    let data = tables(world);
    let row = data.quest().talk.talks.get(talk).ok_or(Retcode::FAIL)?;
    let mut book = world.get_mut::<TalkBook>(player).ok_or(Retcode::FAIL)?;
    book.current = Some(talk);

    let mut cx = TalkCx {
        world,
        player,
        talk,
    };
    for (index, exec) in row.finish_exec.iter().enumerate() {
        let Some(handler) = exec.kind.known().and_then(talk_exec_handler) else {
            debug!(
                "talk {talk}: exec {index} {:?} has no handler, skipped",
                exec.kind
            );
            continue;
        };
        if let Err(error) = (handler.run)(&mut cx, exec) {
            warn!(
                "talk {talk}: exec {index} {:?} failed: {error}",
                handler.kind
            );
            return Err(Retcode::FAIL);
        }
    }

    accept_by_cond(world, player, QuestCondType::CompleteTalk, None);
    update(world, player, ContentEvent::Talk { talk });
    if let Some(uid) = uid(world, player) {
        emit(world, TalkFinished { uid, talk_id: talk });
    }
    if let Some(mut book) = world.get_mut::<TalkBook>(player) {
        book.current = None;
    }
    Ok(())
}

pub fn is_talk_finished(world: &World, player: Entity, talk: TalkId) -> bool {
    world
        .get::<TalkBook>(player)
        .is_some_and(|book| book.finished.contains(&talk))
}

/// Official `NpcHandler::onNpcTalkReq`: no NPC entity or distance check, only a scene.
pub(crate) fn on_npc_talk(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::NpcTalkReq,
) -> wire::NpcTalkRsp {
    let in_scene = (WorldReads::of(world).location)(world, ctx.player).is_some();
    let talked = if in_scene {
        on_talk(world, ctx.player, TalkId(req.talk_id))
    } else {
        Err(Retcode::FAIL)
    };

    wire::NpcTalkRsp {
        retcode: talked.err().unwrap_or(Retcode::SUCC).0,
        entity_id: req.entity_id,
        cur_talk_id: req.talk_id,
        npc_entity_id: req.npc_entity_id,
        ..Default::default()
    }
}

/// Official `checkCond` for `QUEST_COND_COMPLETE_TALK`: the talk being finished right now.
pub(crate) fn complete_talk_cond(cx: &CondCx, cond: &QuestCond) -> bool {
    let current = cx
        .world
        .get::<TalkBook>(cx.player)
        .and_then(|book| book.current);
    current.is_some_and(|talk| cond.params.first() == Some(&i64::from(talk.0)))
}

pub(crate) fn complete_talk(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::Talk { talk } = *event else {
        return None;
    };
    first_is(content, talk.0).then_some(Step::Add(1))
}

/// 7.2 lists the talks in `param_str`: `"201753,201754,202201"`.
pub(crate) fn complete_any_talk(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::Talk { talk } = *event else {
        return None;
    };
    let listed = content
        .param_str
        .split(',')
        .any(|piece| piece.trim().parse() == Ok(talk.0));
    listed.then_some(Step::Add(1))
}

/// Official `notifyAllData`: first-met NPCs, then finished talks.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = uid(world, player) else {
        return;
    };
    let Some(book) = world.get::<TalkBook>(player) else {
        return;
    };
    let met = wire::MetNpcIdListNotify {
        npc_first_met_id_list: book.met_npcs.iter().copied().collect(),
        ..Default::default()
    };
    let finished = finished_notify(book);

    send(world, Recipient::Player(uid), met);
    send(world, Recipient::Player(uid), finished);
}

fn finished_notify(book: &TalkBook) -> wire::FinishedTalkIdListNotify {
    wire::FinishedTalkIdListNotify {
        finished_talk_id_list: book.finished.iter().map(|talk| talk.0).collect(),
        ..Default::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Set,
    Inc,
    Dec,
}

impl Change {
    fn apply(self, held: i32, value: i32) -> i32 {
        match self {
            Self::Set => value,
            Self::Inc => held.wrapping_add(value),
            Self::Dec => held.wrapping_sub(value),
        }
    }
}

fn set_quest_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    quest_var(cx, exec, Change::Set)
}

fn inc_quest_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    quest_var(cx, exec, Change::Inc)
}

fn dec_quest_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    quest_var(cx, exec, Change::Dec)
}

/// Index, value, parent: the parent must be live, the write's own refusal is ignored as official.
fn quest_var(cx: &mut TalkCx, exec: &TalkExec, change: Change) -> Result<(), ExecError> {
    let index: u32 = param(&exec.params, 0, "a quest var index")?;
    let value = param(&exec.params, 1, "a value")?;
    let main = MainQuestId(param(&exec.params, 2, "a main quest id")?);
    let held = parent_var(cx.world, cx.player, main, i64::from(index));
    let held = held.ok_or(ExecError::Refused(Retcode::FAIL))?;

    let write = VarWrite {
        index: index as usize,
        value: change.apply(held, value),
        op: VarOp::Set,
    };
    if let Err(code) = write_quest_vars(cx.world, cx.player, main, &[write]) {
        debug!(
            "talk {}: quest var {index} of {main} refused: {code:?}",
            cx.talk
        );
    }
    Ok(())
}

fn set_quest_global_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    global_var(cx, exec, Change::Set)
}

fn inc_quest_global_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    global_var(cx, exec, Change::Inc)
}

fn dec_quest_global_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    global_var(cx, exec, Change::Dec)
}

fn global_var(cx: &mut TalkCx, exec: &TalkExec, change: Change) -> Result<(), ExecError> {
    let key = param(&exec.params, 0, "a global var key")?;
    let value = param(&exec.params, 1, "a value")?;

    let held = quest_global_var(cx.world, cx.player, key);
    set_global_var(cx.world, cx.player, key, change.apply(held, value));
    Ok(())
}

/// A talk the pack lacks fails; a new id sends the whole finished list, as official.
fn save_talk_id(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    let talk = TalkId(param(&exec.params, 0, "a talk id")?);
    if !tables(cx.world).quest().talk.talks.contains(talk) {
        return Err(ExecError::Refused(Retcode::FAIL));
    }

    let mut book = cx.world.get_mut::<TalkBook>(cx.player);
    let book = book.as_mut().ok_or(ExecError::Refused(Retcode::FAIL))?;
    if !book.finished.insert(talk) {
        return Ok(());
    }
    let notify = finished_notify(book);
    if let Some(uid) = audience(cx.world, cx.player) {
        send(cx.world, Recipient::Player(uid), notify);
    }
    Ok(())
}

/// Official `strToNum`: blank reads 0, padding or junk is refused.
pub(crate) fn param<T: FromStr + Default>(
    params: &[Box<str>],
    index: usize,
    want: &'static str,
) -> Result<T, ExecError> {
    let bad = |raw: &str| ExecError::BadParam {
        index,
        raw: raw.into(),
        want,
    };
    let raw = params.get(index).ok_or_else(|| bad(""))?;
    if raw.trim().is_empty() {
        return Ok(T::default());
    }
    raw.parse().map_err(|_| bad(raw))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{QuestContentType, TypeName};
    use open_shen_types::{QuestId, SceneId, Vec3};

    use super::*;
    use crate::api::state;
    use crate::cond::CONDS;
    use crate::content::CONTENTS;
    use crate::gate::{BlockReason, Gate, HandlerKind, Startability, startability_with};
    use crate::handler::{Handlers, is_sorted_without_repeats};
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{
        Harness, MAIN, QUEST, TALK_ANY, TALK_BAD, TALK_BLOCKED_MAIN, TALK_FINISH, TALK_NEXT,
        TALK_QUEST_VAR, TALK_SAVE, TALK_SKIP, TALK_STEP, TALK_WAITED, TALKED_INTO, kinds, of,
        test_tables,
    };
    use crate::vars::{quest_global_var, quest_var};

    fn in_scene(harness: &mut Harness) {
        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(3), Vec3::default())),
            ..WorldReads::default()
        });
    }

    fn with_talk_handlers(harness: &mut Harness) {
        let handlers = Handlers {
            conds: CONDS,
            contents: CONTENTS,
            ..*harness.world.resource::<Handlers>()
        };
        harness.world.insert_resource(handlers);
    }

    fn talk(harness: &mut Harness, talk: TalkId) -> Result<(), Retcode> {
        let result = on_talk(&mut harness.world, harness.player, talk);
        harness.settle();
        result
    }

    fn current(harness: &Harness) -> Option<TalkId> {
        harness
            .world
            .get::<TalkBook>(harness.player)
            .unwrap()
            .current
    }

    #[test]
    fn the_talk_exec_table_is_sorted_by_kind_without_repeats() {
        assert!(is_sorted_without_repeats(TALK_EXECS, |handler| handler.kind));
    }

    #[test]
    fn a_talk_runs_its_finish_execs_in_data_order() {
        let mut harness = Harness::with_live_quest();

        talk(&mut harness, TALK_SAVE).unwrap();
        talk(&mut harness, TALK_QUEST_VAR).unwrap();

        assert_eq!(quest_global_var(&harness.world, harness.player, 9001), 3);
        assert_eq!(quest_var(&harness.world, harness.player, MAIN, 1), Some(7));
        assert_eq!(current(&harness), None);
    }

    #[test]
    fn a_failing_talk_exec_stops_the_talk_and_leaves_it_current() {
        let mut harness = Harness::with_live_quest();

        let refused = talk(&mut harness, TALK_BAD);

        assert_eq!(refused, Err(Retcode::FAIL));
        assert_eq!(quest_global_var(&harness.world, harness.player, 9001), 4);
        assert_eq!(current(&harness), Some(TALK_BAD));
    }

    #[test]
    fn a_talk_exec_with_no_handler_is_skipped() {
        let mut harness = Harness::new();

        talk(&mut harness, TALK_SKIP).unwrap();

        assert_eq!(quest_global_var(&harness.world, harness.player, 9001), 6);
    }

    #[test]
    fn only_save_talk_id_marks_a_talk_finished() {
        let mut harness = Harness::new();

        talk(&mut harness, TALK_SKIP).unwrap();
        assert!(!is_talk_finished(&harness.world, harness.player, TALK_SKIP));
        harness.sent();
        talk(&mut harness, TALK_SAVE).unwrap();

        assert!(is_talk_finished(&harness.world, harness.player, TALK_SAVE));
        let sent: Vec<wire::FinishedTalkIdListNotify> = of(&harness.sent());
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].finished_talk_id_list, [TALK_SAVE.0]);
    }

    #[test]
    fn a_talk_is_not_refused_for_its_begin_conditions() {
        let mut harness = Harness::new();

        assert_eq!(talk(&mut harness, TALK_FINISH), Ok(()));
    }

    #[test]
    fn an_unknown_talk_is_refused_and_changes_nothing() {
        let mut harness = Harness::new();

        let refused = talk(&mut harness, TalkId(4242));

        assert_eq!(refused, Err(Retcode::FAIL));
        assert_eq!(current(&harness), None);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_talk_finishes_the_step_waiting_on_it_and_then_any_listed_talk_counts() {
        let mut harness = Harness::new();
        with_talk_handlers(&mut harness);
        harness.push(QuestOp::Accept {
            quest: TALK_STEP,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });

        talk(&mut harness, TALK_FINISH).unwrap();
        assert_eq!(
            state(&harness.world, harness.player, TALK_STEP),
            QuestState::Finished
        );
        talk(&mut harness, TALK_ANY).unwrap();

        assert_eq!(
            state(&harness.world, harness.player, TALK_NEXT),
            QuestState::Finished
        );
    }

    #[test]
    fn a_talk_accepts_the_quest_waiting_on_it_only_while_it_runs() {
        let mut harness = Harness::new();
        with_talk_handlers(&mut harness);
        let cx = CondCx {
            world: &harness.world,
            player: harness.player,
            main: MAIN,
        };
        let waited = QuestCond {
            kind: TypeName::Known(QuestCondType::CompleteTalk),
            params: vec![i64::from(TALK_WAITED.0)],
            ..QuestCond::default()
        };
        assert!(!complete_talk_cond(&cx, &waited));

        talk(&mut harness, TALK_WAITED).unwrap();

        assert_eq!(
            state(&harness.world, harness.player, TALKED_INTO),
            QuestState::Unfinished
        );
        assert_eq!(
            state(&harness.world, harness.player, QUEST),
            QuestState::None
        );
    }

    #[test]
    fn complete_any_talk_reads_its_param_str_list() {
        let harness = Harness::new();
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QuestId(1),
            main: MAIN,
            start_game_minutes: 0,
        };
        let any = QuestContent {
            kind: TypeName::Known(QuestContentType::CompleteAnyTalk),
            param_str: "7, 91312".into(),
            ..QuestContent::default()
        };
        let event = |talk| ContentEvent::Talk { talk: TalkId(talk) };

        assert_eq!(
            complete_any_talk(&cx, &any, &event(91312)),
            Some(Step::Add(1))
        );
        assert_eq!(complete_any_talk(&cx, &any, &event(8)), None);
    }

    #[test]
    fn npc_talk_answers_after_the_quest_notifies_it_caused() {
        let mut harness = Harness::new();
        with_talk_handlers(&mut harness);
        in_scene(&mut harness);
        harness.push(QuestOp::Accept {
            quest: TALK_STEP,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });
        harness.sent();
        let req = wire::NpcTalkReq {
            entity_id: 7,
            talk_id: TALK_FINISH.0,
            npc_entity_id: 9,
            ..Default::default()
        };

        let ctx = harness.ctx();
        let rsp = on_npc_talk(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(
            (rsp.entity_id, rsp.cur_talk_id, rsp.npc_entity_id),
            (7, TALK_FINISH.0, 9)
        );
        let sent = harness.sent();
        let updates: Vec<wire::QuestListUpdateNotify> = of(&sent);
        assert!(!updates.is_empty(), "{:?}", kinds(&sent));
    }

    #[test]
    fn npc_talk_outside_a_scene_is_refused() {
        let mut harness = Harness::new();
        let req = wire::NpcTalkReq {
            talk_id: TALK_FINISH.0,
            ..Default::default()
        };

        let ctx = harness.ctx();
        let rsp = on_npc_talk(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(rsp.cur_talk_id, TALK_FINISH.0);
    }

    #[test]
    fn the_login_burst_sends_met_npcs_then_finished_talks() {
        let mut harness = Harness::new();
        let mut book = harness.world.get_mut::<TalkBook>(harness.player).unwrap();
        book.met_npcs.insert(2);
        book.finished.insert(TALK_SAVE);

        notify_all(&mut harness.world, harness.player);

        let sent = harness.sent();
        assert_eq!(sent.len(), 2);
        let met: wire::MetNpcIdListNotify = sent[0].clone().try_into().unwrap();
        let finished: wire::FinishedTalkIdListNotify = sent[1].clone().try_into().unwrap();
        assert_eq!(met.npc_first_met_id_list, [2]);
        assert_eq!(finished.finished_talk_id_list, [TALK_SAVE.0]);
    }

    #[test]
    fn a_blank_param_reads_zero_and_a_padded_missing_or_bad_one_fails() {
        let params: Vec<Box<str>> = vec!["12".into(), "".into(), " 12".into(), "x".into()];

        assert_eq!(param::<u32>(&params, 0, "a talk id").unwrap(), 12);
        assert_eq!(param::<u32>(&params, 1, "a talk id").unwrap(), 0);
        assert!(param::<u32>(&params, 2, "a talk id").is_err());
        assert!(param::<u32>(&params, 3, "a talk id").is_err());
        assert!(param::<u32>(&params, 4, "a talk id").is_err());
        assert!(param::<i32>(&["-3".into()], 0, "a value").unwrap() == -3);
    }

    #[test]
    fn a_talk_exec_with_no_handler_blocks_the_main_that_owns_the_talk() {
        let blocked = startability_with(&test_tables(), TALK_BLOCKED_MAIN, &[], &Handlers::BUILT);

        let later = BlockReason::UnknownTypeName("TALK_EXEC_LATER".into());
        let transfer = BlockReason::Unsupported(HandlerKind::TalkExec(TalkExecType::Transfer));
        assert_eq!(blocked, Startability::Blocked(vec![later, transfer]));
    }
}
