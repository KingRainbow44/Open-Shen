use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use super::Tick;
use super::nodes::AiAction;
use crate::error::AiError;
use crate::ids::DeckId;
use crate::phase::Awaiting;

/// Official `MAX_INCLUDE_RECURSIVE_DEPTH`: the parser refuses a node nested this deep.
const MAX_NODE_LEVEL: usize = 99;
/// Far past any real tree; a diamond of includes would otherwise inline exponentially.
const MAX_INLINED_NODES: usize = 65_536;
const DEFAULT_TREE: &str = "default";
const RECONSTRUCTED: &str = include_str!("default.json");

/// A behaviour tree node in the `Server/Gcg/Ai/` schema, named after the official node classes.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub enum AiNode {
    Sequence(Vec<AiNode>),
    Selector(Vec<AiNode>),
    /// Runs the arm whose value the blackboard holds under `on`; fails without one.
    Switch {
        on: String,
        arms: Vec<(i32, AiNode)>,
    },
    ForceSuccess(Box<AiNode>),
    /// Another tree's file stem, inlined at load.
    Subtree(String),
    /// Official `ConditionCheckIs*Phase`; succeeds in any of the listed phases.
    PhaseCheck(Vec<PhaseKind>),
    Assign {
        key: String,
        value: i32,
    },
    Action(AiAction),
}

/// Official `BlackboardInnerPhaseType`.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum PhaseKind {
    Reroll,
    Action,
    ChangeOnstage,
    Draw,
}

impl PhaseKind {
    /// Official `convertToBlackboardPhase` for the duel's wait.
    pub(super) fn of(awaiting: &Awaiting) -> Option<Self> {
        match awaiting {
            Awaiting::Redraw { .. } => Some(Self::Draw),
            Awaiting::SelectOnStage { .. } | Awaiting::DieSelect { .. } => {
                Some(Self::ChangeOnstage)
            }
            Awaiting::Reroll { .. } => Some(Self::Reroll),
            Awaiting::Action { .. } => Some(Self::Action),
            Awaiting::Discover { .. } | Awaiting::Nothing => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Success,
    Failure,
}

impl From<bool> for Status {
    fn from(success: bool) -> Self {
        if success {
            Self::Success
        } else {
            Self::Failure
        }
    }
}

/// One loaded tree, its includes inlined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiTree {
    pub(super) root: AiNode,
}

impl AiTree {
    /// The built-in `ai/default.json`, reconstructed from the official node set.
    pub fn reconstructed() -> &'static AiTree {
        static TREE: OnceLock<AiTree> = OnceLock::new();

        TREE.get_or_init(|| {
            let files =
                BTreeMap::from([(DEFAULT_TREE.to_owned(), RECONSTRUCTED.as_bytes().into())]);
            Self::load(DEFAULT_TREE, &files).expect("the built-in default tree loads")
        })
    }

    fn load(name: &str, files: &BTreeMap<String, Box<[u8]>>) -> Result<Self, AiError> {
        let mut budget = MAX_INLINED_NODES;
        let root = inline(parse(name, files)?, files, name, 0, &mut budget)?;

        Ok(Self { root })
    }
}

/// The pack's trees by NPC deck: `Server/Gcg/Ai/<name>.json` and `Server/Gcg/AiDecks.json`.
#[derive(Clone, Debug)]
pub struct AiTrees {
    decks: BTreeMap<DeckId, AiTree>,
    default: AiTree,
}

impl AiTrees {
    /// `trees` by file stem; `decks` reads `{"<deck id>": "<tree name>"}`.
    pub fn load(trees: &BTreeMap<String, Box<[u8]>>, decks: &[u8]) -> Result<Self, AiError> {
        let names: BTreeMap<String, String> =
            serde_json::from_slice(decks).map_err(AiError::BadDecks)?;
        let mut by_deck = BTreeMap::new();
        for (deck, name) in names {
            let Ok(deck) = deck.parse() else {
                return Err(AiError::BadDeckId(deck));
            };
            by_deck.insert(DeckId(deck), AiTree::load(&name, trees)?);
        }

        let default = if trees.contains_key(DEFAULT_TREE) {
            AiTree::load(DEFAULT_TREE, trees)?
        } else {
            AiTree::reconstructed().clone()
        };

        Ok(Self {
            decks: by_deck,
            default,
        })
    }

