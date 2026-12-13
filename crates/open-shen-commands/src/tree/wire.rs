//! The flat, serialisable form of a command tree, as GM talk and node carry it.

use open_shen_i18n::Locale;
use open_shen_types::PermissionNode;
use serde::{Deserialize, Serialize};

use crate::arg::ArgType;
use crate::registry::RegistryError;
use crate::tree::{CommandTree, NamedParam, Node, NodeId, NodeKind, RunId, TargetRule, localized};

pub const MAX_NODES: usize = 1024;

/// The deepest a node may sit, so no check or walk over a tree recurses without end.
pub const MAX_DEPTH: usize = 32;

/// Aliases, parameters and choice names across a tree; the checks are quadratic in them.
pub const MAX_ELEMENTS: usize = 4096;

/// Longest name, alias, prefix, choice or hint.
pub const MAX_WORD_BYTES: usize = 128;

pub const MAX_SUMMARY_BYTES: usize = 500;

/// One command, index 0 its literal; every child comes after its parent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlatTree {
    pub target: TargetRule,
    pub nodes: Vec<FlatNode>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlatNode {
    #[serde(flatten)]
    pub kind: NodeKind,
    pub children: Vec<u32>,
    pub executable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<PermissionNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires: Option<PermissionNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named: Vec<NamedParam>,
    #[serde(default, skip_serializing_if = "str::is_empty")]
    pub summary: Box<str>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum WireError {
    #[error("the tree has no nodes")]
    Empty,
    #[error("node 0 is not a literal")]
    RootNotLiteral,
    #[error("the tree has {0} nodes, over {MAX_NODES}")]
    TooBig(usize),
    #[error("node {0} lists a child that is not after it")]
    BadChild(u32),
    #[error("node {0} has no parent before it")]
    Orphan(u32),
    #[error("node {0} has two parents")]
    TwoParents(u32),
    #[error("node {0} sits deeper than {MAX_DEPTH}")]
    TooDeep(u32),
    #[error("the tree has {0} aliases, parameters and choices, over {MAX_ELEMENTS}")]
    TooManyElements(usize),
    #[error(
        "node {0} has a name over {MAX_WORD_BYTES} bytes or a summary over {MAX_SUMMARY_BYTES}"
    )]
    TooLong(u32),
    #[error(transparent)]
    Invalid(#[from] RegistryError),
}

impl<H> CommandTree<H> {
    pub fn flatten(&self) -> FlatTree {
        let nodes = self
            .nodes()
            .iter()
            .map(|node| FlatNode {
                kind: node.kind.clone(),
                children: node.children.iter().map(|child| child.0).collect(),
                executable: node.run.is_some(),
                permission: node.permission.clone(),
                requires: node.requires.clone(),
                named: node.named.clone(),
                summary: node.summary.clone(),
            })
            .collect();

        FlatTree { target: self.target(), nodes }
    }
}

impl FlatTree {
    /// Every summary read in `locale`, for a frontend that shows them as they come.
    pub fn localized(mut self, locale: Locale) -> Self {
        for node in &mut self.nodes {
            node.summary = localized(&node.summary, locale).into();
            for param in &mut node.named {
                param.summary = param.summary_in(locale).into();
            }
        }

        self
    }

    /// FNV-1a over a fixed encoding of everything but summaries, so a reword keeps the hash.
    pub fn hash(&self) -> u64 {
        let mut hash = Hash::default();
        hash.text(self.target.name());
        for node in &self.nodes {
            node.feed(&mut hash);
        }

        hash.0
    }

    /// A tree whose handlers only mean "route it", held to every rule a registered one is.
    pub fn into_tree(self) -> Result<CommandTree<()>, WireError> {
        let first = self.nodes.first().ok_or(WireError::Empty)?;
        if !matches!(first.kind, NodeKind::Literal { .. }) {
            return Err(WireError::RootNotLiteral);
        }

        if self.nodes.len() > MAX_NODES {
            return Err(WireError::TooBig(self.nodes.len()));
        }

        self.check_sizes()?;
        self.check_shape()?;

        let mut runs = Vec::new();
        let nodes = self
            .nodes
            .into_iter()
            .map(|flat| {
                let run = flat.executable.then(|| {
                    runs.push(());
                    RunId(runs.len() as u32 - 1)
                });

                Node {
                    kind: flat.kind,
                    children: flat.children.into_iter().map(NodeId).collect(),
                    run,
                    permission: flat.permission,
                    requires: flat.requires,
                    named: flat.named,
                    summary: flat.summary,
                }
            })
            .collect();

        let tree = CommandTree::from_parts(nodes, runs, self.target);
        tree.check()?;

        Ok(tree)
    }

