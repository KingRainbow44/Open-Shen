//! Which grants a path through a tree needs.

use open_shen_types::{PermissionNode, PermissionSet, Uid};

use crate::player::{Caller, PlayerSpec};
use crate::tree::{CommandTree, NodeId};

/// Every multi-player selector needs it on top of the command's own grants.
pub const SELECTOR_MANY: &str = "command.selector.many";

impl<H> CommandTree<H> {
    /// Grants a line along `path` needs before its target is known: the deepest, plus extras.
    pub fn required(&self, path: &[NodeId]) -> Vec<PermissionNode> {
        let deepest = path
            .iter()
            .rev()
            .find_map(|node| self.node(*node).permission.clone());
        let extras = path
            .iter()
            .filter_map(|node| self.node(*node).requires.clone());

        deepest.into_iter().chain(extras).collect()
    }

    /// What aiming at `uids`, expanded from `target`, adds: `.others` and the selector grant.
    pub fn for_target(
        &self,
        target: PlayerSpec,
        uids: &[Uid],
        caller: Caller,
    ) -> Vec<PermissionNode> {
        let mut nodes = Vec::new();
        let others_too = uids.iter().any(|uid| caller.uid() != Some(*uid));
        if others_too && let Some(base) = self.permission() {
            nodes.push(others(base));
        }

        if target.is_many() {
            nodes.push(PermissionNode::parse(SELECTOR_MANY).expect("the selector node is valid"));
        }

        nodes
    }

    /// Whether `held` may take `path` at all, aimed at nobody but the caller.
    pub fn allows_path(&self, path: &[NodeId], held: &PermissionSet) -> bool {
        self.required(path).iter().all(|node| held.allows(node))
    }

    /// Whether `held` may run some path of the command.
    pub fn allows_any(&self, held: &PermissionSet) -> bool {
        let mut stack = vec![vec![Self::ROOT]];
        while let Some(path) = stack.pop() {
            let last = *path.last().expect("paths are never empty");
            if self.node(last).run.is_some() && self.allows_path(&path, held) {
                return true;
            }

            for child in &self.node(last).children {
                let mut longer = path.clone();
                longer.push(*child);
                stack.push(longer);
            }
        }

        false
    }
}

/// `command.selector` and below, which only the selector grant may use.
pub(crate) fn is_selector(node: &PermissionNode) -> bool {
    let root = SELECTOR_MANY.trim_end_matches(".many");
    let pattern = node.as_str().trim_start_matches('-');

    pattern == root
        || pattern
            .strip_prefix(root)
            .is_some_and(|rest| rest.starts_with('.'))
}

/// `<node>.others`; the registry made sure it fits.
pub fn others(base: &PermissionNode) -> PermissionNode {
    PermissionNode::parse(&format!("{}.others", base.as_str()))
        .expect("the registry leaves room for .others")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{TargetSource, parse};
    use crate::testing::{self, LUMINE, ME};

    fn nodes(nodes: &[PermissionNode]) -> Vec<&str> {
        nodes.iter().map(PermissionNode::as_str).collect()
    }

    fn path(line: &str) -> (CommandTree<testing::Handler>, Vec<NodeId>) {
        let tree = testing::quest().compile().unwrap();
        let held = PermissionSet::all();
        let parsed = parse(&tree, line, &testing::context(&held, TargetSource::None)).unwrap();

        (tree, parsed.path)
    }

    #[test]
    fn a_path_needs_its_deepest_node_and_every_extra_one() {
        let (tree, plain) = path("quest accept @s 35104");
        let (_, forced) = path("quest accept @s 35104 force");

        assert_eq!(nodes(&tree.required(&plain)), ["command.quest.accept"]);
        assert_eq!(
            nodes(&tree.required(&forced)),
            ["command.quest.accept", "command.quest.force"]
        );
    }

    #[test]
    fn a_target_adds_others_and_the_selector_grant_as_it_needs() {
        let tree = testing::quest().compile().unwrap();
        let me = Caller::Player(ME);

        assert!(tree.for_target(PlayerSpec::Caller, &[ME], me).is_empty());
        assert_eq!(
            nodes(&tree.for_target(PlayerSpec::Uid(LUMINE), &[LUMINE], me)),
            ["command.quest.others"]
        );
        assert_eq!(
            nodes(&tree.for_target(PlayerSpec::World, &[ME, LUMINE], me)),
            ["command.quest.others", "command.selector.many"]
        );
        assert_eq!(
            nodes(&tree.for_target(PlayerSpec::Uid(ME), &[ME], Caller::Operator)),
            ["command.quest.others"]
        );
    }

    #[test]
    fn a_subcommand_grant_alone_runs_the_command() {
        let tree = testing::quest().compile().unwrap();
        let accept_only = PermissionSet::parse("command.quest.accept").unwrap();
        let all_but_clear = PermissionSet::parse("command.quest.*,-command.quest.clear").unwrap();
        let (_, clear) = path("quest clear @s 351");

        assert!(tree.allows_any(&accept_only));
        assert!(!tree.allows_any(&PermissionSet::parse("command.give").unwrap()));
        assert!(!tree.allows_path(&clear, &all_but_clear));
    }
}
