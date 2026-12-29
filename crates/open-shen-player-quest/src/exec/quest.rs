//! Execs on quest progress, rollbacks, the parent's reward index and the quest and global vars.

use open_shen_ecs::prelude::*;
use open_shen_resources::QuestExec;
use open_shen_types::{MainQuestId, QuestId, Retcode};

use super::{ExecCx, ExecError, ExecParams};
use crate::content::ContentEvent;
use crate::gate::Gate;
use crate::ops::{AcceptSource, QuestOp, RemoveKind, RewindMove, Tell, push, push_all};
use crate::reads::WorldReads;
use crate::state::QuestBook;
use crate::tables;
use crate::trigger::update;
use crate::vars::{
    VarOp, VarWrite, parent_var, quest_global_var, set_global_var, write_quest_vars,
};

pub(super) fn add_quest_progress(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let id = params.u32(0)?;
    let count = params.u32(1)?;

    update(cx.world, cx.player, ContentEvent::AddProgress { id, count });

    Ok(())
}

/// The rewind move is deferred while the current avatar is dead.
pub(super) fn rollback_quest(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let to = QuestId(ExecParams::of(exec).u32(0)?);
    let dead = (WorldReads::of(cx.world).cur_avatar_dead)(cx.world, cx.player);
    let mode = if dead {
        RewindMove::Deferred
    } else {
        RewindMove::Instant
    };

    let main = cx.main;
    push(
        cx.world,
        cx.player,
        QuestOp::RollbackParent { main, to, mode },
    );

    Ok(())
}

pub(super) fn rollback_parent_quest(cx: &mut ExecCx, _: &QuestExec) -> Result<(), ExecError> {
    restart_parent(cx.world, cx.player, cx.main);

    Ok(())
}

/// Children removed, the parent dropped, each child offered again.
pub(crate) fn restart_parent(world: &mut World, player: Entity, main: MainQuestId) {
    let data = tables(world);
    let children = data.quest().subs_of(main);

    let removes = children.iter().map(|&quest| QuestOp::Remove {
        quest,
        tell: Tell::Client,
        kind: RemoveKind::ParentEnded,
    });

    let accepts = children.iter().map(|&quest| QuestOp::Accept {
        quest,
        source: AcceptSource::Exec,
        gate: Gate::Honour,
    });

    let drop = QuestOp::RemoveParent { main };

    push_all(world, player, removes.chain([drop]).chain(accepts));
}

pub(super) fn update_parent_quest_reward_index(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let index = ExecParams::of(exec).u32(0)?;
    let data = tables(cx.world);
    let rewards = data
        .quest()
        .mains
        .get(cx.main)
        .map_or(0, |row| row.reward_id_list.len());
    if index as usize >= rewards {
        return Err(ExecError::Refused(Retcode::FAIL));
    }

    let mut book = cx.world.get_mut::<QuestBook>(cx.player);
    let parent = book
        .as_mut()
        .and_then(|book| book.parents.get_mut(&cx.main));
    let parent = parent.ok_or(ExecError::Refused(Retcode::FAIL))?;
    parent.reward_index = index;

    Ok(())
}

pub(super) fn set_quest_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    write_var(cx, exec, |_, value| value)
}

/// Recovered: `"1,2,3"` indexes and `"0,0,92"` values, each pair a `SET_QUEST_VAR` in order.
pub(super) fn batch_set_quest_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let indexes = params.list(0, &[','])?;
    let values = params.signed_list(1, &[','])?;
    if indexes.len() != values.len() {
        return Err(params.bad(1, "one value per index"));
    }

    for (index, value) in indexes.into_iter().zip(values) {
        set_var(cx, index, value)?;
    }

    Ok(())
}

pub(super) fn inc_quest_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    write_var(cx, exec, i32::wrapping_add)
}

pub(super) fn dec_quest_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    write_var(cx, exec, i32::wrapping_sub)
}

pub(super) fn set_quest_global_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    change_global_var(cx.world, cx.player, ExecParams::of(exec), |_, value| value)
}

