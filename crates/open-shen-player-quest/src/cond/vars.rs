//! Accept conds on quest vars (the accepting quest's parent) and global vars.

use std::cmp::Ordering;

use open_shen_resources::QuestCond;
use open_shen_types::MainQuestId;

use crate::cond::CondCx;
use crate::state::QuestBook;
use crate::vars::quest_global_var;

/// Official `ParentQuest::getQuestVar`: an index past the vars reads 0; no parent, no value.
fn quest_var(cx: &CondCx, cond: &QuestCond, main: MainQuestId) -> Option<(i64, i64)> {
    let [index, want, ..] = cond.params[..] else {
        return None;
    };
    let parent = cx.world.get::<QuestBook>(cx.player)?.parent(main)?;
    let have = usize::try_from(index)
        .ok()
        .and_then(|index| parent.quest_vars.get(index).copied())
        .unwrap_or(0);
    Some((i64::from(have), want))
}

fn global_var(cx: &CondCx, cond: &QuestCond) -> Option<(i64, i64)> {
    let [key, want, ..] = cond.params[..] else {
        return None;
    };
    let have = u32::try_from(key).map_or(0, |key| quest_global_var(cx.world, cx.player, key));
    Some((i64::from(have), want))
}

fn compares(pair: Option<(i64, i64)>, want: Ordering) -> bool {
    pair.is_some_and(|(have, wanted)| have.cmp(&wanted) == want)
}

pub(super) fn quest_var_equal(cx: &CondCx, cond: &QuestCond) -> bool {
    compares(quest_var(cx, cond, cx.main), Ordering::Equal)
}

pub(super) fn quest_var_greater(cx: &CondCx, cond: &QuestCond) -> bool {
    compares(quest_var(cx, cond, cx.main), Ordering::Greater)
}

pub(super) fn quest_var_less(cx: &CondCx, cond: &QuestCond) -> bool {
    compares(quest_var(cx, cond, cx.main), Ordering::Less)
}

/// Unlike its 3.4 siblings, which ignore `params[2]`, it reads the main that param names.
pub(super) fn quest_var_not_equal(cx: &CondCx, cond: &QuestCond) -> bool {
    let main = cond.named_parent().unwrap_or(cx.main);
    quest_var(cx, cond, main).is_some_and(|(have, want)| have != want)
}

pub(super) fn global_var_equal(cx: &CondCx, cond: &QuestCond) -> bool {
    compares(global_var(cx, cond), Ordering::Equal)
}

pub(super) fn global_var_greater(cx: &CondCx, cond: &QuestCond) -> bool {
    compares(global_var(cx, cond), Ordering::Greater)
}

pub(super) fn global_var_less(cx: &CondCx, cond: &QuestCond) -> bool {
    compares(global_var(cx, cond), Ordering::Less)
}

pub(super) fn global_var_not_equal(cx: &CondCx, cond: &QuestCond) -> bool {
    global_var(cx, cond).is_some_and(|(have, want)| have != want)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{QuestCondType, TypeName};
    use open_shen_types::MainQuestId;

    use super::*;
    use crate::testing::{Harness, MAIN, QUEST};
    use crate::vars::{VarOp, VarWrite, set_global_var, write_quest_vars};

    fn cond(params: &[i64]) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(QuestCondType::QuestVarEqual),
            params: params.to_vec(),
            ..QuestCond::default()
        }
    }

    #[test]
    fn quest_var_conds_read_the_parent_of_the_accepting_quest() {
        let mut harness = Harness::with_live_quest();
        let write = VarWrite {
            index: 2,
            value: -3,
            op: VarOp::Set,
        };
        write_quest_vars(&mut harness.world, harness.player, MAIN, &[write]).unwrap();
        let (world, player) = (&harness.world, harness.player);
        let ours = CondCx {
            world,
            player,
            quest: QUEST,
            main: MAIN,
        };
        let other = CondCx {
            main: MainQuestId(9999),
            ..ours
        };

        assert!(quest_var_equal(&ours, &cond(&[2, -3])));
        assert!(quest_var_greater(&ours, &cond(&[2, -4])));
        assert!(quest_var_less(&ours, &cond(&[2, 0])));
        assert!(quest_var_equal(&ours, &cond(&[7, 0])));
        assert!(!quest_var_equal(&ours, &cond(&[2])));
        assert!(!quest_var_equal(&other, &cond(&[2, 0])));
        assert!(!quest_var_less(&other, &cond(&[2, 9])));
        assert!(quest_var_not_equal(&ours, &cond(&[2, 0, 901])));
        assert!(!quest_var_not_equal(&ours, &cond(&[2, -3, 901])));
        assert!(!quest_var_not_equal(&ours, &cond(&[2])));
        assert!(!quest_var_not_equal(&other, &cond(&[2, 0])));
    }

    #[test]
    fn quest_var_not_equal_reads_the_parent_its_third_param_names() {
        let mut harness = Harness::with_live_quest();
        let write = VarWrite {
            index: 2,
            value: -3,
            op: VarOp::Set,
        };
        write_quest_vars(&mut harness.world, harness.player, MAIN, &[write]).unwrap();
        let (world, player) = (&harness.world, harness.player);
        let ours = CondCx {
            world,
            player,
            quest: QUEST,
            main: MAIN,
        };
        let other = CondCx {
            main: MainQuestId(9999),
            ..ours
        };
        let named = |index, want, parent: MainQuestId| cond(&[index, want, i64::from(parent.0)]);

        assert!(quest_var_not_equal(&other, &named(2, 0, MAIN)));
        assert!(!quest_var_not_equal(&other, &named(2, -3, MAIN)));
        assert!(!quest_var_not_equal(&ours, &named(2, 0, MainQuestId(9999))));
        assert!(quest_var_not_equal(&ours, &named(2, 0, MainQuestId(0))));
        assert!(quest_var_equal(&ours, &named(2, -3, MainQuestId(9999))));
    }

    #[test]
    fn global_var_conds_compare_signed_against_the_row_default() {
        let mut harness = Harness::new();
        set_global_var(&mut harness.world, harness.player, 9001, -2);
        let (world, player) = (&harness.world, harness.player);
        let cx = CondCx {
            world,
            player,
            quest: QUEST,
            main: MAIN,
        };

        assert!(global_var_equal(&cx, &cond(&[9001, -2])));
        assert!(global_var_less(&cx, &cond(&[9001, -1])));
        assert!(global_var_equal(&cx, &cond(&[9002, 1])));
        assert!(global_var_greater(&cx, &cond(&[4242, -1])));
        assert!(!global_var_equal(&cx, &cond(&[9001])));
        assert!(global_var_not_equal(&cx, &cond(&[9001, 0])));
        assert!(!global_var_not_equal(&cx, &cond(&[9001, -2])));
        assert!(!global_var_not_equal(&cx, &cond(&[9002, 1])));
        assert!(!global_var_not_equal(&cx, &cond(&[9001])));
    }
}
