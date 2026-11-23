//! The NPC opponent: official `card_ai` behaviour trees over the engine's duel.

mod nodes;
mod plans;
mod tree;

use std::collections::BTreeMap;

pub use nodes::{
    AiAction, CandidateParams, CardPlanParams, ChangeParams, ChangeSort, HandCardParams,
    HandDiceParams, HandSort, OnstageRevise, RebootParams, SkillPlanParams,
};
pub use plans::PlanRevise;
pub use tree::{AiNode, AiTree, AiTrees, PhaseKind};

use crate::catalog::CardCatalog;
use crate::ids::{CardId, Controller};
use crate::ops::Operation;
use crate::state::{Duel, Field};
use nodes::Candidate;
use plans::{DiceCounts, Plan};

/// Picks `who`'s operation while the duel waits for it; never one `apply` would refuse then.
pub fn decide(duel: &Duel, catalog: &CardCatalog, tree: &AiTree, who: Controller) -> Operation {
    let fallback = duel.default_operation(who);
    let Some(phase) = PhaseKind::of(duel.awaiting()) else {
        return fallback;
    };

    let mut tick = Tick::new(duel, catalog, who, phase);
    tick.run(&tree.root);

    // Official `doDefaultOp` stands in whenever the tree or its plan fails.
    match tick.board.chosen {
        Some(op) if accepted(duel, catalog, who, &op) => op,
        _ => fallback,
    }
}

/// Whether `apply` takes `op` now, tried on a copy so the duel is untouched.
fn accepted(duel: &Duel, catalog: &CardCatalog, who: Controller, op: &Operation) -> bool {
    duel.clone()
        .apply(catalog, who, op.clone(), duel.now)
        .is_ok()
}

/// One decision: the duel as `who` acts in it, and a blackboard as official `tickRoot` clears it.
struct Tick<'a> {
    duel: &'a Duel,
    catalog: &'a CardCatalog,
    who: Controller,
    board: Blackboard,
}

impl<'a> Tick<'a> {
    fn new(duel: &'a Duel, catalog: &'a CardCatalog, who: Controller, phase: PhaseKind) -> Self {
        Self {
            duel,
            catalog,
            who,
            board: Blackboard::new(phase),
        }
    }

    fn field(&self) -> &'a Field {
        &self.duel.fields[self.who.index()]
    }

    /// The first operation a node picks is the decision, as official nodes `process` at once.
    fn choose(&mut self, op: Operation) {
        self.board.chosen.get_or_insert(op);
    }
}

/// Official `BLACK_BOARD_GLOBAL_KEY_*` values, plus the integers `Assign` writes.
struct Blackboard {
    phase: PhaseKind,
    ints: BTreeMap<String, i32>,
    reserved_dice: DiceCounts,
    reserved_cards: BTreeMap<CardId, u32>,
    candidates: Vec<Candidate>,
    plans: Vec<Plan>,
    chosen: Option<Operation>,
}

impl Blackboard {
    fn new(phase: PhaseKind) -> Self {
        Self {
            phase,
            ints: BTreeMap::new(),
            reserved_dice: DiceCounts::new(),
            reserved_cards: BTreeMap::new(),
            candidates: Vec::new(),
            plans: Vec::new(),
            chosen: None,
        }
    }
}

/// Takes one from `key`'s count if any is left.
fn take_one<K: Ord>(counts: &mut BTreeMap<K, u32>, key: &K) -> bool {
    match counts.get_mut(key) {
        Some(count) if *count > 0 => {
            *count -= 1;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{T0, in_main, setup, started};

    const SEEDS: u64 = 24;
    const MAX_OPERATIONS: usize = 600;

    #[test]
    fn ai_never_returns_an_operation_apply_rejects() {
        let catalog = CardCatalog::for_tests().build();

        for seed in 0..SEEDS {
            let mut duel = started(&catalog, setup(), seed);
            for _ in 0..MAX_OPERATIONS {
                if duel.outcome().is_some() {
                    break;
                }
                let who = Controller::ALL
                    .into_iter()
                    .find(|controller| duel.awaiting().waits_for(*controller))
                    .expect("an unfinished duel waits for someone");

                let op = decide(&duel, &catalog, AiTree::reconstructed(), who);
                let applied = duel.apply(&catalog, who, op.clone(), T0);

                assert!(applied.is_ok(), "seed {seed}: {op:?} refused: {applied:?}");
            }
        }
    }

    #[test]
    fn a_refused_choice_falls_back_to_the_default_operation() {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [0, 0]);
        let tree = AiTree {
            root: AiNode::Sequence(vec![
                AiNode::Action(AiAction::GenCandidateOnstageCharacter(
                    CandidateParams::default(),
                )),
                AiNode::Action(AiAction::SelectOnstage),
            ]),
        };

        let op = decide(&duel, &catalog, &tree, Controller::A);

        assert_eq!(op, Operation::Pass);
    }
}
