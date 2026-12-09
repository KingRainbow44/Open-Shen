//! The flat, serialisable form of a command tree, as GM talk and node carry it.

use open_shen_types::PermissionNode;
use serde::{Deserialize, Serialize};

use crate::arg::ArgType;
use crate::tree::{CommandTree, NamedParam, Node, NodeId, NodeKind, RunId, TargetRule};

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
    #[error("node {0} lists a child that is not after it")]
    BadChild(u32),
    #[error("node {0} has no parent")]
    Orphan(u32),
    #[error("node {0} has no children and runs nothing")]
    DeadEnd(u32),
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
    /// FNV-1a over a fixed encoding of everything but summaries, so a reword keeps the hash.
    pub fn hash(&self) -> u64 {
        let mut hash = Hash::default();
        hash.byte(self.target as u8);
        for node in &self.nodes {
            node.feed(&mut hash);
        }

        hash.0
    }

    /// A tree whose handlers only mean "route it"; checked so no walk over it can panic.
    pub fn into_tree(self) -> Result<CommandTree<()>, WireError> {
        let first = self.nodes.first().ok_or(WireError::Empty)?;
        if !matches!(first.kind, NodeKind::Literal { .. }) {
            return Err(WireError::RootNotLiteral);
        }

        let len = self.nodes.len() as u32;
        let mut parented = vec![false; self.nodes.len()];
        parented[0] = true;
        for (index, node) in (0..).zip(&self.nodes) {
            if node
                .children
                .iter()
                .any(|child| *child <= index || *child >= len)
            {
                return Err(WireError::BadChild(index));
            }

            if node.children.is_empty() && !node.executable {
                return Err(WireError::DeadEnd(index));
            }

            node.children
                .iter()
                .for_each(|child| parented[*child as usize] = true);
        }

        if let Some(orphan) = parented.iter().position(|parented| !parented) {
            return Err(WireError::Orphan(orphan as u32));
        }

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

        Ok(CommandTree::from_parts(nodes, runs, self.target))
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
                hash.byte(0);
                hash.text(name);
                hash.number(aliases.len() as u64);
                aliases.iter().for_each(|alias| hash.text(alias));
            }
            NodeKind::Argument { name, ty } => {
                hash.byte(1);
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
        }
    }
}

fn feed_type(ty: &ArgType, hash: &mut Hash) {
    match ty {
        ArgType::Int { min, max } => {
            hash.byte(0);
            hash.number(*min as u64);
            hash.number(*max as u64);
        }
        ArgType::Float { min, max } => {
            hash.byte(1);
            hash.number(u64::from(min.to_bits()));
            hash.number(u64::from(max.to_bits()));
        }
        ArgType::Word { hint } => {
            hash.byte(2);
            hash.text(hint);
        }
        ArgType::Choice { names, prefix } => {
            hash.byte(3);
            hash.number(names.len() as u64);
            names.iter().for_each(|name| hash.text(name));
            hash.optional(prefix.as_deref());
        }
        ArgType::Lookup { key, checked } => {
            hash.byte(4);
            hash.text(&format!("{key:?}"));
            hash.byte(u8::from(*checked));
        }
        ArgType::Player => hash.byte(5),
        ArgType::Greedy { max_chars } => {
            hash.byte(6);
            hash.number(*max_chars as u64);
        }
        ArgType::Repeat { element, min } => {
            hash.byte(7);
            hash.number(*min as u64);
            feed_type(element, hash);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            broken(|tree| {
                let last = tree.nodes.len() - 1;
                tree.nodes[last].executable = false;
            }),
            Some(WireError::DeadEnd(flat.nodes.len() as u32 - 1))
        );
    }
}
