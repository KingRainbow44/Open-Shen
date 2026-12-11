//! Usage lines generated from a tree: `give <player> <item> [count]`.

use open_shen_types::PermissionSet;

use crate::arg::ArgType;
use crate::text::Text;
use crate::tree::{CommandTree, NodeId, NodeKind};

impl<H> CommandTree<H> {
    /// Every line, whoever asks; a node after one that runs is shown optional.
    pub fn usage(&self) -> Vec<Text> {
        self.usage_under(Self::ROOT, &PermissionSet::all())
    }

    /// The lines through `node` that `held` may run, cut short where its grants end.
    pub fn usage_under(&self, node: NodeId, held: &PermissionSet) -> Vec<Text> {
        self.paths_under(node, held)
            .iter()
            .map(|path| self.usage_line(path, held))
            .collect()
    }

    /// One path per line: to each leaf, or to where no allowed child goes on.
    pub(crate) fn paths_under(&self, node: NodeId, held: &PermissionSet) -> Vec<Vec<NodeId>> {
        let allowed = self.allowed_nodes(held);
        if !allowed[node.0 as usize] {
            return Vec::new();
        }

        let mut paths = Vec::new();
        let mut stack = vec![self.path_to(node)];
        while let Some(path) = stack.pop() {
            let last = *path.last().expect("paths are never empty");
            let children: Vec<NodeId> = self
                .node(last)
                .children
                .iter()
                .copied()
                .filter(|child| allowed[child.0 as usize])
                .collect();
            if children.is_empty() {
                paths.push(path);
                continue;
            }

            for child in children.into_iter().rev() {
                let mut longer = path.clone();
                longer.push(child);
                stack.push(longer);
            }
        }

        paths
    }

    /// The lines for a parse error that stopped at `node`: those under its deepest literal.
    pub(crate) fn usage_for_error(&self, node: Option<NodeId>, held: &PermissionSet) -> Vec<Text> {
        let path = self.path_to(node.unwrap_or(Self::ROOT));
        let literal = path
            .iter()
            .rev()
            .find(|id| matches!(self.node(**id).kind, NodeKind::Literal { .. }));

        self.usage_under(*literal.unwrap_or(&Self::ROOT), held)
    }

    /// The nodes from the root down to `node`; children always sit after their parent.
    pub(crate) fn path_to(&self, node: NodeId) -> Vec<NodeId> {
        let mut path = vec![node];
        let mut at = node;
        while at != Self::ROOT {
            let parent = (0..at.0)
                .map(NodeId)
                .find(|parent| self.node(*parent).children.contains(&at))
                .expect("every node but the root has a parent before it");
            path.push(parent);
            at = parent;
        }

        path.reverse();

        path
    }

    pub(crate) fn usage_line(&self, path: &[NodeId], held: &PermissionSet) -> Text {
        let mut text = Text::new().command(self.name());
        for pair in path.windows(2) {
            let optional = self.node(pair[0]).run.is_some();
            text = text.argument(format!(" {}", token(&self.node(pair[1]).kind, optional)));
        }

        let params = path.iter().flat_map(|node| &self.node(*node).named);
        for param in params {
            if param.requires.as_ref().is_none_or(|node| held.allows(node)) {
                text = text.argument(format!(" [{}=<{}>]", param.prefix, param.name));
            }
        }

        text
    }
}

fn token(kind: &NodeKind, optional: bool) -> String {
    match (kind, optional) {
        (NodeKind::Literal { name, .. }, false) => name.to_string(),
        (NodeKind::Literal { name, .. }, true) => format!("[{name}]"),
        (NodeKind::Argument { name, ty }, false) => match ty {
            ArgType::Repeat { .. } => format!("<{name}>..."),
            ArgType::Greedy { .. } => format!("<{name}...>"),
            ArgType::Position => "<player|x y z>".to_owned(),
            ArgType::Location => "<player|x y z [scene]>".to_owned(),
            _ => format!("<{name}>"),
        },
        (NodeKind::Argument { name, ty }, true) => match ty {
            ArgType::Repeat { .. } | ArgType::Greedy { .. } => format!("[{name}...]"),
            ArgType::Position => "[player|x y z]".to_owned(),
            ArgType::Location => "[player|x y z [scene]]".to_owned(),
            _ => format!("[{name}]"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn lines<H>(tree: &CommandTree<H>, node: NodeId) -> Vec<String> {
        tree.usage_under(node, &PermissionSet::all())
            .iter()
            .map(Text::to_plain)
            .collect()
    }

    #[test]
    fn a_node_after_one_that_runs_is_optional() {
        let registry = testing::registry();
        let give = registry
            .commands()
            .iter()
            .find(|tree| tree.name() == "give")
            .unwrap();

        assert_eq!(
            lines(give, CommandTree::<&str>::ROOT),
            ["give <player> <item> [count]"]
        );
    }

    #[test]
    fn repeats_greedy_text_and_named_parameters_have_their_own_shape() {
        let registry = testing::registry();
        let find = |name| {
            registry
                .commands()
                .iter()
                .find(|tree| tree.name() == name)
                .unwrap()
        };

        assert_eq!(
            lines(find("spawn"), CommandTree::<&str>::ROOT),
            [
                "spawn monster <player> <monster> [affixes...] [x=<count>] [lv=<level>] [ah=<ahead>]",
                "spawn gadget <player> <gadget> [x=<count>]",
            ]
        );
        assert_eq!(
            lines(find("announce"), CommandTree::<&str>::ROOT),
            ["announce <seconds> <text...>"]
        );
    }

    #[test]
    fn a_position_shows_both_of_its_forms() {
        let tp = testing::tp().compile().unwrap();
        let look = testing::look().compile().unwrap();

        assert_eq!(
            lines(&tp, CommandTree::<&str>::ROOT),
            ["tp <player> <player|x y z [scene]>"]
        );
        assert_eq!(
            lines(&look, CommandTree::<&str>::ROOT),
            ["look <player> <player|x y z>"]
        );
    }

    #[test]
    fn an_error_shows_the_lines_under_its_deepest_literal() {
        let registry = testing::registry();
        let quest = registry
            .commands()
            .iter()
            .find(|tree| tree.name() == "quest")
            .unwrap();
        let player = quest
            .node(quest.children(CommandTree::<&str>::ROOT).next().unwrap().0)
            .children[0];

        let all = PermissionSet::all();
        let under: Vec<String> = quest
            .usage_for_error(Some(player), &all)
            .iter()
            .map(Text::to_plain)
            .collect();

        assert_eq!(under, ["quest accept <player> <quest> [force]"]);
        assert_eq!(quest.usage_for_error(None, &all).len(), 4);
    }

    #[test]
    fn usage_shows_only_what_the_caller_may_run() {
        let quest = testing::quest().compile().unwrap();
        let held = PermissionSet::parse("command.quest.accept,command.quest.finish").unwrap();

        let lines: Vec<String> = quest
            .usage_under(CommandTree::<&str>::ROOT, &held)
            .iter()
            .map(Text::to_plain)
            .collect();

        assert_eq!(
            lines,
            [
                "quest accept <player> <quest>",
                "quest finish <player> <quest>",
            ]
        );
    }
}