    /// Every name within `MAX_WORD_BYTES`, every summary within `MAX_SUMMARY_BYTES`.
    fn check_sizes(&self) -> Result<(), WireError> {
        let choices = |ty: &ArgType| ty.choice_names().map_or(0, <[_]>::len);
        let mut elements = 0;
        for (index, node) in (0..).zip(&self.nodes) {
            let mut words = vec![node.kind.name()];
            let mut summaries = vec![node.summary.as_ref()];
            match &node.kind {
                NodeKind::Literal { aliases, .. } => {
                    elements += aliases.len();
                    words.extend(aliases.iter().map(AsRef::as_ref));
                }
                NodeKind::Argument { ty, .. } => {
                    elements += choices(ty);
                    words.extend(ty.texts());
                }
            }

            for param in &node.named {
                elements += 1 + choices(&param.ty);
                words.extend([param.prefix.as_ref(), param.name.as_ref()]);
                words.extend(param.ty.texts());
                summaries.push(&param.summary);
            }

            let long_word = words.iter().any(|word| word.len() > MAX_WORD_BYTES);
            let long_summary = summaries.iter().any(|text| text.len() > MAX_SUMMARY_BYTES);
            if long_word || long_summary {
                return Err(WireError::TooLong(index));
            }
        }

        match elements > MAX_ELEMENTS {
            true => Err(WireError::TooManyElements(elements)),
            false => Ok(()),
        }
    }

    /// Every node but the root has exactly one parent, before it, at most `MAX_DEPTH` down.
    fn check_shape(&self) -> Result<(), WireError> {
        let len = self.nodes.len() as u32;
        let mut depths: Vec<Option<usize>> = vec![None; self.nodes.len()];
        depths[0] = Some(0);

        for (index, node) in (0..).zip(&self.nodes) {
            let Some(depth) = depths[index as usize] else {
                return Err(WireError::Orphan(index));
            };

            for child in &node.children {
                if *child <= index || *child >= len {
                    return Err(WireError::BadChild(index));
                }

                let slot = &mut depths[*child as usize];
                if slot.is_some() {
                    return Err(WireError::TwoParents(*child));
                }

                if depth + 1 > MAX_DEPTH {
                    return Err(WireError::TooDeep(*child));
                }

                *slot = Some(depth + 1);
            }
        }

        Ok(())
    }
}

impl ArgType {
    /// The hint, choice prefix and choice names a type carries.
    fn texts(&self) -> Vec<&str> {
        match self {
            Self::Word { hint } => vec![hint],
            Self::Choice { names, prefix } => {
                let names = names.iter().map(AsRef::as_ref);
                prefix.as_deref().into_iter().chain(names).collect()
            }
            Self::Repeat { element, .. } => element.texts(),
            _ => Vec::new(),
        }
    }
}

/// FNV-1a 64: fixed constants, so the value never changes between builds or platforms.
struct Hash(u64);

impl Default for Hash {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Hash {
    fn byte(&mut self, byte: u8) {
        self.0 ^= u64::from(byte);
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.number(bytes.len() as u64);
        bytes.iter().for_each(|byte| self.byte(*byte));
    }

    fn number(&mut self, value: u64) {
        value.to_le_bytes().iter().for_each(|byte| self.byte(*byte));
    }

    fn text(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }

