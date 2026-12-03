use std::collections::BTreeMap;
use std::sync::OnceLock;

use open_shen_resources::GcgTables;
use serde::Deserialize;

use super::Tick;
use super::nodes::AiAction;
use super::xml;
use crate::catalog::CardCatalog;
use crate::error::AiError;
use crate::ids::{CardId, DeckId};
use crate::phase::Awaiting;
use crate::setup::DeckList;

/// Official `MAX_INCLUDE_RECURSIVE_DEPTH`: the parser refuses a node nested this deep.
pub(super) const MAX_NODE_LEVEL: usize = 99;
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
    pub fn of(awaiting: &Awaiting) -> Option<Self> {
        match awaiting {
            Awaiting::Redraw { .. } => Some(Self::Draw),
            Awaiting::SelectOnStage { .. } | Awaiting::DieSelect { .. } => {
                Some(Self::ChangeOnstage)
            }
            Awaiting::Reroll { .. } => Some(Self::Reroll),
            Awaiting::Action { .. } => Some(Self::Action),
            Awaiting::Discover { .. } | Awaiting::Prep { .. } | Awaiting::Nothing => None,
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

/// One NPC deck's tree, its includes inlined, and the deck's protected priority per character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiTree {
    pub(super) root: AiNode,
    /// Official `getDeckCardProtectedPriority`; a character without one reads 0.
    pub(super) protected: BTreeMap<CardId, u32>,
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

        Ok(Self {
            root,
            protected: BTreeMap::new(),
        })
    }
}

/// The pack's trees by NPC deck: `Server/Gcg/DeckAi.json` rows over `Server/Gcg/Ai/*.xml`.
#[derive(Clone, Debug)]
pub struct AiTrees {
    decks: BTreeMap<DeckId, AiTree>,
    default: AiTree,
}

impl Default for AiTrees {
    fn default() -> Self {
        Self {
            decks: BTreeMap::new(),
            default: AiTree::reconstructed().clone(),
        }
    }
}

impl AiTrees {
    /// Each `DeckAi` row's tree file; a file missing or unreadable leaves its decks on `default`.
    pub fn load(tables: &GcgTables, catalog: &CardCatalog) -> (Self, Vec<AiError>) {
        let mut roots: BTreeMap<&str, Option<AiNode>> = BTreeMap::new();
        let mut errors = Vec::new();
        let mut decks = BTreeMap::new();
        for row in tables.deck_ais.iter() {
            let name = row.behavior_tree.as_str();
            let root = roots.entry(name).or_insert_with(|| {
                let parsed = match tables.ai_trees.get(name) {
                    Some(bytes) => xml::parse(name, bytes),
                    None => Err(AiError::MissingTree(name.to_owned())),
                };
                parsed.map_err(|error| errors.push(error)).ok()
            });
            let Some(root) = root else {
                continue;
            };

            let deck = DeckId(row.deck_id);
            let tree = AiTree {
                root: root.clone(),
                protected: protected_priorities(catalog.deck(deck), &row.protect_priority),
            };
            decks.insert(deck, tree);
        }

        let trees = Self {
            decks,
            ..Self::default()
        };

        (trees, errors)
    }

    /// The deck's tree, or `default` for a deck with no `DeckAi` row.
    pub fn for_deck(&self, deck: DeckId) -> &AiTree {
        self.decks.get(&deck).unwrap_or(&self.default)
    }
}