    /// The deck's tree, or `default` for a deck with no entry.
    pub fn for_deck(&self, deck: DeckId) -> &AiTree {
        self.decks.get(&deck).unwrap_or(&self.default)
    }
}

fn parse(name: &str, files: &BTreeMap<String, Box<[u8]>>) -> Result<AiNode, AiError> {
    let bytes = files
        .get(name)
        .ok_or_else(|| AiError::MissingTree(name.to_owned()))?;

    serde_json::from_slice(bytes).map_err(|source| AiError::BadTree {
        tree: name.to_owned(),
        source,
    })
}

/// Replaces each `Subtree` with its file's root; an include cycle runs into the depth limit.
fn inline(
    node: AiNode,
    files: &BTreeMap<String, Box<[u8]>>,
    tree: &str,
    level: usize,
    budget: &mut usize,
) -> Result<AiNode, AiError> {
    if level >= MAX_NODE_LEVEL {
        return Err(AiError::TooDeep(tree.to_owned()));
    }
    *budget = budget
        .checked_sub(1)
        .ok_or_else(|| AiError::TooLarge(tree.to_owned()))?;
    let mut deeper = |child: AiNode| inline(child, files, tree, level + 1, &mut *budget);

    let inlined = match node {
        AiNode::Sequence(children) => AiNode::Sequence(all(children, &mut deeper)?),
        AiNode::Selector(children) => AiNode::Selector(all(children, &mut deeper)?),
        AiNode::Switch { on, arms } => {
            let arms = arms
                .into_iter()
                .map(|(value, arm)| Ok((value, deeper(arm)?)))
                .collect::<Result<_, AiError>>()?;
            AiNode::Switch { on, arms }
        }
        AiNode::ForceSuccess(child) => AiNode::ForceSuccess(Box::new(deeper(*child)?)),
        AiNode::Subtree(include) => deeper(parse(&include, files)?)?,
        leaf => leaf,
    };

    Ok(inlined)
}

fn all(
    children: Vec<AiNode>,
    deeper: impl FnMut(AiNode) -> Result<AiNode, AiError>,
) -> Result<Vec<AiNode>, AiError> {
    children.into_iter().map(deeper).collect()
}

