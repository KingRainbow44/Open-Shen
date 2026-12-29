//! The NPC opponent: behaviour trees over the engine's duel.

mod monster;
mod nodes;
mod planner;
mod plans;
mod targets;
mod tree;
mod xml;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use tracing::warn;

pub use nodes::{
    AiAction, CandidateParams, CardPlanParams, ChangeParams, ChangeSort, HandCardParams,
    HandDiceParams, HandSort, OnstageRevise, RebootParams, SkillPlanParams,
};
pub(crate) use planner::{VirtualDice, plan_skills};
pub use plans::PlanRevise;
pub(crate) use targets::{choose_accepts, free_play_targets};
pub use tree::{AiNode, AiTree, AiTrees, PhaseKind};

use crate::catalog::CardCatalog;
use crate::ids::{CardId, Controller};
use crate::ops::Operation;
use crate::state::{Duel, Field};
use nodes::Candidate;
use plans::{DiceCounts, Plan};

static REFUSED: AtomicU32 = AtomicU32::new(0);

/// Picks `who`'s operation while the duel waits for it.
///
/// Never one `apply` would refuse then.
pub fn decide(duel: &Duel, catalog: &CardCatalog, tree: &AiTree, who: Controller) -> Operation {
    let fallback = duel.default_operation(who);
    let choice = match duel.is_monster(who) {
        true => monster::monster_choice(duel, catalog, who),
        false => tree_choice(duel, catalog, tree, who),
    };

    let Some(op) = choice else {
        return fallback;
    };

    // The default operation stands in whenever the tree or its plan fails.
    match duel.clone().apply(catalog, who, op.clone(), duel.now) {
        Ok(_) => op,
        Err(error) => {
            let count = REFUSED.fetch_add(1, Ordering::Relaxed) + 1;
            if count == 1 || count.is_power_of_two() {
                warn!("AI choice {op:?} for {who:?} refused ({count} so far): {error}");
            }

            fallback
        }
    }
}

/// The tree's own choice, before `decide` tries it on a copy.
///
/// `None` when no node picks one.
pub fn tree_choice(
    duel: &Duel,
    catalog: &CardCatalog,
    tree: &AiTree,
    who: Controller,
) -> Option<Operation> {
    let phase = PhaseKind::of(duel.awaiting())?;
    let mut tick = Tick::new(duel, catalog, who, phase);
    tick.protected = &tree.protected;
    tick.run(&tree.root);

    tick.board.chosen
}

/// One decision: the duel as `who` acts in it, and a blackboard cleared per tick.
struct Tick<'a> {
    duel: &'a Duel,
    catalog: &'a CardCatalog,
    who: Controller,
    /// The deck's `protected_priority_list` by character card.
    protected: &'a BTreeMap<CardId, u32>,
    board: Blackboard,
}

static NO_PROTECTED: BTreeMap<CardId, u32> = BTreeMap::new();

impl<'a> Tick<'a> {
    fn new(duel: &'a Duel, catalog: &'a CardCatalog, who: Controller, phase: PhaseKind) -> Self {
        Self {
            duel,
            catalog,
            who,
            protected: &NO_PROTECTED,
            board: Blackboard::new(phase),
        }
    }

    fn field(&self) -> &'a Field {
        &self.duel.fields[self.who.index()]
    }

    /// The first operation a node picks is the decision, and nodes process at once.
    fn choose(&mut self, op: Operation) {
        self.board.chosen.get_or_insert(op);
    }
}

/// The global blackboard values, plus the integers `Assign` writes.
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
    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::script::{Place, Side};
    use crate::testing::{T0, create, in_main, setup, started, to_main, with_card};

    const SEEDS: u64 = 24;
    const MAX_OPERATIONS: usize = 600;
    const FREE_SWITCH: u32 = 900_001;

    /// Plays the duel out with the tree on both sides.
    ///
    /// Each choice it makes must be accepted.
    fn play_out(catalog: &CardCatalog, mut duel: Duel, seed: u64) {
        for _ in 0..MAX_OPERATIONS {
            if duel.outcome().is_some() {
                break;
            }

            let who = Controller::ALL
                .into_iter()
                .find(|controller| duel.awaiting().waits_for(*controller))
                .expect("an unfinished duel waits for someone");

            let chosen = tree_choice(&duel, catalog, AiTree::built_in(), who);
            if let Some(op) = chosen {
                let tried = duel.clone().apply(catalog, who, op.clone(), T0);
                assert!(
                    tried.is_ok(),
                    "seed {seed}: tree chose {op:?}, refused: {tried:?}"
                );
            }

            let op = decide(&duel, catalog, AiTree::built_in(), who);
            let applied = duel.apply(catalog, who, op.clone(), T0);

            assert!(applied.is_ok(), "seed {seed}: {op:?} refused: {applied:?}");
        }
    }

    #[test]
    fn the_tree_never_chooses_an_operation_apply_rejects() {
        let catalog = CardCatalog::for_tests().build();

        for seed in 0..SEEDS {
            play_out(&catalog, started(&catalog, setup(), seed), seed);
        }
    }

    #[test]
    fn the_tree_never_chooses_an_operation_apply_rejects_with_free_switches() {
        let modifier = r#""modifiers": [{"type": "ChangeCharacterReviseCost", "delta": -1}]"#;
        let catalog = with_card(
            CardCatalog::for_tests(),
            FREE_SWITCH,
            GcgCardType::OnStage,
            modifier,
        )
        .build();
        let combat = Place::CombatStatus { side: Side::Own };

        for seed in 0..SEEDS {
            let mut duel = started(&catalog, setup(), seed);
            to_main(&catalog, &mut duel, [0, 0]);
            for controller in Controller::ALL {
                create(&mut duel, &catalog, controller, FREE_SWITCH, combat);
            }

            play_out(&catalog, duel, seed);
        }
    }

    #[test]
    fn a_refused_choice_falls_back_to_the_default_operation() {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [0, 0]);
        let tree = AiTree {
            protected: BTreeMap::new(),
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
