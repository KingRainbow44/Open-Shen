//! NPC talks after official `PlayerTalkComp`: finished talks, first-met NPCs and the talk execs.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::open_state::{self, OpenStateId};
use open_shen_proto::game as wire;
use open_shen_resources::{QuestCond, QuestCondType, QuestContent, TalkExec, TalkExecType};
use open_shen_types::{ConfigId, EntityId, GroupId, MainQuestId, NpcId, QuestId, Retcode, TalkId};
use tracing::{debug, warn};

use crate::cond::CondCx;
use crate::content::{ContentCx, ContentEvent, Step, first_is};
use crate::daily;
use crate::event::TalkFinished;
use crate::exec::{
    ExecError, ExecParams, change_global_var, request_game_time, scene_point, unlock_events_item_of,
};
use crate::exec_state::exec_state;
use crate::handler::{Needs, Provenance};
use crate::intent::{NotifyGroupLua, QuestLuaEvent, SetGadgetTalkState, TransferToScenePoint};
use crate::notify::{audience, uid};
use crate::reads::WorldReads;
use crate::state::{QuestBook, QuestState};
use crate::tables;
use crate::trigger::{accept_by_cond, update};
use crate::vars::{VarOp, VarWrite, parent_var, write_quest_vars};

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
    /// The `NpcTalkReq`'s `entity_id`: the NPC or gadget talked to.
    pub entity: EntityId,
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

const fn recovered(
    kind: TalkExecType,
    run: fn(&mut TalkCx, &TalkExec) -> Result<(), ExecError>,
) -> TalkExecHandler {
    TalkExecHandler {
        kind,
        needs: Needs::Core,
        provenance: Provenance::Recovered,
        run,
    }
}

/// Sorted by kind, the enum's declaration order; a test keeps it so.
pub(crate) static TALK_EXECS: &[TalkExecHandler] = &[
    official(TalkExecType::SetGadgetState, set_gadget_state),
    official(TalkExecType::SetGameTime, set_game_time),
    official(TalkExecType::NotifyGroupLua, notify_group_lua),
    official(TalkExecType::SetDailyTaskVar, daily::talk_set_var),
    official(TalkExecType::IncDailyTaskVar, daily::talk_inc_var),
    official(TalkExecType::DecDailyTaskVar, daily::talk_dec_var),
    official(TalkExecType::SetQuestVar, set_quest_var),
    official(TalkExecType::IncQuestVar, inc_quest_var),
    official(TalkExecType::DecQuestVar, dec_quest_var),
    official(TalkExecType::SetQuestGlobalVar, set_quest_global_var),
    official(TalkExecType::IncQuestGlobalVar, inc_quest_global_var),
    official(TalkExecType::DecQuestGlobalVar, dec_quest_global_var),
    official(TalkExecType::TransSceneDummyPoint, trans_scene_dummy_point),
    official(TalkExecType::SaveTalkId, save_talk_id),
    official(TalkExecType::Transfer, transfer),
    recovered(
        TalkExecType::NotifyGroupLuaTalkFinish,
        notify_group_lua_talk_finish,
    ),
    recovered(TalkExecType::FinishAnecdote, finish_anecdote),
    recovered(TalkExecType::UnlockEventsItem, unlock_events_item),
    recovered(TalkExecType::ChangeOpenstate, change_openstate),
    recovered(TalkExecType::ChangeWeaponMode, change_weapon_mode),
];

pub fn talk_exec_handler(kind: TalkExecType) -> Option<&'static TalkExecHandler> {
    let index = TALK_EXECS
        .binary_search_by(|handler| handler.kind.cmp(&kind))
        .ok()?;
    Some(&TALK_EXECS[index])
}