/// Official `rewriteDeckConfig`: `priorities[i]` belongs to the deck's `characterList[i]`.
fn protected_priorities(deck: Option<&DeckList>, priorities: &[u32]) -> BTreeMap<CardId, u32> {
    let Some(deck) = deck else {
        return BTreeMap::new();
    };

    deck.characters
        .iter()
        .copied()
        .zip(priorities.iter().copied())
        .collect()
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
    use open_shen_resources::{GcgDeckAiRow, GcgDeckRow, Table};

    use super::*;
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

    const HARD_XML: &str = r#"<root entry_id="main"><BehaviorTree ID="main"><Selector>
        <Action name="ActionSortAndExecPlan"/></Selector></BehaviorTree></root>"#;

    /// The test catalog's tables with NPC deck 7 (Cryo, Hydro, Pyro) and these `DeckAi` rows.
    fn tables(rows: &[(u32, &str, &[u32])]) -> GcgTables {
        let mut tables = CardCatalog::for_tests().tables();
        let deck = GcgDeckRow {
            id: 7,
            character_list: vec![1101, 1201, 1301],
            card_list: Vec::new(),
            reserve: Vec::new(),
        };
        tables.decks = Table::from_rows("decks", vec![deck]).unwrap();
        let rows = rows.iter().map(|(deck, tree, priorities)| GcgDeckAiRow {
            deck_id: *deck,
            behavior_tree: (*tree).to_owned(),
            protect_priority: priorities.to_vec(),
        });
        tables.deck_ais = Table::from_rows("deck ai", rows.collect()).unwrap();
        tables.ai_trees = files(&[("ai_hard", HARD_XML)]);

        tables
    }

    #[test]
    fn a_deck_with_a_row_plays_its_tree_and_any_other_deck_the_default() {
        let tables = tables(&[(7, "ai_hard", &[])]);
        let catalog = CardCatalog::load(&tables).unwrap();

        let (trees, errors) = AiTrees::load(&tables, &catalog);

        assert!(errors.is_empty(), "{errors:?}");
        let sort = AiNode::Action(AiAction::SortAndExecPlan);
        assert_eq!(trees.for_deck(DeckId(7)).root, AiNode::Selector(vec![sort]));
        assert_eq!(trees.for_deck(DeckId(8)), AiTree::reconstructed());
    }

    #[test]
    fn protected_priorities_pair_with_the_decks_characters_in_order() {
        let tables = tables(&[(7, "ai_hard", &[2, 0, 1])]);
        let catalog = CardCatalog::load(&tables).unwrap();

        let (trees, _) = AiTrees::load(&tables, &catalog);

        let protected = &trees.for_deck(DeckId(7)).protected;
        let expected = [(CardId(1101), 2), (CardId(1201), 0), (CardId(1301), 1)];
        assert_eq!(*protected, BTreeMap::from(expected));
    }

    #[test]
    fn a_shorter_priority_list_covers_only_the_first_characters() {
        let deck = DeckList {
            characters: vec![CardId(1101), CardId(1201)],
            cards: Vec::new(),
        };

        let protected = protected_priorities(Some(&deck), &[5]);

        assert_eq!(protected, BTreeMap::from([(CardId(1101), 5)]));
    }

    #[test]
    fn a_row_naming_a_tree_the_pack_lacks_leaves_only_its_deck_on_the_default() {
        let tables = tables(&[(7, "ai_missing", &[]), (8, "ai_hard", &[])]);
        let catalog = CardCatalog::load(&tables).unwrap();

        let (trees, errors) = AiTrees::load(&tables, &catalog);

        assert!(
            matches!(errors.as_slice(), [AiError::MissingTree(tree)] if tree == "ai_missing"),
            "{errors:?}"
        );
        assert_eq!(trees.for_deck(DeckId(7)), AiTree::reconstructed());
        assert_ne!(trees.for_deck(DeckId(8)), AiTree::reconstructed());
    }

    #[test]
    fn an_unreadable_tree_is_reported_once_and_leaves_only_its_decks_on_the_default() {
        let mut tables = tables(&[(7, "ai_odd", &[]), (8, "ai_hard", &[]), (9, "ai_odd", &[])]);
        tables.ai_trees.insert(
            "ai_odd".to_owned(),
            b"<root entry_id=\"main\"/>".as_slice().into(),
        );
        let catalog = CardCatalog::load(&tables).unwrap();

        let (trees, errors) = AiTrees::load(&tables, &catalog);

        assert!(
            matches!(errors.as_slice(), [AiError::BadXml { tree, .. }] if tree == "ai_odd"),
            "{errors:?}"
        );
        assert_eq!(trees.for_deck(DeckId(7)), AiTree::reconstructed());
        assert_eq!(trees.for_deck(DeckId(9)), AiTree::reconstructed());
        assert_ne!(trees.for_deck(DeckId(8)), AiTree::reconstructed());
    }
}
