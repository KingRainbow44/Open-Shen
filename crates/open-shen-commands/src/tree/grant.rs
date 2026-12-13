//! Which grants a path through a tree needs.

use open_shen_types::{PermissionNode, PermissionSet, Uid};

use crate::arg::player::{Caller, PlayerSpec};
use crate::parse::Parsed;
use crate::tree::{CommandTree, NodeId, NodeKind, implied_node};

/// Every multi-player selector needs it on top of the command's own grants.
pub const SELECTOR_MANY: &str = "command.selector.many";

impl<H> CommandTree<H> {
    /// Grants a parsed line needs before its target is known: the path's, plus its parameters'.
    pub fn required(&self, parsed: &Parsed) -> Vec<PermissionNode> {
        let mut nodes = self.path_required(&parsed.path);
        let params = parsed.path.iter().flat_map(|node| &self.node(*node).named);
        for param in params {
            if parsed.args.get(&param.name).is_some() {
                nodes.extend(param.requires.clone());
            }
        }

        nodes
    }

    /// The deepest node on `path`, plus every extra one along it.
    fn path_required(&self, path: &[NodeId]) -> Vec<PermissionNode> {
        let deepest = self.deepest(path);
        let extras = path
            .iter()
            .filter_map(|node| self.node(*node).requires.clone());

        deepest.into_iter().chain(extras).collect()
    }

    /// What aiming at `uids`, expanded from `target`, adds: `.others` and the selector grant.
    ///
    /// `named` are the line's other players, such as a position's, and count for `.others`.
    pub fn for_target(
        &self,
        target: PlayerSpec,
        uids: &[Uid],
        named: &[Uid],
        caller: Caller,
    ) -> Vec<PermissionNode> {
        let mut nodes = Vec::new();
        let others_too = uids
            .iter()
            .chain(named)
            .any(|uid| caller.uid() != Some(*uid));
        if others_too && let Some(base) = self.permission() {
            nodes.push(others(base));
        }

        if target.is_many() {
            nodes.push(PermissionNode::parse(SELECTOR_MANY).expect("the selector node is valid"));
        }

        nodes
    }

    /// Whether `held` may run some path of the command.
    pub fn allows_any(&self, held: &PermissionSet) -> bool {
        self.allowed_nodes(held)[Self::ROOT.0 as usize]
    }

    /// Per node, by `NodeId`: whether `held` may run some path through it.
    pub fn allowed_nodes(&self, held: &PermissionSet) -> Vec<bool> {
        let mut allowed = vec![false; self.nodes().len()];
        let mut stack = vec![vec![Self::ROOT]];
        while let Some(path) = stack.pop() {
            let last = *path.last().expect("paths are never empty");
            if self.node(last).run.is_some() && self.path_allowed(&path, held) {
                for node in &path {
                    allowed[node.0 as usize] = true;
                }
            }

            for child in &self.node(last).children {
                let mut longer = path.clone();
                longer.push(*child);
                stack.push(longer);
            }
        }

        allowed
    }

    /// Should help and refusals name the command's node? Not if it runs nothing and a branch grants.
    pub fn names_own_node(&self) -> bool {
        let Some(base) = self.permission() else {
            return true;
        };

        self.grants_through(Self::ROOT).contains(base) || !self.has_grant(base)
    }

    /// The deepest grant of each runnable path through `node`, each once, in tree order.
    pub fn grants_through(&self, node: NodeId) -> Vec<PermissionNode> {
        let mut grants: Vec<PermissionNode> = Vec::new();
        let mut stack = vec![self.path_to(node)];
        while let Some(path) = stack.pop() {
            let last = *path.last().expect("paths are never empty");
            let runs = self.node(last).run.is_some();
            if let Some(grant) = self.deepest(&path).filter(|_| runs)
                && !grants.contains(&grant)
            {
                grants.push(grant);
            }

            for child in self.node(last).children.iter().rev() {
                let mut longer = path.clone();
                longer.push(*child);
                stack.push(longer);
            }
        }

        grants
    }

    /// Whether some node took a `grant`: one below the first level, or not `<command>.<word>`.
    fn has_grant(&self, base: &PermissionNode) -> bool {
        let first = &self.node(Self::ROOT).children;
        let granted = |id: NodeId| {
            let node = self.node(id);
            match (&node.permission, &node.kind) {
                (None, _) => false,
                (Some(permission), NodeKind::Literal { name, .. }) if first.contains(&id) => {
                    permission.as_str() != implied_node(base, name)
                }
                (Some(_), _) => true,
            }
        };

        (1..self.nodes().len() as u32).map(NodeId).any(granted)
    }

    fn deepest(&self, path: &[NodeId]) -> Option<PermissionNode> {
        path.iter()
            .rev()
            .find_map(|node| self.node(*node).permission.clone())
    }