impl Tick<'_> {
    /// Official node semantics; no node of this engine ever reports `RUNNING`.
    pub(super) fn run(&mut self, node: &AiNode) -> Status {
        match node {
            AiNode::Sequence(children) => Status::from(
                children
                    .iter()
                    .all(|child| self.run(child) == Status::Success),
            ),
            AiNode::Selector(children) => Status::from(
                children
                    .iter()
                    .any(|child| self.run(child) == Status::Success),
            ),
            AiNode::Switch { on, arms } => {
                let value = self.board.ints.get(on).copied();
                match arms.iter().find(|(case, _)| Some(*case) == value) {
                    Some((_, arm)) => self.run(arm),
                    None => Status::Failure,
                }
            }
            AiNode::ForceSuccess(child) => {
                self.run(child);
                Status::Success
            }
            // Only a tree built by hand can still hold one; loading inlines them.
            AiNode::Subtree(_) => Status::Failure,
            AiNode::PhaseCheck(phases) => Status::from(phases.contains(&self.board.phase)),
            AiNode::Assign { key, value } => {
                self.board.ints.insert(key.clone(), *value);
                Status::Success
            }
            AiNode::Action(action) => {
                self.act(action);
                Status::Success
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::CardCatalog;
    use crate::ids::Controller;
    use crate::testing::in_main;

    fn assign(key: &str) -> AiNode {
        AiNode::Assign {
            key: key.to_owned(),
            value: 1,
        }
    }

    fn files(trees: &[(&str, &str)]) -> BTreeMap<String, Box<[u8]>> {
        trees
            .iter()
            .map(|(name, json)| ((*name).to_owned(), json.as_bytes().into()))
            .collect()
    }

    /// Runs `node` for A in Main and returns what it left on the blackboard.
    fn ran(node: AiNode) -> (Status, BTreeMap<String, i32>) {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [0, 0]);
        let mut tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);

        let status = tick.run(&node);

        (status, tick.board.ints)
    }

    #[test]
    fn a_selector_stops_at_the_first_succeeding_child() {
        let node = AiNode::Selector(vec![
            AiNode::PhaseCheck(vec![PhaseKind::Draw]),
            assign("first"),
            assign("second"),
        ]);

        let (status, ints) = ran(node);

        assert_eq!(status, Status::Success);
        assert!(ints.contains_key("first"));
        assert!(!ints.contains_key("second"));
    }

    #[test]
    fn a_sequence_fails_at_the_first_failing_child() {
        let node = AiNode::Sequence(vec![
            assign("first"),
            AiNode::PhaseCheck(vec![PhaseKind::Reroll, PhaseKind::Draw]),
            assign("second"),
        ]);

        let (status, ints) = ran(node);

        assert_eq!(status, Status::Failure);
        assert!(ints.contains_key("first"));
        assert!(!ints.contains_key("second"));
    }

    #[test]
    fn a_switch_runs_the_arm_the_blackboard_names() {
        let node = AiNode::Sequence(vec![
            AiNode::Assign {
                key: "case".to_owned(),
                value: 2,
            },
            AiNode::Switch {
                on: "case".to_owned(),
                arms: vec![(1, assign("one")), (2, assign("two"))],
            },
        ]);

        let (status, ints) = ran(node);

        assert_eq!(status, Status::Success);
        assert!(ints.contains_key("two"));
        assert!(!ints.contains_key("one"));
    }

    #[test]
    fn a_subtree_include_is_inlined_at_load() {
        let files = files(&[
            ("main", r#"{"Selector": [{"Subtree": "leaf"}]}"#),
            ("leaf", r#"{"Action": "DoPass"}"#),
        ]);

        let tree = AiTree::load("main", &files).unwrap();

        let pass = AiNode::Action(AiAction::DoPass);
        assert_eq!(tree.root, AiNode::Selector(vec![pass]));
    }

    #[test]
    fn a_subtree_include_past_the_depth_limit_fails() {
        let files = files(&[("loop", r#"{"Sequence": [{"Subtree": "loop"}]}"#)]);

        let loaded = AiTree::load("loop", &files);

        assert!(matches!(loaded, Err(AiError::TooDeep(tree)) if tree == "loop"));
    }

    #[test]
    fn includes_that_inline_past_the_node_limit_fail() {
        let doubled = |name: &str, next: &str| {
            let include = format!(r#"{{"Subtree": "{next}"}}"#);
            let json = format!(r#"{{"Sequence": [{include}, {include}]}}"#);
            (name.to_owned(), json.into_bytes().into_boxed_slice())
        };
        let mut files: BTreeMap<String, Box<[u8]>> = (0..20)
            .map(|level| doubled(&format!("t{level}"), &format!("t{}", level + 1)))
            .collect();
        files.insert(
            "t20".to_owned(),
            br#"{"Action": "DoPass"}"#.as_slice().into(),
        );

        let loaded = AiTree::load("t0", &files);

        assert!(matches!(loaded, Err(AiError::TooLarge(tree)) if tree == "t0"));
    }

    #[test]
    fn a_deck_id_that_is_not_a_number_fails_the_load() {
        let loaded = AiTrees::load(&BTreeMap::new(), br#"{"seven": "aggro"}"#);

        assert!(matches!(loaded, Err(AiError::BadDeckId(deck)) if deck == "seven"));
    }

    #[test]
    fn a_deck_without_a_tree_entry_uses_the_default_tree() {
        let files = files(&[("aggro", r#"{"Action": "SortAndExecPlan"}"#)]);

        let trees = AiTrees::load(&files, br#"{"7": "aggro"}"#).unwrap();

        let aggro = AiNode::Action(AiAction::SortAndExecPlan);
        assert_eq!(trees.for_deck(DeckId(7)).root, aggro);
        assert_eq!(trees.for_deck(DeckId(8)), AiTree::reconstructed());
    }
}