    fn optional(&mut self, text: Option<&str>) {
        self.byte(u8::from(text.is_some()));
        self.text(text.unwrap_or_default());
    }
}

impl FlatNode {
    fn feed(&self, hash: &mut Hash) {
        match &self.kind {
            NodeKind::Literal { name, aliases } => {
                hash.text("literal");
                hash.text(name);
                hash.number(aliases.len() as u64);
                aliases.iter().for_each(|alias| hash.text(alias));
            }
            NodeKind::Argument { name, ty } => {
                hash.text("argument");
                hash.text(name);
                feed_type(ty, hash);
            }
        }

        hash.number(self.children.len() as u64);
        self.children
            .iter()
            .for_each(|child| hash.number(u64::from(*child)));
        hash.byte(u8::from(self.executable));
        hash.optional(self.permission.as_ref().map(|node| node.as_str()));
        hash.optional(self.requires.as_ref().map(|node| node.as_str()));
        hash.number(self.named.len() as u64);
        for param in &self.named {
            hash.text(&param.prefix);
            hash.text(&param.name);
            feed_type(&param.ty, hash);
            hash.optional(param.requires.as_ref().map(|node| node.as_str()));
        }
    }
}

/// Tags are the serde names, so the hash and the JSON change together.
fn feed_type(ty: &ArgType, hash: &mut Hash) {
    match ty {
        ArgType::Int { min, max } => {
            hash.text("int");
            hash.number(*min as u64);
            hash.number(*max as u64);
        }
        ArgType::Float { min, max } => {
            hash.text("float");
            hash.number(u64::from(min.to_bits()));
            hash.number(u64::from(max.to_bits()));
        }
        ArgType::Duration { min, max } => {
            hash.text("duration");
            hash.number(*min as u64);
            hash.number(*max as u64);
        }
        ArgType::Word { hint } => {
            hash.text("word");
            hash.text(hint);
        }
        ArgType::Choice { names, prefix } => {
            hash.text("choice");
            hash.number(names.len() as u64);
            names.iter().for_each(|name| hash.text(name));
            hash.optional(prefix.as_deref());
        }
        ArgType::Lookup { key, checked } => {
            hash.text("lookup");
            hash.text(key.name());
            hash.byte(u8::from(*checked));
        }
        ArgType::Player => hash.text("player"),
        ArgType::Position => hash.text("position"),
        ArgType::Location => hash.text("location"),
        ArgType::Greedy { max_chars } => {
            hash.text("greedy");
            hash.number(*max_chars as u64);
        }
        ArgType::Repeat { element, min } => {
            hash.text("repeat");
            hash.number(*min as u64);
            feed_type(element, hash);
        }
        ArgType::Unknown => hash.text("unknown"),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::PermissionSet;

    use super::*;
    use crate::parse::TargetSource;
    use crate::testing;

    fn spawn() -> FlatTree {
        let registry = testing::registry();
        registry
            .commands()
            .iter()
            .find(|tree| tree.name() == "spawn")
            .unwrap()
            .flatten()
    }

    #[test]
    fn a_flat_node_reads_as_the_plan_shows_it() {
        let registry = testing::registry();
        let give = registry
            .commands()
            .iter()
            .find(|tree| tree.name() == "give")
            .unwrap()
            .flatten();

        let json = serde_json::to_value(&give).unwrap();

        assert_eq!(
            json["nodes"][0],
            serde_json::json!({
                "kind": "literal",
                "name": "give",
                "aliases": ["g"],
                "children": [1],
                "executable": false,
                "permission": "command.give",
                "summary": "Give an item to a player.",
            })
        );
        assert_eq!(
            json["nodes"][2],
            serde_json::json!({
                "kind": "argument",
                "name": "item",
                "type": { "id": "lookup", "key": "item", "checked": true },
                "children": [3],
                "executable": true,
            })
        );
    }

    #[test]
    fn a_tree_survives_json_and_back() {
        let flat = spawn();

        let json = serde_json::to_string(&flat).unwrap();
        let read: FlatTree = serde_json::from_str(&json).unwrap();

        assert_eq!(read, flat);
        assert_eq!(read.clone().into_tree().unwrap().flatten(), flat);
    }

    #[test]
    fn the_hash_ignores_summaries_but_not_shape() {
        let flat = spawn();
        let mut reworded = flat.clone();
        reworded.nodes[0].summary = "Something else.".into();
        let mut reshaped = flat.clone();
        reshaped.nodes[1].kind = NodeKind::Literal { name: "creature".into(), aliases: Vec::new() };

        assert_eq!(reworded.hash(), flat.hash());
        assert_ne!(reshaped.hash(), flat.hash());
        assert_eq!(flat.hash(), spawn().hash());
    }

    #[test]
    fn a_broken_tree_is_refused() {
        let flat = spawn();
        let broken = |change: fn(&mut FlatTree)| {
            let mut tree = flat.clone();
            change(&mut tree);
            tree.into_tree().err()
        };

        assert_eq!(broken(|tree| tree.nodes.clear()), Some(WireError::Empty));
        assert_eq!(
            broken(|tree| tree.nodes[0].kind = tree.nodes[2].kind.clone()),
            Some(WireError::RootNotLiteral)
        );
        assert_eq!(
            broken(|tree| tree.nodes[1].children.push(0)),
            Some(WireError::BadChild(1))
        );
        assert_eq!(
            broken(|tree| tree.nodes[1].children.push(99)),
            Some(WireError::BadChild(1))
        );
        assert_eq!(
            broken(|tree| tree.nodes[0].children.truncate(1)),
            Some(WireError::Orphan(5))
        );
        assert_eq!(
            broken(|tree| tree.nodes[1].children.push(7)),
            Some(WireError::TwoParents(7))
        );
        assert_eq!(
            broken(|tree| {
                let last = tree.nodes.len() - 1;
                tree.nodes[last].executable = false;
            }),
            Some(WireError::Invalid(RegistryError::DeadEnd {
                command: "spawn".into(),
                node: "gadget".into()
            }))
        );
    }

    fn refused(change: impl FnOnce(&mut FlatTree)) -> RegistryError {
        let mut tree = spawn();
        change(&mut tree);

        match tree.into_tree() {
            Err(WireError::Invalid(error)) => error,
            other => panic!("expected a registry error, got {other:?}"),
        }
    }

    fn argument_type(tree: &mut FlatTree, at: usize) -> &mut ArgType {
        match &mut tree.nodes[at].kind {
            NodeKind::Argument { ty, .. } => ty,
            NodeKind::Literal { .. } => panic!("node {at} is an argument in the fixture"),
        }
    }

    #[test]
    fn a_wire_tree_without_a_command_node_is_refused() {
        assert_eq!(
            refused(|tree| tree.nodes[0].permission = None),
            RegistryError::NoPermission("spawn".into())
        );
    }

    #[test]
    fn a_wire_subcommand_node_outside_the_command_or_wildcarded_is_refused() {
        for node in ["admin.anything", "command.spawn.*"] {
            let node = PermissionNode::parse(node).unwrap();
            let error = refused(|tree| tree.nodes[1].permission = Some(node.clone()));

            assert_eq!(error, RegistryError::BadNode(node.as_str().into()));
        }
    }

    #[test]
    fn a_wire_repeat_of_players_is_refused() {
        let error = refused(|tree| {
            *argument_type(tree, 4) = ArgType::repeat(ArgType::Player, 1);
        });

        assert_eq!(
            error,
            RegistryError::BadArgType { command: "spawn".into(), name: "affixes".into() }
        );
    }

    #[test]
    fn a_wire_parameter_taking_more_than_one_word_is_refused() {
        let error = refused(|tree| tree.nodes[3].named[0].ty = ArgType::greedy(10));

        assert_eq!(
            error,
            RegistryError::BadArgType { command: "spawn".into(), name: "count".into() }
        );
    }

    #[test]
    fn a_wire_path_with_two_players_is_refused() {
        let error = refused(|tree| *argument_type(tree, 3) = ArgType::Player);

        assert_eq!(error, RegistryError::TwoPlayers("spawn".into()));
    }

    #[test]
    fn wire_parameters_whose_prefixes_clash_are_refused() {
        let error = refused(|tree| tree.nodes[3].named[1].prefix = "x".into());

        assert!(
            matches!(error, RegistryError::NamedCollision { .. }),
            "{error}"
        );
    }

    #[test]
    fn wire_greedy_text_beside_parameters_is_refused() {
        let error = refused(|tree| *argument_type(tree, 4) = ArgType::greedy(10));

        assert_eq!(error, RegistryError::GreedyWithParameters("spawn".into()));
    }

    #[test]
    fn a_wire_target_rule_that_does_not_match_the_slot_is_refused() {
        let error = refused(|tree| tree.target = TargetRule::None);

        assert_eq!(error, RegistryError::TargetMismatch("spawn".into()));
    }

    #[test]
    fn a_wire_tree_past_the_node_cap_is_refused() {
        let mut tree = spawn();
        let filler = tree.nodes[7].clone();
        tree.nodes.extend(std::iter::repeat_n(filler, MAX_NODES));

        assert_eq!(
            tree.into_tree().err(),
            Some(WireError::TooBig(MAX_NODES + 8))
        );
    }

    /// `l0 l1 ... l<depth>`, each literal the only child of the one before.
    fn chain(depth: usize) -> FlatTree {
        let mut nodes: Vec<FlatNode> = (0..=depth)
            .map(|at| FlatNode {
                kind: NodeKind::Literal { name: format!("l{at}").into(), aliases: Vec::new() },
                children: vec![at as u32 + 1],
                executable: false,
                permission: None,
                requires: None,
                named: Vec::new(),
                summary: "".into(),
            })
            .collect();

        nodes[0].permission = PermissionNode::parse("command.deep").ok();
        let last = nodes.last_mut().expect("the chain has its root");
        last.children.clear();
        last.executable = true;

        FlatTree { target: TargetRule::None, nodes }
    }

    #[test]
    fn a_wire_tree_deeper_than_the_cap_is_refused() {
        assert!(chain(MAX_DEPTH).into_tree().is_ok());
        assert_eq!(
            chain(MAX_DEPTH + 1).into_tree().err(),
            Some(WireError::TooDeep(MAX_DEPTH as u32 + 1))
        );
    }

    #[test]
    fn a_lookup_key_this_build_lacks_reads_any_word() {
        let json = serde_json::json!({
            "target": "none",
            "nodes": [
                { "kind": "literal", "name": "furnish", "aliases": [], "children": [1],
                  "executable": false, "permission": "command.furnish" },
                { "kind": "argument", "name": "suite", "children": [], "executable": true,
                  "type": { "id": "lookup", "key": "furniture_suite", "checked": true } },
            ],
        });
        let flat: FlatTree = serde_json::from_value(json).unwrap();
        let tree = flat.into_tree().unwrap();
        let held = PermissionSet::all();

        let parsed = tree
            .parse(
                "furnish Teapot",
                &testing::context(&held, TargetSource::None),
            )
            .unwrap();

        assert_eq!(parsed.args.str("suite"), Ok("Teapot"));
    }

    #[test]
    fn an_argument_type_this_build_lacks_reads_one_word() {
        let json = serde_json::json!({
            "target": "none",
            "nodes": [
                { "kind": "literal", "name": "aim", "aliases": [], "children": [1],
                  "executable": false, "permission": "command.aim" },
                { "kind": "argument", "name": "v", "children": [], "executable": true,
                  "type": { "id": "vector", "dims": 3 } },
            ],
        });
        let flat: FlatTree = serde_json::from_value(json).unwrap();
        let tree = flat.into_tree().unwrap();
        let held = PermissionSet::all();

        let parsed = tree
            .parse("aim 1,2,3", &testing::context(&held, TargetSource::None))
            .unwrap();

        assert_eq!(parsed.args.str("v"), Ok("1,2,3"));
    }

    #[test]
    fn a_wire_tree_past_the_element_budget_is_refused() {
        let mut tree = spawn();
        tree.nodes[1].kind = NodeKind::Literal {
            name: "monster".into(),
            aliases: (0..MAX_ELEMENTS)
                .map(|at| format!("m{at}").into())
                .collect(),
        };

        assert!(matches!(
            tree.into_tree().err(),
            Some(WireError::TooManyElements(_))
        ));
    }

    #[test]
    fn a_wire_name_or_summary_past_its_length_cap_is_refused() {
        let mut long_name = spawn();
        long_name.nodes[1].kind = NodeKind::Literal {
            name: "m".repeat(MAX_WORD_BYTES + 1).into(),
            aliases: Vec::new(),
        };
        let mut long_summary = spawn();
        long_summary.nodes[3].named[0].summary = "s".repeat(MAX_SUMMARY_BYTES + 1).into();

        assert_eq!(long_name.into_tree().err(), Some(WireError::TooLong(1)));
        assert_eq!(long_summary.into_tree().err(), Some(WireError::TooLong(3)));
    }

    #[test]
    fn a_duration_survives_json_and_hashes_apart_from_an_int() {
        let registry = testing::registry();
        let announce = registry
            .commands()
            .iter()
            .find(|tree| tree.name() == "announce")
            .unwrap()
            .flatten();
        let mut as_int = announce.clone();
        as_int.nodes[1].kind =
            NodeKind::Argument { name: "seconds".into(), ty: ArgType::int(1, 3600) };

        let json = serde_json::to_string(&announce).unwrap();
        let read: FlatTree = serde_json::from_str(&json).unwrap();

        assert_eq!(read, announce);
        assert_eq!(read.into_tree().unwrap().flatten(), announce);
        assert_ne!(as_int.hash(), announce.hash());
    }

    #[test]
    fn positions_survive_json_and_hash_apart_from_each_other() {
        let tp = testing::tp().compile().unwrap().flatten();
        let mut as_position = tp.clone();
        as_position.nodes[2].kind =
            NodeKind::Argument { name: "location".into(), ty: ArgType::Position };

        for tree in [&tp, &as_position] {
            let json = serde_json::to_string(tree).unwrap();
            let read: FlatTree = serde_json::from_str(&json).unwrap();

            assert_eq!(&read, tree);
            assert_eq!(&read.into_tree().unwrap().flatten(), tree);
        }
        assert_ne!(as_position.hash(), tp.hash());
    }

    #[test]
    fn the_hash_of_a_tree_never_changes_between_builds() {
        assert_eq!(spawn().hash(), 16473531630224962424);
    }
}