pub(super) fn inc_quest_global_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    change_global_var(cx.world, cx.player, ExecParams::of(exec), i32::wrapping_add)
}

pub(super) fn dec_quest_global_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    change_global_var(cx.world, cx.player, ExecParams::of(exec), i32::wrapping_sub)
}

/// The max is never drawn.
pub(super) fn random_quest_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let (index, min, max) = (params.u32(0)?, params.u32(1)?, params.u32(2)?);
    let value = random_between(&mut cx.world.resource_mut(), min, max.saturating_sub(1));

    set_var(cx, index, value as i32)
}

pub(super) fn random_closed_quest_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let (index, min, max) = (params.u32(0)?, params.u32(1)?, params.u32(2)?);
    let value = random_between(&mut cx.world.resource_mut(), min, max);

    set_var(cx, index, value as i32)
}

/// Recovered: `"1,2,3"` between `1` and `6`, both included, and no two vars alike.
pub(super) fn unique_random_quest_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let indexes = params.list(0, &[','])?;
    let mut values: Vec<u32> = (params.u32(1)?..=params.u32(2)?).collect();
    if values.len() < indexes.len() {
        return Err(params.bad(2, "a value for each var"));
    }

    let mut rng = cx.world.resource_mut::<WorldRng>();
    let mut writes = Vec::with_capacity(indexes.len());
    for index in indexes {
        let drawn = rng.below(values.len() as u32) as usize;
        writes.push(VarWrite {
            index: index as usize,
            value: values.swap_remove(drawn) as i32,
            op: VarOp::Set,
        });
    }

    write_quest_vars(cx.world, cx.player, cx.main, &writes).map_err(ExecError::Refused)
}

/// Both ends included, reversed ends swapped.
fn random_between(rng: &mut WorldRng, first: u32, second: u32) -> u32 {
    rng.range(first.min(second)..=first.max(second))
}

/// Writes what `compute` makes of the var's value and the param, as a server update.
fn write_var(
    cx: &mut ExecCx,
    exec: &QuestExec,
    compute: fn(i32, i32) -> i32,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let (index, value) = (params.u32(0)?, params.i32(1)?);
    let current = parent_var(cx.world, cx.player, cx.main, i64::from(index)).unwrap_or(0);

    set_var(cx, index, compute(current, value))
}

fn set_var(cx: &mut ExecCx, index: u32, value: i32) -> Result<(), ExecError> {
    let write = VarWrite { index: index as usize, value, op: VarOp::Set };
    write_quest_vars(cx.world, cx.player, cx.main, &[write]).map_err(ExecError::Refused)
}

