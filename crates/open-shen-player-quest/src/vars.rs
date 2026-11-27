//! Quest vars (40 per parent, the 7.2 client's count), global vars, and the quest var request.

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::QuestCondType;
use open_shen_types::{MainQuestId, QuestId, Retcode};

use crate::content::ContentEvent;
use crate::event::QuestGlobalVarChanged;
use crate::notify::{audience, uid};
use crate::state::{QUEST_VAR_COUNT, QuestBook};
use crate::tables;
use crate::trigger::{accept_by_cond, quest_var_changed, update};

/// One write to a parent's quest var, as the client's `QuestVarOp` and the var execs make it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VarWrite {
    pub index: usize,
    pub value: i32,
    pub op: VarOp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarOp {
    Set,
    Add,
}

/// Official `updateQuestVarByServer`: every write or none, then one sequence bump and a notify.
pub fn write_quest_vars(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    writes: &[VarWrite],
) -> Result<(), Retcode> {
    let mut book = world.get_mut::<QuestBook>(player).ok_or(Retcode::FAIL)?;
    let parent = book.parents.get_mut(&main).ok_or(Retcode::FAIL)?;
    apply(&mut parent.quest_vars, writes)?;
    parent.quest_var_seq = parent.quest_var_seq.wrapping_add(1);

    send_quest_vars(world, player, main);
    quest_var_changed(world, player, main);
    Ok(())
}

/// `+=` wraps like the official `int32_t` sum.
fn apply(vars: &mut [i32; QUEST_VAR_COUNT], writes: &[VarWrite]) -> Result<(), Retcode> {
    if writes.iter().any(|write| write.index >= QUEST_VAR_COUNT) {
        return Err(Retcode::FAIL);
    }
    for write in writes {
        let var = &mut vars[write.index];
        *var = match write.op {
            VarOp::Set => write.value,
            VarOp::Add => var.wrapping_add(write.value),
        };
    }
    Ok(())
}

pub fn quest_var(world: &World, player: Entity, main: MainQuestId, index: usize) -> Option<i32> {
    let parent = world.get::<QuestBook>(player)?.parent(main)?;
    parent.quest_vars.get(index).copied()
}

/// Official `ParentQuest::getQuestVar`: any index past the vars reads 0; no parent, no value.
pub(crate) fn parent_var(
    world: &World,
    player: Entity,
    main: MainQuestId,
    index: i64,
) -> Option<i32> {
    let parent = world.get::<QuestBook>(player)?.parent(main)?;
    let var = usize::try_from(index)
        .ok()
        .and_then(|index| parent.quest_vars.get(index).copied());
    Some(var.unwrap_or(0))
}

/// The stored value, else the row default, else 0 for a key with no row.
pub fn quest_global_var(world: &World, player: Entity, key: u32) -> i32 {
    let stored = world
        .get::<QuestBook>(player)
        .and_then(|book| book.global_vars.get(&key).copied());
    stored.unwrap_or_else(|| default_global(world, key))
}

fn default_global(world: &World, key: u32) -> i32 {
    let data = tables(world);
    data.quest()
        .global_vars
        .get(key)
        .map_or(0, |row| row.default_value)
}