/// Official `PlayerTalkComp::onTalk`; a failed talk keeps `current` set, as official does.
pub fn on_talk(
    world: &mut World,
    player: Entity,
    entity: EntityId,
    talk: TalkId,
) -> Result<(), Retcode> {
    let data = tables(world);
    let row = data.quest().talk.talks.get(talk).ok_or(Retcode::FAIL)?;
    let mut book = world.get_mut::<TalkBook>(player).ok_or(Retcode::FAIL)?;
    book.current = Some(talk);

    let mut cx = TalkCx {
        world,
        player,
        entity,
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

/// Official `NpcHandler::onNpcTalkReq`: no NPC entity or distance check, a scene and the avatar.
pub(crate) fn on_npc_talk(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::NpcTalkReq,
) -> wire::NpcTalkRsp {
    let reads = WorldReads::of(world);
    let talked = if (reads.cur_scene)(world, ctx.player).is_none() {
        Err(Retcode::FAIL)
    } else if !(reads.cur_avatar_on_scene)(world, ctx.player) {
        Err(Retcode::AVATAR_NOT_ON_SCENE)
    } else {
        let entity = EntityId::from_raw(req.entity_id);
        on_talk(world, ctx.player, entity, TalkId(req.talk_id))
    };

    wire::NpcTalkRsp {
        retcode: talked.err().unwrap_or(Retcode::SUCC).0,
        entity_id: req.entity_id,
        cur_talk_id: req.talk_id,
        npc_entity_id: req.npc_entity_id,
        ..Default::default()
    }
}

/// Official `onMeetNpcReq` and `tryAddFisrtMetNpc`: an NPC's first meeting is recorded once.
pub(crate) fn on_meet_npc(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::MeetNpcReq,
) -> wire::MeetNpcRsp {
    let data = world.resource::<GameData>().0.clone();
    let Some(npc) = data.npc().npcs.get(NpcId(req.npc_id)) else {
        debug!("{} met npc {}, which has no row", ctx.uid, req.npc_id);
        return wire::MeetNpcRsp {
            retcode: Retcode::NOT_FOUND_CONFIG.0,
            ..Default::default()
        };
    };

    let first_met_id = npc.first_met_id;
    let book = world.get_mut::<TalkBook>(ctx.player);
    let added =
        first_met_id != 0 && book.is_some_and(|mut book| book.met_npcs.insert(first_met_id));
    let retcode = if added { Retcode::SUCC } else { Retcode::FAIL };

    wire::MeetNpcRsp {
        retcode: retcode.0,
        npc_first_met_id: first_met_id,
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

/// Param 0 is the state; the talked-to gadget must be the row's `extraLoadMarkId` pair.
fn set_gadget_state(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    let state = ExecParams::new(&exec.params).u32(0)?;
    let uid = uid(cx.world, cx.player).ok_or(ExecError::Refused(Retcode::FAIL))?;
    let reads = WorldReads::of(cx.world);
    let talked = (reads.talk_gadget)(cx.world, cx.player, cx.entity);
    let (group_id, config_id) = talked.ok_or(ExecError::Refused(Retcode::FAIL))?;

    let data = tables(cx.world);
    let row = data.quest().talk.talks.get(cx.talk);
    let marks = row.map_or(&[][..], |row| &row.extra_load_mark_id[..]);
    let [config, group, ..] = *marks else {
        return Err(ExecError::Refused(Retcode::FAIL));
    };
    if (ConfigId(config), GroupId(group)) != (config_id, group_id) {
        return Err(ExecError::Refused(Retcode::FAIL));
    }

    let set = SetGadgetTalkState {
        uid,
        entity_id: cx.entity,
        talk: cx.talk,
        state,
    };
    request(cx.world, set);

    // Official sets the state first, then fails on the missing owner group.
    if group_id == GroupId(0) {
        return Err(ExecError::Refused(Retcode::FAIL));
    }
    Ok(())
}

/// Official 3.4 has no case for it, so its `default:` skips the exec and the talk goes on.
fn transfer(_: &mut TalkCx, _: &TalkExec) -> Result<(), ExecError> {
    Ok(())
}

/// Open state, then 0 or 1, as the quest exec `SET_OPEN_STATE`.
fn change_openstate(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    let params = ExecParams::new(&exec.params);
    let id = OpenStateId(params.u32(0)?);
    let value = u32::from(params.flag(1)?);

    open_state::set(cx.world, cx.player, id, value);
    Ok(())
}

/// `["100001"]`, an `AnecdoteExcelConfigData` id, recorded finished and sent to the client.
fn finish_anecdote(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    let anecdote = ExecParams::new(&exec.params).u32(0);
    if let Some(anecdote) = or_skip(cx.talk, exec, anecdote) {
        crate::anecdote::finish(cx.world, cx.player, anecdote);
    }
    Ok(())
}

/// `["4001", "10105"]`, as the quest exec of the same name.
fn unlock_events_item(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    let unlocked = unlock_events_item_of(cx.world, cx.player, ExecParams::new(&exec.params));
    or_skip(cx.talk, exec, unlocked);
    Ok(())
}

/// `["11428", "1"]`: a weapon id and its mode, 0 the default.
fn change_weapon_mode(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    let params = ExecParams::new(&exec.params);
    let parsed = params
        .u32(0)
        .and_then(|weapon| params.u32(1).map(|mode| (weapon, mode)));
    let Some((weapon, mode)) = or_skip(cx.talk, exec, parsed) else {
        return Ok(());
    };

    let mut state = exec_state(cx.world, cx.player);
    if mode == 0 {
        state.weapon_modes.remove(&weapon);
    } else {
        state.weapon_modes.insert(weapon, mode);
    }

    Ok(())
}

/// The record-only execs log a bad row and let the talk finish, as nothing reads what they keep.
fn or_skip<T>(talk: TalkId, exec: &TalkExec, parsed: Result<T, ExecError>) -> Option<T> {
    parsed
        .inspect_err(|error| warn!("talk {talk}: {:?} skipped: {error}", exec.kind))
        .ok()
}

fn set_game_time(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    let uid = uid(cx.world, cx.player).ok_or(ExecError::Refused(Retcode::FAIL))?;
    request_game_time(cx.world, uid, ExecParams::new(&exec.params))
}

/// Param 0 is a quest, each group's scene comes from the scripts, an unreachable one fails.
fn notify_group_lua(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    let params = ExecParams::new(&exec.params);
    let quest = QuestId(params.u32(0)?);
    let groups = params.trimmed_list(1, &[','])?;
    let refused = ExecError::Refused(Retcode::FAIL);
    let uid = uid(cx.world, cx.player).ok_or(refused)?;

    let book = cx.world.get::<QuestBook>(cx.player);
    let state = book
        .and_then(|book| book.quest(quest))
        .map(|held| held.state);
    let event = match state {
        None => return Ok(()),
        Some(QuestState::Unfinished) => QuestLuaEvent::Started,
        Some(QuestState::Finished) => QuestLuaEvent::Finished,
        Some(QuestState::Failed) => QuestLuaEvent::Failed,
        Some(_) => return Err(ExecError::Refused(Retcode::FAIL)),
    };

    let reads = WorldReads::of(cx.world);
    for group in groups {
        let group_id = GroupId(group);
        let scene_id = (reads.group_scene)(cx.world, group_id);
        let scene_id = scene_id.ok_or(ExecError::Refused(Retcode::FAIL))?;
        if !(reads.reaches_group)(cx.world, uid, scene_id, group_id) {
            return Err(ExecError::Refused(Retcode::FAIL));
        }
        let notify = NotifyGroupLua {
            uid,
            scene_id,
            group_id,
            quest,
            event,
        };
        request(cx.world, notify);
    }
    Ok(())
}

/// Assumed: each group hears `NOTIFY_GROUP_LUA`'s finish event with the talk id for the quest.
fn notify_group_lua_talk_finish(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    let groups = ExecParams::new(&exec.params).trimmed_list(0, &[','])?;
    let uid = uid(cx.world, cx.player).ok_or(ExecError::Refused(Retcode::FAIL))?;
    let reads = WorldReads::of(cx.world);
    let talk = cx.talk;

    for group in groups {
        let group_id = GroupId(group);
        // Many 7.2 groups these name are in no pack script; a failed talk would stall its main.
        let Some(scene_id) = (reads.group_scene)(cx.world, group_id) else {
            debug!("talk {talk}: group {group_id} has no scene, not told");
            continue;
        };
        if !(reads.reaches_group)(cx.world, uid, scene_id, group_id) {
            debug!("talk {talk}: group {group_id} is out of reach, not told");
            continue;
        }
        let notify = NotifyGroupLua {
            uid,
            scene_id,
            group_id,
            quest: QuestId(talk.0),
            event: QuestLuaEvent::Finished,
        };
        request(cx.world, notify);
    }
    Ok(())
}

/// `params[1]` names a dummy point of scene `params[0]`, or places one as 7.2 mostly does.
fn trans_scene_dummy_point(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    let params = ExecParams::new(&exec.params);
    let (scene_id, point) = scene_point(cx.world, params, 0, 1)?;
    let uid = uid(cx.world, cx.player).ok_or(ExecError::Refused(Retcode::FAIL))?;
    let reads = WorldReads::of(cx.world);

    if !(reads.own_world)(cx.world, uid) {
        return Err(ExecError::Refused(Retcode::FAIL));
    }

    let transfer = TransferToScenePoint {
        uid,
        scene_id,
        point,
    };
    request(cx.world, transfer);

    Ok(())
}

fn set_quest_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    quest_var(cx, exec, |_, value| value)
}

fn inc_quest_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    quest_var(cx, exec, i32::wrapping_add)
}

fn dec_quest_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    quest_var(cx, exec, i32::wrapping_sub)
}

/// Index, value, parent: the parent must be live, the write's own refusal is ignored as official.
fn quest_var(
    cx: &mut TalkCx,
    exec: &TalkExec,
    compute: fn(i32, i32) -> i32,
) -> Result<(), ExecError> {
    let params = ExecParams::new(&exec.params);
    let (index, value) = (params.u32(0)?, params.i32(1)?);
    let main = MainQuestId(params.u32(2)?);
    let held = parent_var(cx.world, cx.player, main, i64::from(index));
    let held = held.ok_or(ExecError::Refused(Retcode::FAIL))?;

    let write = VarWrite {
        index: index as usize,
        value: compute(held, value),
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
    let params = ExecParams::new(&exec.params);
    change_global_var(cx.world, cx.player, params, |_, value| value)
}

fn inc_quest_global_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    let params = ExecParams::new(&exec.params);
    change_global_var(cx.world, cx.player, params, i32::wrapping_add)
}

fn dec_quest_global_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    let params = ExecParams::new(&exec.params);
    change_global_var(cx.world, cx.player, params, i32::wrapping_sub)
}