    fn path_allowed(&self, path: &[NodeId], held: &PermissionSet) -> bool {
        self.path_required(path)
            .iter()
            .all(|node| held.allows(node))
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
    use crate::arg::ArgType;
    use crate::arg::lookup::LookupKey;
    use crate::parse::TargetSource;
    use crate::testing::{self, Handler, LUMINE, ME};
    use crate::tree::{CommandDef, TargetRule, arg, command, param, player};

    fn nodes(nodes: &[PermissionNode]) -> Vec<&str> {
        nodes.iter().map(PermissionNode::as_str).collect()
    }

    fn parsed(def: CommandDef<Handler>, line: &str) -> (CommandTree<Handler>, Parsed) {
        let tree = def.compile().unwrap();
        let held = PermissionSet::all();
        let parsed = tree
            .parse(line, &testing::context(&held, TargetSource::None))
            .unwrap();

        (tree, parsed)
    }

    fn required(def: CommandDef<Handler>, line: &str) -> Vec<String> {
        let (tree, parsed) = parsed(def, line);

        nodes(&tree.required(&parsed))
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    fn rare_drop() -> CommandDef<Handler> {
        command("drop", "command.drop")
            .target(TargetRule::Online)
            .then(
                player().then(
                    arg("item", ArgType::lookup(LookupKey::Item))
                        .param(param("r", "rare", ArgType::int(1, 9)).requires("command.drop.rare"))
                        .runs("drop"),
                ),
            )
    }

    #[test]
    fn a_path_needs_its_deepest_node_and_every_extra_one() {
        assert_eq!(
            required(testing::quest(), "quest accept @s 35104"),
            ["command.quest.accept"]
        );
        assert_eq!(
            required(testing::quest(), "quest accept @s 35104 force"),
            ["command.quest.accept", "command.quest.force"]
        );
    }

    #[test]
    fn a_parameter_adds_its_extra_node_only_when_given() {
        assert_eq!(required(rare_drop(), "drop @s mora"), ["command.drop"]);
        assert_eq!(
            required(rare_drop(), "drop @s mora r2"),
            ["command.drop", "command.drop.rare"]
        );
    }

    #[test]
    fn a_node_is_allowed_when_some_runnable_path_through_it_is() {
        let quest = testing::quest().compile().unwrap();
        let held = PermissionSet::parse("command.quest.accept").unwrap();

        let allowed = quest.allowed_nodes(&held);
        let named = |name: &str| {
            let at = quest
                .nodes()
                .iter()
                .position(|node| node.kind.name() == name);
            allowed[at.unwrap()]
        };

        assert!(named("quest") && named("accept"));
        assert!(!named("finish") && !named("force"));
    }

    #[test]
    fn only_a_node_that_runs_nothing_beside_granted_branches_goes_unnamed() {
        let named = |def: CommandDef<Handler>| def.compile().unwrap().names_own_node();
        let proto = testing::proto().compile().unwrap();
        let (clear, _) = proto.children(CommandTree::<Handler>::ROOT).nth(1).unwrap();

        assert!(named(testing::give()) && named(testing::quest()));
        assert!(named(testing::proto().runs("status")));
        assert!(!proto.names_own_node());
        assert_eq!(
            nodes(&proto.grants_through(CommandTree::<Handler>::ROOT)),
            ["admin.proto.remap", "admin.proto.schema"]
        );
        assert_eq!(nodes(&proto.grants_through(clear)), ["admin.proto.remap"]);
    }

    #[test]
    fn a_target_adds_others_and_the_selector_grant_as_it_needs() {
        let tree = testing::quest().compile().unwrap();
        let me = Caller::Player(ME);

        assert!(
            tree.for_target(PlayerSpec::Caller, &[ME], &[], me)
                .is_empty()
        );
        assert_eq!(
            nodes(&tree.for_target(PlayerSpec::Uid(LUMINE), &[LUMINE], &[], me)),
            ["command.quest.others"]
        );
        assert_eq!(
            nodes(&tree.for_target(PlayerSpec::World, &[ME, LUMINE], &[], me)),
            ["command.quest.others", "command.selector.many"]
        );
        assert_eq!(
            nodes(&tree.for_target(PlayerSpec::Uid(ME), &[ME], &[], Caller::Operator)),
            ["command.quest.others"]
        );
    }

    #[test]
    fn another_player_the_line_names_needs_others_like_the_target() {
        let tree = testing::tp().compile().unwrap();
        let me = Caller::Player(ME);

        assert!(
            tree.for_target(PlayerSpec::Caller, &[ME], &[ME], me)
                .is_empty()
        );
        assert_eq!(
            nodes(&tree.for_target(PlayerSpec::Caller, &[ME], &[LUMINE], me)),
            ["command.tp.others"]
        );
    }

    #[test]
    fn a_subcommand_grant_alone_runs_the_command() {
        let tree = testing::quest().compile().unwrap();
        let accept_only = PermissionSet::parse("command.quest.accept").unwrap();
        let all_but_clear = PermissionSet::parse("command.quest.*,-command.quest.clear").unwrap();
        let (_, clear) = parsed(testing::quest(), "quest clear @s 351");

        assert!(tree.allows_any(&accept_only));
        assert!(!tree.allows_any(&PermissionSet::parse("command.give").unwrap()));
        assert!(
            !tree
                .required(&clear)
                .iter()
                .all(|node| all_but_clear.allows(node))
        );
    }
}