/// Stores only non-default values; a key with a row re-runs the global var accepts and contents.
pub fn set_global_var(world: &mut World, player: Entity, key: u32, value: i32) {
    let default = default_global(world, key);
    let Some(mut book) = world.get_mut::<QuestBook>(player) else {
        return;
    };
    if value == default {
        book.global_vars.remove(&key);
    } else {
        book.global_vars.insert(key, value);
    }

    let Some(uid) = uid(world, player) else {
        return;
    };
    if audience(world, player).is_some() {
        let notify = wire::QuestGlobalVarNotify {
            var_list: vec![wire::QuestGlobalVar {
                key,
                value,
                ..Default::default()
            }],
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
    emit(world, QuestGlobalVarChanged { uid, key, value });

    if tables(world).quest().global_vars.contains(key) {
        for kind in GLOBAL_VAR_CONDS {
            accept_by_cond(world, player, kind, None);
        }
        update(world, player, ContentEvent::GlobalVar);
    }
}

const GLOBAL_VAR_CONDS: [QuestCondType; 4] = [
    QuestCondType::QuestGlobalVarEqual,
    QuestCondType::QuestGlobalVarGreater,
    QuestCondType::QuestGlobalVarLess,
    QuestCondType::QuestGlobalVarNotEqual,
];

/// Official `notifyAllQuestGlobalVar`: every key with a row, default or stored.
pub(crate) fn send_all_global_vars(world: &mut World, player: Entity) {
    let Some(uid) = uid(world, player) else {
        return;
    };
    let data = tables(world);
    let var_list = data
        .quest()
        .global_vars
        .iter()
        .map(|row| wire::QuestGlobalVar {
            key: row.id,
            value: quest_global_var(world, player, row.id),
            ..Default::default()
        })
        .collect();
    let notify = wire::QuestGlobalVarNotify {
        var_list,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

fn send_quest_vars(world: &mut World, player: Entity, main: MainQuestId) {
    let Some(uid) = audience(world, player) else {
        return;
    };
    let Some(parent) = world
        .get::<QuestBook>(player)
        .and_then(|book| book.parent(main))
    else {
        return;
    };
    let notify = wire::QuestUpdateQuestVarNotify {
        parent_quest_id: main.0,
        quest_var: parent.quest_vars.to_vec(),
        parent_quest_var_seq: parent.quest_var_seq,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `onQuestUpdateQuestVarReq`: a `quest_id` names its parent, a stale sequence fails.
pub(crate) fn on_update_quest_var(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestUpdateQuestVarReq,
) -> wire::QuestUpdateQuestVarRsp {
    let main = match req.quest_id {
        0 => Some(MainQuestId(req.parent_quest_id)),
        quest => tables(world)
            .quest()
            .subs
            .get(QuestId(quest))
            .map(|row| row.main),
    };
    let retcode = match main.map(|main| update_by_client(world, ctx.player, main, &req)) {
        Some(Ok(())) => Retcode::SUCC,
        Some(Err(retcode)) => retcode,
        None => Retcode::FAIL,
    };

    wire::QuestUpdateQuestVarRsp {
        retcode: retcode.0,
        quest_id: req.quest_id,
        parent_quest_id: req.parent_quest_id,
        parent_quest_var_seq: req.parent_quest_var_seq,
        ..Default::default()
    }
}

/// Official `updateQuestVarByClient`: the client already shows its write, so no seq and no notify.
fn update_by_client(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    req: &wire::QuestUpdateQuestVarReq,
) -> Result<(), Retcode> {
    let mut book = world.get_mut::<QuestBook>(player).ok_or(Retcode::FAIL)?;
    let parent = book.parents.get_mut(&main).ok_or(Retcode::FAIL)?;
    if parent.quest_var_seq != req.parent_quest_var_seq {
        return Err(Retcode::FAIL);
    }

    let before = parent.quest_vars;
    let writes: Vec<VarWrite> = req
        .quest_var_op_list
        .iter()
        .map(|op| resolve(&before, op))
        .collect();
    apply(&mut parent.quest_vars, &writes)?;

    quest_var_changed(world, player, main);
    Ok(())
}

/// An add reads the var as it stood before the request, so two adds to one index count once.
fn resolve(before: &[i32; QUEST_VAR_COUNT], op: &wire::QuestVarOp) -> VarWrite {
    let index = op.index as usize;
    let base = if op.is_add {
        before.get(index).copied().unwrap_or(0)
    } else {
        0
    };
    VarWrite {
        index,
        value: op.value.wrapping_add(base),
        op: VarOp::Set,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Harness, MAIN, QUEST};

    fn set(index: usize, value: i32) -> VarWrite {
        VarWrite {
            index,
            value,
            op: VarOp::Set,
        }
    }

    fn add(index: usize, value: i32) -> VarWrite {
        VarWrite {
            op: VarOp::Add,
            ..set(index, value)
        }
    }

    #[test]
    fn a_server_var_write_bumps_the_sequence_once() {
        let mut harness = Harness::with_live_quest();

        write_quest_vars(
            &mut harness.world,
            harness.player,
            MAIN,
            &[set(1, 4), add(1, 3)],
        )
        .unwrap();

        let mut expected = [0; QUEST_VAR_COUNT];
        expected[1] = 7;
        let parent = harness.book().parent(MAIN).unwrap().clone();
        assert_eq!(parent.quest_vars, expected);
        assert_eq!(parent.quest_var_seq, 1);
        let notify: wire::QuestUpdateQuestVarNotify = harness.only_sent();
        assert_eq!(notify.quest_var, expected);
        assert_eq!(notify.parent_quest_var_seq, 1);
    }

    #[test]
    fn an_add_past_the_largest_value_wraps() {
        let mut harness = Harness::with_live_quest();
        let (world, player) = (&mut harness.world, harness.player);

        write_quest_vars(world, player, MAIN, &[set(0, i32::MAX), add(0, 1)]).unwrap();

        assert_eq!(quest_var(&harness.world, player, MAIN, 0), Some(i32::MIN));
    }

    #[test]
    fn a_write_to_the_last_var_the_7_2_client_reads_lands() {
        let mut harness = Harness::with_live_quest();
        let (world, player) = (&mut harness.world, harness.player);

        write_quest_vars(world, player, MAIN, &[set(39, 1)]).unwrap();

        assert_eq!(quest_var(&harness.world, player, MAIN, 39), Some(1));
    }

    #[test]
    fn a_write_past_the_last_var_or_to_no_parent_changes_nothing() {
        let mut harness = Harness::with_live_quest();
        let (world, player) = (&mut harness.world, harness.player);

        let past = write_quest_vars(world, player, MAIN, &[set(0, 1), set(QUEST_VAR_COUNT, 1)]);
        let orphan = write_quest_vars(world, player, MainQuestId(1), &[set(0, 1)]);

        assert_eq!((past, orphan), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
        assert_eq!(harness.book().parent(MAIN).unwrap().quest_var_seq, 0);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_client_var_request_moves_neither_the_sequence_nor_the_client() {
        let mut harness = Harness::with_live_quest();
        let op = |value| wire::QuestVarOp {
            index: 0,
            value,
            ..Default::default()
        };
        let req = |seq, value| wire::QuestUpdateQuestVarReq {
            quest_id: QUEST.0,
            parent_quest_var_seq: seq,
            quest_var_op_list: vec![op(value)],
            ..Default::default()
        };
        let ctx = harness.ctx();

        let stale = on_update_quest_var(&mut harness.world, &ctx, req(5, 1));
        assert_eq!(stale.retcode, Retcode::FAIL.0);
        assert_eq!(harness.book().parent(MAIN).unwrap().quest_vars[0], 0);

        let first = on_update_quest_var(&mut harness.world, &ctx, req(0, 9));
        let second = on_update_quest_var(&mut harness.world, &ctx, req(0, 8));
        assert_eq!((first.retcode, second.retcode), (0, 0));
        assert_eq!(first.parent_quest_id, 0);
        let parent = harness.book().parent(MAIN).unwrap();
        assert_eq!((parent.quest_vars[0], parent.quest_var_seq), (8, 0));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_client_var_request_resolves_every_op_against_the_vars_before_it() {
        let mut harness = Harness::with_live_quest();
        let op = |is_add, value| wire::QuestVarOp {
            index: 0,
            value,
            is_add,
            ..Default::default()
        };
        let req = |ops| wire::QuestUpdateQuestVarReq {
            quest_id: QUEST.0,
            quest_var_op_list: ops,
            ..Default::default()
        };
        let ctx = harness.ctx();

        on_update_quest_var(
            &mut harness.world,
            &ctx,
            req(vec![op(true, 1), op(true, 1)]),
        );
        assert_eq!(quest_var(&harness.world, harness.player, MAIN, 0), Some(1));

        on_update_quest_var(
            &mut harness.world,
            &ctx,
            req(vec![op(false, 5), op(true, 1)]),
        );
        assert_eq!(quest_var(&harness.world, harness.player, MAIN, 0), Some(2));
    }

    #[test]
    fn a_client_var_request_for_an_unknown_quest_fails() {
        let mut harness = Harness::with_live_quest();
        let req = wire::QuestUpdateQuestVarReq {
            quest_id: 1,
            ..Default::default()
        };
        let ctx = harness.ctx();

        let rsp = on_update_quest_var(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn an_unset_global_var_reads_its_row_default() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        assert_eq!(quest_global_var(world, player, 9002), 1);
        assert_eq!(quest_global_var(world, player, 9001), 0);
        assert_eq!(quest_global_var(world, player, 4242), 0);

        set_global_var(world, player, 9002, 5);
        assert_eq!(quest_global_var(world, player, 9002), 5);
        set_global_var(world, player, 9002, 1);
        assert!(harness.book().global_vars.is_empty());
        let notify: wire::QuestGlobalVarNotify = harness.last_sent();
        assert_eq!(
            (notify.var_list[0].key, notify.var_list[0].value),
            (9002, 1)
        );
    }
}