/// A talk the pack lacks fails; a new id sends the whole finished list, as official.
fn save_talk_id(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    let talk = TalkId(ExecParams::new(&exec.params).u32(0)?);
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_player_core::basic::open_state::OpenStates;
    use open_shen_resources::{QuestContentType, TypeName};
    use open_shen_types::{GroupId, QuestId, SceneId, Vec3};

    use super::*;
    use crate::api::state;
    use crate::cond::CONDS;
    use crate::content::CONTENTS;
    use crate::exec_state::ExecState;
    use crate::gate::{BlockReason, Gate, HandlerKind, Startability, startability_with};
    use crate::handler::{Handlers, is_sorted_without_repeats};
    use crate::intent::{ScenePoint, SetGameTime};
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{
        Harness, MAIN, MET_NPC, MET_NPC_FIRST_MET, NPC, QUEST, TALK_ANY, TALK_BAD,
        TALK_BLOCKED_MAIN, TALK_FINISH, TALK_GADGET, TALK_LOOSE_GADGET, TALK_NEXT, TALK_QUEST_VAR,
        TALK_SAVE, TALK_SKIP, TALK_STEP, TALK_WAITED, TALKED_INTO, UID, UNMET_NPC, kinds, of,
        test_tables,
    };
    use crate::vars::{quest_global_var, quest_var};

    fn in_scene(harness: &mut Harness) {
        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(3), Vec3::default())),
            cur_scene: |_, _| Some(SceneId(3)),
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

    /// A group gadget whose row names it, `TALK_GADGET`'s; `LOOSE` is a gadget off any group.
    const GADGET: EntityId = EntityId::from_raw(0x1000_0007);
    const LOOSE: EntityId = EntityId::from_raw(0x1000_0008);

    fn talk(harness: &mut Harness, talk: TalkId) -> Result<(), Retcode> {
        let result = on_talk(&mut harness.world, harness.player, NPC, talk);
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
            quest: QUEST,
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
    fn npc_talk_during_an_unanswered_entry_is_answered_in_the_old_scene() {
        let mut harness = Harness::new();
        with_talk_handlers(&mut harness);
        harness.world.insert_resource(WorldReads {
            cur_scene: |_, _| Some(SceneId(3)),
            ..WorldReads::default()
        });
        let req = wire::NpcTalkReq {
            talk_id: TALK_FINISH.0,
            ..Default::default()
        };

        let ctx = harness.ctx();
        let rsp = on_npc_talk(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    #[test]
    fn npc_talk_with_the_current_avatar_off_the_scene_is_refused_and_changes_nothing() {
        let mut harness = Harness::with_live_quest();
        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(3), Vec3::default())),
            cur_scene: |_, _| Some(SceneId(3)),
            cur_avatar_on_scene: |_, _| false,
            ..WorldReads::default()
        });
        let req = wire::NpcTalkReq {
            talk_id: TALK_SAVE.0,
            ..Default::default()
        };
        let global = quest_global_var(&harness.world, harness.player, 9001);

        let ctx = harness.ctx();
        let rsp = on_npc_talk(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::AVATAR_NOT_ON_SCENE.0);
        assert!(!is_talk_finished(&harness.world, harness.player, TALK_SAVE));
        assert_eq!(
            quest_global_var(&harness.world, harness.player, 9001),
            global
        );
        assert_eq!(current(&harness), None);
    }

    fn meet(harness: &mut Harness, npc: NpcId) -> wire::MeetNpcRsp {
        let req = wire::MeetNpcReq {
            npc_id: npc.0,
            ..Default::default()
        };
        let ctx = harness.ctx();
        on_meet_npc(&mut harness.world, &ctx, req)
    }

    fn met(harness: &Harness) -> BTreeSet<u32> {
        let book = harness.world.get::<TalkBook>(harness.player).unwrap();
        book.met_npcs.clone()
    }

    #[test]
    fn meeting_an_npc_records_its_first_meeting_once() {
        let mut harness = Harness::new();

        let first = meet(&mut harness, MET_NPC);
        let again = meet(&mut harness, MET_NPC);

        assert_eq!(
            (first.retcode, first.npc_first_met_id),
            (Retcode::SUCC.0, MET_NPC_FIRST_MET)
        );
        assert_eq!(
            (again.retcode, again.npc_first_met_id),
            (Retcode::FAIL.0, MET_NPC_FIRST_MET)
        );
        assert_eq!(met(&harness), BTreeSet::from([MET_NPC_FIRST_MET]));
    }

    #[test]
    fn meeting_an_npc_without_a_first_meeting_or_a_row_records_nothing() {
        let mut harness = Harness::new();

        let unmet = meet(&mut harness, UNMET_NPC);
        let unknown = meet(&mut harness, NpcId(9));

        assert_eq!(
            (unmet.retcode, unmet.npc_first_met_id),
            (Retcode::FAIL.0, 0)
        );
        assert_eq!(
            (unknown.retcode, unknown.npc_first_met_id),
            (Retcode::NOT_FOUND_CONFIG.0, 0)
        );
        assert!(met(&harness).is_empty());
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

    fn run(
        harness: &mut Harness,
        run: fn(&mut TalkCx, &TalkExec) -> Result<(), ExecError>,
        params: &[&str],
    ) -> Result<(), ExecError> {
        run_on(harness, (NPC, TALK_SAVE), run, params)
    }

    fn run_on(
        harness: &mut Harness,
        (entity, talk): (EntityId, TalkId),
        run: fn(&mut TalkCx, &TalkExec) -> Result<(), ExecError>,
        params: &[&str],
    ) -> Result<(), ExecError> {
        let exec = TalkExec {
            kind: TypeName::Known(TalkExecType::None),
            params: params.iter().map(|param| (*param).into()).collect(),
        };
        let mut cx = TalkCx {
            world: &mut harness.world,
            player: harness.player,
            entity,
            talk,
        };
        let result = run(&mut cx, &exec);
        harness.settle();
        result
    }

    #[test]
    fn trans_scene_dummy_point_moves_to_a_named_point_or_a_placed_one() {
        let mut harness = Harness::new();
        harness.world.insert_resource(WorldReads {
            dummy_point: |_, scene_id, name| {
                (scene_id == SceneId(102) && name == "Q7006401").then_some(Vec3::default())
            },
            ..WorldReads::default()
        });
        let placed = "[3_13648:1748.341,274.772,474.264,0.000,266.964,0.000]";
        let bare = "[3_13649:2191.674,211.988,-875.241]";

        run(&mut harness, trans_scene_dummy_point, &["102", "Q7006401"]).unwrap();
        run(&mut harness, trans_scene_dummy_point, &["3", placed]).unwrap();
        run(&mut harness, trans_scene_dummy_point, &["3", bare]).unwrap();

        let transfer = |scene_id, point| {
            let transfer = TransferToScenePoint {
                uid: UID,
                scene_id: SceneId(scene_id),
                point,
            };
            format!("{transfer:?}")
        };
        let at = |x, y, z| Vec3 { x, y, z };
        let expected = [
            transfer(102, ScenePoint::Named("Q7006401".into())),
            transfer(
                3,
                ScenePoint::Placed {
                    pos: at(1748.341, 274.772, 474.264),
                    rot: Some(at(0.0, 266.964, 0.0)),
                },
            ),
            transfer(
                3,
                ScenePoint::Placed {
                    pos: at(2191.674, 211.988, -875.241),
                    rot: None,
                },
            ),
        ];
        assert_eq!(harness.intents(), expected);
    }

    #[test]
    fn trans_scene_dummy_point_fails_on_a_missing_param_or_an_unknown_name() {
        let mut harness = Harness::new();

        let one = run(&mut harness, trans_scene_dummy_point, &["3"]);
        let bad_scene = run(
            &mut harness,
            trans_scene_dummy_point,
            &["three", "T7104601"],
        );
        let unknown = run(&mut harness, trans_scene_dummy_point, &["3", "T7104601"]);
        let broken = run(
            &mut harness,
            trans_scene_dummy_point,
            &["3", "[3_1:1.0,2.0]"],
        );

        assert!(matches!(one, Err(ExecError::MissingParam { index: 1 })));
        assert!(matches!(
            bad_scene,
            Err(ExecError::BadParam { index: 0, .. })
        ));
        assert!(matches!(unknown, Err(ExecError::BadParam { index: 1, .. })));
        assert!(matches!(broken, Err(ExecError::BadParam { index: 1, .. })));
        assert!(harness.intents().is_empty());
    }

    #[test]
    fn trans_scene_dummy_point_fails_on_an_unknown_placed_scene_or_outside_the_own_world() {
        let mut harness = Harness::new();
        let placed = "[3_13649:2191.674,211.988,-875.241]";

        let unknown = run(&mut harness, trans_scene_dummy_point, &["9", placed]);
        harness.world.insert_resource(WorldReads {
            own_world: |_, _| false,
            ..WorldReads::default()
        });
        let guest = run(&mut harness, trans_scene_dummy_point, &["3", placed]);

        assert!(matches!(unknown, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(guest, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(harness.intents().is_empty());
    }

    #[test]
    fn notify_group_lua_finds_each_group_s_scene_and_tells_it_the_quest_state() {
        let mut harness = Harness::with_live_quest();
        harness.world.insert_resource(WorldReads {
            group_scene: |_, _| Some(SceneId(3)),
            ..WorldReads::default()
        });
        let groups = "133103908, 133103913";

        run(&mut harness, notify_group_lua, &["90101", groups]).unwrap();

        let notify = |group| {
            let notify = NotifyGroupLua {
                uid: UID,
                scene_id: SceneId(3),
                group_id: GroupId(group),
                quest: QUEST,
                event: QuestLuaEvent::Started,
            };
            format!("{notify:?}")
        };
        assert_eq!(harness.intents(), [notify(133103908), notify(133103913)]);
    }

    #[test]
    fn notify_group_lua_talk_finish_tells_each_listed_group_the_talk_finished() {
        let mut harness = Harness::new();
        harness.world.insert_resource(WorldReads {
            group_scene: |_, group| (group != GroupId(9)).then_some(SceneId(3)),
            ..WorldReads::default()
        });
        let finish = notify_group_lua_talk_finish;

        let groups = "610203002, 610203087";
        run(&mut harness, finish, &[groups, "", "", "", ""]).unwrap();
        let bad = run(&mut harness, finish, &["x"]);
        let missing = run(&mut harness, finish, &[]);

        let notify = |group| {
            let notify = NotifyGroupLua {
                uid: UID,
                scene_id: SceneId(3),
                group_id: GroupId(group),
                quest: QuestId(TALK_SAVE.0),
                event: QuestLuaEvent::Finished,
            };
            format!("{notify:?}")
        };
        assert_eq!(harness.intents(), [notify(610203002), notify(610203087)]);
        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
    }

    #[test]
    fn notify_group_lua_talk_finish_skips_a_group_with_no_scene_or_out_of_reach() {
        let mut harness = Harness::new();
        harness.world.insert_resource(WorldReads {
            group_scene: |_, group| (group != GroupId(9)).then_some(SceneId(3)),
            reaches_group: |_, _, _, group| group != GroupId(133501191),
            ..WorldReads::default()
        });

        let groups = "9,133501191,133501190";
        run(&mut harness, notify_group_lua_talk_finish, &[groups]).unwrap();

        let reached = NotifyGroupLua {
            uid: UID,
            scene_id: SceneId(3),
            group_id: GroupId(133501190),
            quest: QuestId(TALK_SAVE.0),
            event: QuestLuaEvent::Finished,
        };
        assert_eq!(harness.intents(), [format!("{reached:?}")]);
    }

    #[test]
    fn notify_group_lua_skips_a_quest_not_held_and_fails_a_group_with_no_scene() {
        let mut harness = Harness::with_live_quest();

        assert!(run(&mut harness, notify_group_lua, &["4242", "9"]).is_ok());
        assert!(run(&mut harness, notify_group_lua, &["90101", "9"]).is_err());
        assert!(run(&mut harness, notify_group_lua, &["90101"]).is_err());

        assert!(harness.intents().is_empty());
    }

    #[test]
    fn notify_group_lua_fails_the_talk_at_the_first_group_out_of_reach() {
        let mut harness = Harness::with_live_quest();
        harness.world.insert_resource(WorldReads {
            group_scene: |_, _| Some(SceneId(3)),
            reaches_group: |_, _, _, group| group != GroupId(133103913),
            ..WorldReads::default()
        });

        let failed = run(
            &mut harness,
            notify_group_lua,
            &["90101", "133103908,133103913,133103914"],
        );

        let reached = NotifyGroupLua {
            uid: UID,
            scene_id: SceneId(3),
            group_id: GroupId(133103908),
            quest: QUEST,
            event: QuestLuaEvent::Started,
        };
        assert!(matches!(failed, Err(ExecError::Refused(Retcode::FAIL))));
        assert_eq!(harness.intents(), [format!("{reached:?}")]);
    }

    #[test]
    fn set_game_time_reads_hours_and_a_bad_number_as_midnight() {
        let mut harness = Harness::new();

        run(&mut harness, set_game_time, &["7.5"]).unwrap();
        run(&mut harness, set_game_time, &["x"]).unwrap();
        assert!(run(&mut harness, set_game_time, &[]).is_err());

        let set = |minute_of_day| {
            format!(
                "{:?}",
                SetGameTime {
                    uid: UID,
                    minute_of_day
                }
            )
        };
        assert_eq!(harness.intents(), [set(450), set(0)]);
    }

    #[test]
    fn a_talk_exec_with_no_handler_blocks_the_main_that_owns_the_talk() {
        let blocked = startability_with(
            &test_tables(),
            None,
            TALK_BLOCKED_MAIN,
            &[],
            &Handlers::BUILT,
        );

        let later = BlockReason::UnknownTypeName("TALK_EXEC_LATER".into());
        let none = HandlerKind::TalkExec(TalkExecType::None);
        assert_eq!(
            blocked,
            Startability::Blocked(vec![later, BlockReason::Unsupported(none)])
        );
    }

    fn talks_to_gadgets(harness: &mut Harness) {
        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(3), Vec3::default())),
            cur_scene: |_, _| Some(SceneId(3)),
            talk_gadget: |_, _, entity| match entity {
                GADGET => Some((GroupId(133107249), ConfigId(249014))),
                LOOSE => Some((GroupId(0), ConfigId(0))),
                _ => None,
            },
            ..WorldReads::default()
        });
    }

    fn talk_state(entity_id: EntityId, talk: TalkId, state: u32) -> String {
        let set = SetGadgetTalkState {
            uid: UID,
            entity_id,
            talk,
            state,
        };
        format!("{set:?}")
    }

    #[test]
    fn set_gadget_state_sets_the_state_of_the_gadget_the_row_names() {
        let mut harness = Harness::new();
        talks_to_gadgets(&mut harness);

        let set = run_on(
            &mut harness,
            (GADGET, TALK_GADGET),
            set_gadget_state,
            &["24901401"],
        );

        assert!(set.is_ok(), "{set:?}");
        assert_eq!(
            harness.intents(),
            [talk_state(GADGET, TALK_GADGET, 24901401)]
        );
    }

    #[test]
    fn set_gadget_state_fails_on_a_bad_state_no_gadget_or_one_the_row_does_not_name() {
        let mut harness = Harness::new();
        talks_to_gadgets(&mut harness);

        let bad = run_on(
            &mut harness,
            (GADGET, TALK_GADGET),
            set_gadget_state,
            &["x"],
        );
        let no_gadget = run_on(&mut harness, (NPC, TALK_GADGET), set_gadget_state, &["1"]);
        let unnamed = run_on(&mut harness, (GADGET, TALK_SAVE), set_gadget_state, &["1"]);
        let other = run_on(
            &mut harness,
            (GADGET, TALK_LOOSE_GADGET),
            set_gadget_state,
            &["1"],
        );

        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
        for refused in [no_gadget, unnamed, other] {
            assert!(matches!(refused, Err(ExecError::Refused(Retcode::FAIL))));
        }
        assert!(harness.intents().is_empty());
    }

    #[test]
    fn set_gadget_state_on_a_gadget_off_any_group_sets_the_state_then_fails_the_talk() {
        let mut harness = Harness::new();
        talks_to_gadgets(&mut harness);

        let set = run_on(
            &mut harness,
            (LOOSE, TALK_LOOSE_GADGET),
            set_gadget_state,
            &["1"],
        );

        assert!(matches!(set, Err(ExecError::Refused(Retcode::FAIL))));
        assert_eq!(harness.intents(), [talk_state(LOOSE, TALK_LOOSE_GADGET, 1)]);
    }

    #[test]
    fn npc_talk_hands_the_talked_to_entity_to_the_finish_execs() {
        let mut harness = Harness::new();
        talks_to_gadgets(&mut harness);
        let req = wire::NpcTalkReq {
            entity_id: GADGET.raw(),
            talk_id: TALK_GADGET.0,
            ..Default::default()
        };

        let ctx = harness.ctx();
        let rsp = on_npc_talk(&mut harness.world, &ctx, req);
        harness.settle();

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(
            harness.intents(),
            [talk_state(GADGET, TALK_GADGET, 24901401)]
        );
    }

    #[test]
    fn transfer_changes_nothing_and_lets_the_talk_go_on() {
        let mut harness = Harness::new();
        harness.sent();

        assert!(run(&mut harness, transfer, &["3"]).is_ok());

        assert!(harness.intents().is_empty());
        assert!(harness.sent().is_empty());
    }

    fn exec_state_of(harness: &Harness) -> ExecState {
        harness
            .world
            .get::<ExecState>(harness.player)
            .cloned()
            .unwrap_or_default()
    }

    #[test]
    fn finish_anecdote_records_the_anecdote_finished_and_skips_a_bad_one() {
        let mut harness = Harness::new();

        run(&mut harness, finish_anecdote, &["100001", "", ""]).unwrap();
        run(&mut harness, finish_anecdote, &["100101"]).unwrap();
        let bad = run(&mut harness, finish_anecdote, &["x"]);

        let finished = exec_state_of(&harness).finished_anecdotes;
        assert_eq!(finished, BTreeSet::from([100001, 100101]));
        assert!(bad.is_ok());
    }

    #[test]
    fn finish_anecdote_tells_the_client_the_anecdote_finished() {
        let mut harness = Harness::new();
        harness.sent();

        run(&mut harness, finish_anecdote, &["100001"]).unwrap();

        let sent: Vec<wire::AnecdoteInfoUpdateNotify> = of(&harness.sent());
        let finished = wire::AnecdoteInfo {
            id: 100001,
            state: 3,
            finish_count: 1,
            ..Default::default()
        };
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].anecdote_info_list, [finished]);
    }

    #[test]
    fn the_talk_unlock_events_item_records_the_pair_and_skips_a_short_one() {
        let mut harness = Harness::new();

        run(
            &mut harness,
            unlock_events_item,
            &["4001", "10105", "", "", ""],
        )
        .unwrap();
        let short = run(&mut harness, unlock_events_item, &["4001"]);

        let items = exec_state_of(&harness).events_items;
        assert_eq!(items, BTreeSet::from([(4001, 10105)]));
        assert!(short.is_ok());
    }

    #[test]
    fn change_weapon_mode_keeps_a_non_default_mode_and_skips_a_short_one() {
        let mut harness = Harness::new();

        run(
            &mut harness,
            change_weapon_mode,
            &["11428", "1", "", "", ""],
        )
        .unwrap();
        run(&mut harness, change_weapon_mode, &["11429", "1"]).unwrap();
        run(&mut harness, change_weapon_mode, &["11429", "0"]).unwrap();
        let short = run(&mut harness, change_weapon_mode, &["11428"]);

        let modes = exec_state_of(&harness).weapon_modes;
        assert_eq!(modes, BTreeMap::from([(11428, 1)]));
        assert!(short.is_ok());
    }

    #[test]
    fn change_openstate_sets_the_open_state_to_its_flag() {
        let mut harness = Harness::new();
        let held = |harness: &Harness| {
            let states = harness.world.get::<OpenStates>(harness.player).unwrap();
            states.get(OpenStateId(6328))
        };

        run(&mut harness, change_openstate, &["6328", "1"]).unwrap();
        let opened = held(&harness);
        run(&mut harness, change_openstate, &["6328", "0"]).unwrap();
        let bad = run(&mut harness, change_openstate, &["6328", "2"]);

        assert_eq!((opened, held(&harness)), (1, 0));
        assert!(matches!(bad, Err(ExecError::BadParam { index: 1, .. })));
    }
}