/// Keys, then values, for the quest and talk execs alike: `"1504101,1504301"`, `"1,0"`.
pub(crate) fn change_global_var(
    world: &mut World,
    player: Entity,
    params: ExecParams,
    compute: fn(i32, i32) -> i32,
) -> Result<(), ExecError> {
    let keys = params.list(0, &[','])?;
    let values = params.signed_list(1, &[','])?;
    if keys.len() != values.len() {
        return Err(params.bad(1, "one value per key"));
    }

    for (key, value) in keys.into_iter().zip(values) {
        let current = quest_global_var(world, player, key);
        set_global_var(world, player, key, compute(current, value));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_proto::game as wire;

    use super::*;
    use crate::{
        api::state,
        exec::EXECS,
        gate::Gate,
        gate::handler::Handlers,
        ops::{AcceptSource, QuestOp},
        scripts::rewind::PendingRewindMove,
        scripts::{AvatarScript, QuestScript, ScriptPoint},
        state::{QUEST_VAR_COUNT, QuestBook, QuestState},
        testing::{
            COUNTER, COUNTER_GATE, COUNTER_LATE, COUNTER_NEXT, COUNTER_PRODUCERS, Harness, MAIN,
            NEXT, PROGRESS_MAIN, PROGRESS_QUEST, QUEST, REWIND, REWIND_MAIN, REWIND_NEXT, of,
            run_exec,
        },
        vars::{quest_global_var, quest_var},
    };
    use open_shen_types::{DungeonId, MainQuestId, QuestId, SceneId};

    fn accept(harness: &mut Harness, quest: QuestId) {
        harness.push(QuestOp::Accept {
            quest,
            source: AcceptSource::Cond,
            gate: Gate::Honour,
        });
    }

    #[test]
    fn add_quest_progress_moves_the_matching_content() {
        let mut harness = Harness::new();
        accept(&mut harness, PROGRESS_QUEST);

        let add = |harness: &mut Harness, id: &str| {
            run_exec(
                harness,
                PROGRESS_QUEST,
                PROGRESS_MAIN,
                add_quest_progress,
                &[id, "1"],
            )
        };

        add(&mut harness, "100005").unwrap();
        add(&mut harness, "100006").unwrap();
        let live = harness.book().quest(PROGRESS_QUEST).unwrap();
        assert_eq!(live.finish_progress, [1]);

        add(&mut harness, "100005").unwrap();
        assert_eq!(
            state(&harness.world, harness.player, PROGRESS_QUEST),
            QuestState::Finished
        );
    }

    fn finish_every_counter_producer() -> Harness {
        let mut harness = Harness::new();
        let test = *harness.world.resource::<Handlers>();
        let execs = EXECS;
        harness.world.insert_resource(Handlers { execs, ..test });

        harness.push(QuestOp::Accept {
            quest: COUNTER_GATE,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });

        harness.push(QuestOp::Finish { quest: COUNTER_GATE });
        for quest in COUNTER_PRODUCERS {
            harness.push(QuestOp::Finish { quest });
        }

        harness
    }

    #[test]
    fn a_counter_live_before_its_producers_finish_counts_each_and_feeds_the_next() {
        let harness = finish_every_counter_producer();
        let counted = state(&harness.world, harness.player, COUNTER);
        let fed = state(&harness.world, harness.player, COUNTER_NEXT);
        assert_eq!((counted, fed), (QuestState::Finished, QuestState::Finished));
    }

    #[test]
    fn an_increment_made_before_its_counter_is_accepted_is_lost() {
        let harness = finish_every_counter_producer();
        let late = harness.book().quest(COUNTER_LATE).unwrap();
        assert_eq!(late.state, QuestState::Unfinished);
        assert_eq!(late.finish_progress, [0]);
    }

    #[test]
    fn quest_var_execs_write_the_parents_var() {
        let mut harness = Harness::with_live_quest();

        run_exec(&mut harness, QUEST, MAIN, set_quest_var, &["1", "5"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, inc_quest_var, &["1", "2"]).unwrap();
        assert_eq!(quest_var(&harness.world, harness.player, MAIN, 1), Some(7));
        run_exec(&mut harness, QUEST, MAIN, dec_quest_var, &["1", "10"]).unwrap();
        assert_eq!(quest_var(&harness.world, harness.player, MAIN, 1), Some(-3));

        let orphan = run_exec(
            &mut harness,
            QUEST,
            MainQuestId(999),
            set_quest_var,
            &["1", "5"],
        );
        assert!(matches!(orphan, Err(ExecError::Refused(_))));
        let past = run_exec(&mut harness, QUEST, MAIN, set_quest_var, &["40", "1"]);
        assert!(matches!(past, Err(ExecError::Refused(_))));
    }

    #[test]
    fn batch_set_quest_var_sets_each_pair_in_order_with_a_notify_each() {
        let mut harness = Harness::with_live_quest();
        harness.sent();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            batch_set_quest_var,
            &["1,2,1", "4,-3,92"],
        )
        .unwrap();

        let var = |index| quest_var(&harness.world, harness.player, MAIN, index);
        assert_eq!((var(1), var(2)), (Some(92), Some(-3)));
        let notifies: Vec<wire::QuestUpdateQuestVarNotify> = of(&harness.sent());
        let seqs: Vec<u32> = notifies
            .iter()
            .map(|notify| notify.parent_quest_var_seq)
            .collect();
        assert_eq!(seqs, [1, 2, 3]);
    }

    #[test]
    fn batch_set_quest_var_writes_nothing_on_a_bad_list_and_stops_at_a_refused_index() {
        let mut harness = Harness::with_live_quest();
        let mut batch =
            |params: &[&str]| run_exec(&mut harness, QUEST, MAIN, batch_set_quest_var, params);
        let past = QUEST_VAR_COUNT.to_string();

        let uneven = batch(&["1,2", "8"]);
        let bad = batch(&["1,x", "8,8"]);
        let refused = batch(&[&format!("0,{past},1"), "6,6,6"]);

        assert!(matches!(uneven, Err(ExecError::BadParam { index: 1, .. })));
        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(refused, Err(ExecError::Refused(_))));
        let var = |index| quest_var(&harness.world, harness.player, MAIN, index);
        assert_eq!((var(0), var(1), var(2)), (Some(6), Some(0), Some(0)));
    }

    /// 1504123 sets two vars with one exec, and the painters of 15043 wait on the second.
    #[test]
    fn a_global_var_exec_sets_each_var_of_its_list() {
        let mut harness = Harness::new();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            set_quest_global_var,
            &["9001,9002", "4,-3"],
        )
        .unwrap();
        let uneven = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            set_quest_global_var,
            &["9001,9002", "7"],
        );

        assert!(matches!(uneven, Err(ExecError::BadParam { index: 1, .. })));
        let global = |key| quest_global_var(&harness.world, harness.player, key);
        assert_eq!((global(9001), global(9002)), (4, -3));
    }

    #[test]
    fn global_var_execs_change_the_current_value() {
        let mut harness = Harness::new();
        let global = |harness: &Harness| quest_global_var(&harness.world, harness.player, 9002);

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            inc_quest_global_var,
            &["9002", "4"],
        )
        .unwrap();
        assert_eq!(global(&harness), 5);
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            dec_quest_global_var,
            &["9002", "6"],
        )
        .unwrap();
        assert_eq!(global(&harness), -1);
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            set_quest_global_var,
            &["9002", "3"],
        )
        .unwrap();
        assert_eq!(global(&harness), 3);
    }

    #[test]
    fn a_random_draw_includes_both_ends_and_swaps_reversed_ones() {
        let mut rng = WorldRng::from_seed(7);

        let drawn: BTreeSet<u32> = (0..200).map(|_| random_between(&mut rng, 1, 3)).collect();
        let reversed: BTreeSet<u32> = (0..200).map(|_| random_between(&mut rng, 3, 1)).collect();

        assert_eq!(drawn, BTreeSet::from([1, 2, 3]));
        assert_eq!(reversed, drawn);
        assert_eq!(random_between(&mut rng, 5, 5), 5);
    }

    #[test]
    fn random_quest_var_stays_below_its_max_and_the_closed_one_reaches_it() {
        let mut harness = Harness::with_live_quest();
        let mut open = BTreeSet::new();
        let mut closed = BTreeSet::new();

        for _ in 0..100 {
            run_exec(
                &mut harness,
                QUEST,
                MAIN,
                random_quest_var,
                &["0", "1", "3"],
            )
            .unwrap();
            open.insert(quest_var(&harness.world, harness.player, MAIN, 0).unwrap());
            run_exec(
                &mut harness,
                QUEST,
                MAIN,
                random_closed_quest_var,
                &["0", "1", "3"],
            )
            .unwrap();
            closed.insert(quest_var(&harness.world, harness.player, MAIN, 0).unwrap());
        }

        assert_eq!(open, BTreeSet::from([1, 2]));
        assert_eq!(closed, BTreeSet::from([1, 2, 3]));
    }

    #[test]
    fn unique_random_quest_vars_differ_and_reach_both_ends() {
        let mut harness = Harness::with_live_quest();
        let mut drawn = BTreeSet::new();

        for _ in 0..100 {
            let params = &["1,2,3", "1", "6"];
            run_exec(&mut harness, QUEST, MAIN, unique_random_quest_var, params).unwrap();
            let values =
                [1, 2, 3].map(|var| quest_var(&harness.world, harness.player, MAIN, var).unwrap());
            assert_eq!(BTreeSet::from(values).len(), 3);
            drawn.extend(values);
        }

        assert_eq!(drawn, BTreeSet::from([1, 2, 3, 4, 5, 6]));
    }

    #[test]
    fn unique_random_quest_vars_need_a_value_each() {
        let mut harness = Harness::with_live_quest();

        let params = &["1,2,3", "1", "2"];
        let short = run_exec(&mut harness, QUEST, MAIN, unique_random_quest_var, params);

        assert!(matches!(short, Err(ExecError::BadParam { index: 2, .. })));
        assert_eq!(quest_var(&harness.world, harness.player, MAIN, 1), Some(0));
    }

    #[test]
    fn rollback_quest_rolls_the_parent_back_to_its_target() {
        let mut harness = Harness::new();
        accept(&mut harness, REWIND);
        harness.push(QuestOp::Finish { quest: REWIND });
        assert!(harness.book().quest(REWIND_NEXT).is_some());

        let rollback = &[&*REWIND.0.to_string()];
        run_exec(
            &mut harness,
            REWIND_NEXT,
            REWIND_MAIN,
            rollback_quest,
            rollback,
        )
        .unwrap();

        let book = harness.book();
        assert!(book.quest(REWIND_NEXT).is_none());
        assert_eq!(book.quest(REWIND).unwrap().state, QuestState::Unfinished);
    }

    #[test]
    fn rollback_quest_defers_the_move_while_the_avatar_is_dead() {
        let mut harness = Harness::new();
        let point = ScriptPoint {
            scene_id: SceneId(3),
            name: "Q905Player".into(),
            placed: None,
        };

        let avatar = AvatarScript { point, offline_dungeon_id: DungeonId(0) };
        let script = QuestScript { avatar: Some(avatar), ..QuestScript::default() };
        harness.rewind_script(REWIND_MAIN, REWIND, script);
        harness.world.insert_resource(WorldReads {
            cur_avatar_dead: |_, _| true,
            ..WorldReads::default()
        });

        accept(&mut harness, REWIND);
        harness.push(QuestOp::Finish { quest: REWIND });
        harness.clear_events();

        let rollback = &[&*REWIND.0.to_string()];
        run_exec(
            &mut harness,
            REWIND_NEXT,
            REWIND_MAIN,
            rollback_quest,
            rollback,
        )
        .unwrap();

        let pending = harness.world.get::<PendingRewindMove>(harness.player);
        assert_eq!(pending.map(|pending| pending.scene_id), Some(SceneId(3)));
        assert!(harness.intents().is_empty());
    }

    #[test]
    fn rollback_parent_quest_restarts_the_parent_from_its_first_step() {
        let mut harness = Harness::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        assert!(harness.book().quest(NEXT).is_some());
        harness.sent();

        run_exec(&mut harness, NEXT, MAIN, rollback_parent_quest, &[]).unwrap();

        let book = harness.book();
        assert_eq!(book.quest(QUEST).unwrap().state, QuestState::Unfinished);
        assert!(book.quest(NEXT).is_none());
        assert!(book.parent(MAIN).unwrap().children.is_empty());
    }

    #[test]
    fn update_parent_quest_reward_index_refuses_an_index_past_the_rewards() {
        let mut harness = Harness::with_live_quest();
        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        book.parents.get_mut(&MAIN).unwrap().reward_index = 4;

        let update = update_parent_quest_reward_index;
        run_exec(&mut harness, QUEST, MAIN, update, &["0"]).unwrap();
        let past = run_exec(&mut harness, QUEST, MAIN, update, &["1"]);

        assert!(matches!(past, Err(ExecError::Refused(_))));
        assert_eq!(harness.book().parent(MAIN).unwrap().reward_index, 0);
        let orphan = run_exec(&mut harness, QUEST, REWIND_MAIN, update, &["0"]);
        assert!(matches!(orphan, Err(ExecError::Refused(_))));
    }
}
