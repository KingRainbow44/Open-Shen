//! Quest vars (five per parent), global vars, and the client's quest var request.

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_types::{MainQuestId, QuestId, Retcode};

use crate::event::QuestGlobalVarChanged;
use crate::notify::uid;
use crate::state::{QUEST_VAR_COUNT, QuestBook};
use crate::tables;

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

/// Applies every write or none; each bumps the sequence, one notify follows.
pub fn write_quest_vars(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    writes: &[VarWrite],
) -> Result<(), Retcode> {
    if writes.iter().any(|write| write.index >= QUEST_VAR_COUNT) {
        return Err(Retcode::FAIL);
    }
    let Some(mut book) = world.get_mut::<QuestBook>(player) else {
        return Err(Retcode::QUEST_NOT_EXIST);
    };
    let Some(parent) = book.parents.get_mut(&main) else {
        return Err(Retcode::QUEST_NOT_EXIST);
    };

    for write in writes {
        let var = &mut parent.quest_vars[write.index];
        *var = match write.op {
            VarOp::Set => write.value,
            VarOp::Add => var.saturating_add(write.value),
        };
        parent.quest_var_seq = parent.quest_var_seq.wrapping_add(1);
    }

    send_quest_vars(world, player, main);
    Ok(())
}

pub fn quest_var(world: &World, player: Entity, main: MainQuestId, index: usize) -> Option<i32> {
    let parent = world.get::<QuestBook>(player)?.parent(main)?;
    parent.quest_vars.get(index).copied()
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

/// Stores only values that differ from the row default, then notifies and emits.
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
    let notify = wire::QuestGlobalVarNotify {
        var_list: vec![wire::QuestGlobalVar {
            key,
            value,
            ..Default::default()
        }],
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
    emit(world, QuestGlobalVarChanged { uid, key, value });
}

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
    let Some(uid) = uid(world, player) else {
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

/// Official `onQuestUpdateQuestVarReq`: a `quest_id` names its parent, a stale sequence is refused.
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
    let retcode = match main {
        Some(main) => update_by_client(world, ctx.player, main, &req),
        None => Retcode::QUEST_NOT_EXIST,
    };

    wire::QuestUpdateQuestVarRsp {
        retcode: retcode.0,
        quest_id: req.quest_id,
        parent_quest_id: main.map_or(req.parent_quest_id, |main| main.0),
        parent_quest_var_seq: req.parent_quest_var_seq,
        ..Default::default()
    }
}

fn update_by_client(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    req: &wire::QuestUpdateQuestVarReq,
) -> Retcode {
    let seq = world
        .get::<QuestBook>(player)
        .and_then(|book| book.parent(main))
        .map(|parent| parent.quest_var_seq);
    if seq != Some(req.parent_quest_var_seq) {
        return Retcode::QUEST_NOT_EXIST;
    }

    let writes: Vec<VarWrite> = req
        .quest_var_op_list
        .iter()
        .map(|op| VarWrite {
            index: op.index as usize,
            value: op.value,
            op: if op.is_add { VarOp::Add } else { VarOp::Set },
        })
        .collect();
    match write_quest_vars(world, player, main, &writes) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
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

    #[test]
    fn every_quest_var_write_bumps_the_sequence() {
        let mut harness = Harness::with_live_quest();

        let add = VarWrite {
            op: VarOp::Add,
            ..set(1, 3)
        };
        write_quest_vars(&mut harness.world, harness.player, MAIN, &[set(1, 4), add]).unwrap();

        let parent = harness.book().parent(MAIN).unwrap().clone();
        assert_eq!(parent.quest_vars, [0, 7, 0, 0, 0]);
        assert_eq!(parent.quest_var_seq, 2);
        let notify: wire::QuestUpdateQuestVarNotify = harness.only_sent();
        assert_eq!(notify.quest_var, [0, 7, 0, 0, 0]);
        assert_eq!(notify.parent_quest_var_seq, 2);
    }

    #[test]
    fn a_write_past_the_last_var_changes_nothing() {
        let mut harness = Harness::with_live_quest();

        let result = write_quest_vars(
            &mut harness.world,
            harness.player,
            MAIN,
            &[set(0, 1), set(QUEST_VAR_COUNT, 1)],
        );

        assert_eq!(result, Err(Retcode::FAIL));
        assert_eq!(harness.book().parent(MAIN).unwrap().quest_var_seq, 0);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_client_var_request_with_a_stale_sequence_changes_nothing() {
        let mut harness = Harness::with_live_quest();
        let op = wire::QuestVarOp {
            index: 0,
            value: 9,
            ..Default::default()
        };
        let req = |seq| wire::QuestUpdateQuestVarReq {
            quest_id: QUEST.0,
            parent_quest_var_seq: seq,
            quest_var_op_list: vec![op.clone()],
            ..Default::default()
        };

        let ctx = harness.ctx();
        let stale = on_update_quest_var(&mut harness.world, &ctx, req(5));
        assert_eq!(stale.retcode, Retcode::QUEST_NOT_EXIST.0);
        assert_eq!(harness.book().parent(MAIN).unwrap().quest_vars[0], 0);

        let fresh = on_update_quest_var(&mut harness.world, &ctx, req(0));
        assert_eq!(fresh.retcode, 0);
        assert_eq!(fresh.parent_quest_id, MAIN.0);
        assert_eq!(harness.book().parent(MAIN).unwrap().quest_vars[0], 9);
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
