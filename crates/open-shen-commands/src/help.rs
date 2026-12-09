//! `help`: the commands a caller may run, or one command in full; unpaged.

use open_shen_types::{PermissionNode, PermissionSet};

use crate::error::{ErrorKind, Expectation, closest};
use crate::grant::others;
use crate::registry::{CommandRegistry, Found};
use crate::text::{Reply, Status, Text};
use crate::tree::{CommandTree, NamedParam, NodeId, NodeKind, TargetRule};

impl<H> CommandRegistry<H> {
    /// One line per command `held` may run, alphabetical: name, shortest usage, summary.
    pub fn list(&self, held: &PermissionSet) -> Reply {
        let builtins = self
            .builtins()
            .iter()
            .map(|tree| (tree.name(), tree.summary_line(held)));
        let commands = self
            .every_command()
            .filter(|tree| tree.allows_any(held))
            .map(|tree| (tree.name(), tree.summary_line(held)));

        let mut lines: Vec<(&str, Text)> = builtins.chain(commands).collect();
        lines.sort_by(|a, b| a.0.cmp(b.0));

        Reply {
            status: Status::Info,
            lines: lines.into_iter().map(|(_, line)| line).collect(),
            breaks: Vec::new(),
        }
    }

    /// `help <command> [subcommand...]`: the paths `held` may run there, and what they need.
    pub fn describe(
        &self,
        command: &str,
        subcommands: &[&str],
        held: &PermissionSet,
    ) -> Result<Reply, ErrorKind> {
        match self.find(command) {
            Some(Found::Builtin(tree)) => tree.describe(subcommands, held),
            Some(Found::Command(tree)) if tree.allows_any(held) => tree.describe(subcommands, held),
            _ => Err(self.unknown_command(command, held)),
        }
    }

    /// No command is called `name`; the closest that `held` may run are offered.
    pub fn unknown_command(&self, name: &str, held: &PermissionSet) -> ErrorKind {
        let builtins = self.builtins().iter().map(CommandTree::name);
        let commands = self
            .every_command()
            .filter(|tree| tree.allows_any(held))
            .map(CommandTree::name);

        ErrorKind::UnknownCommand {
            name: name.into(),
            closest: closest(name, builtins.chain(commands)),
        }
    }
}

impl<H> CommandTree<H> {
    fn describe(&self, subcommands: &[&str], held: &PermissionSet) -> Result<Reply, ErrorKind> {
        let allowed = self.allowed_nodes(held);
        let mut node = Self::ROOT;
        for word in subcommands {
            node = self.subcommand(node, word, &allowed)?;
        }

        let mut reply = Reply::info(self.heading());
        for path in self.paths_under(node, held) {
            reply = reply.line(self.path_line(&path, held));
        }

        for param in self.params_around(node, &allowed, held) {
            reply = reply.line(param.help_line());
        }

        if !self.aliases().is_empty() {
            reply =
                reply.line(Text::new().muted(format!("Aliases: {}", self.aliases().join(", "))));
        }

        if let Some(target) = self.target().description() {
            reply = reply.line(Text::new().muted(target));
        }

        if held.iter().any(|node| node.as_str() == "*") {
            for granted in self.nodes_around(node) {
                reply = reply.line(Text::new().muted(format!("Permission: {}", granted.as_str())));
            }
        }

        Ok(reply)
    }

    fn heading(&self) -> Text {
        match self.summary().is_empty() {
            true => Text::new().heading(self.name()),
            false => Text::new()
                .heading(self.name())
                .plain(": ")
                .plain(self.summary()),
        }
    }

    /// A usage line, then the deepest summary below the command's own.
    fn path_line(&self, path: &[NodeId], held: &PermissionSet) -> Text {
        let line = self.usage_line(path, held);
        let summary = path
            .iter()
            .skip(1)
            .rev()
            .map(|node| &self.node(*node).summary)
            .find(|summary| !summary.is_empty());

        match summary {
            Some(summary) => line.muted(format!("  {summary}")),
            None => line,
        }
    }

    pub(crate) fn subcommand(
        &self,
        node: NodeId,
        word: &str,
        allowed: &[bool],
    ) -> Result<NodeId, ErrorKind> {
        let literals: Vec<(NodeId, &NodeKind)> = self
            .children(node)
            .filter(|(id, child)| {
                allowed[id.0 as usize] && matches!(child.kind, NodeKind::Literal { .. })
            })
            .map(|(id, child)| (id, &child.kind))
            .collect();

        if let Some((id, _)) = literals.iter().find(|(_, kind)| kind.matches_literal(word)) {
            return Ok(*id);
        }

        if literals.is_empty() {
            return Err(ErrorKind::Unexpected { got: word.into() });
        }

        let names: Vec<&str> = literals.iter().map(|(_, kind)| kind.name()).collect();

        Err(ErrorKind::Expected {
            expected: names
                .iter()
                .map(|name| Expectation::Literal((*name).into()))
                .collect(),
            got: Some(word.into()),
            closest: closest(word, names),
        })
    }

    /// `node`, the nodes above it and the whole subtree below it.
    fn around(&self, node: NodeId) -> Vec<NodeId> {
        let mut around = self.path_to(node);
        around.pop();

        let mut stack = vec![node];
        while let Some(at) = stack.pop() {
            around.push(at);
            stack.extend(self.node(at).children.iter().rev());
        }

        around
    }

    /// Named parameters on allowed nodes around `node`, each once, minus those `held` lacks.
    fn params_around(
        &self,
        node: NodeId,
        allowed: &[bool],
        held: &PermissionSet,
    ) -> Vec<&NamedParam> {
        let mut params: Vec<&NamedParam> = Vec::new();
        for id in self.around(node) {
            if !allowed[id.0 as usize] {
                continue;
            }

            for param in &self.node(id).named {
                let granted = param.requires.as_ref().is_none_or(|node| held.allows(node));
                if granted && !params.iter().any(|held| held.name == param.name) {
                    params.push(param);
                }
            }
        }

        params
    }

    /// Every grant a line around `node` may need, `.others` included.
    fn nodes_around(&self, node: NodeId) -> Vec<PermissionNode> {
        let mut nodes: Vec<PermissionNode> = self.permission().cloned().into_iter().collect();
        for id in self.around(node) {
            let at = self.node(id);
            let params = at.named.iter().filter_map(|param| param.requires.as_ref());
            for granted in at.permission.iter().chain(&at.requires).chain(params) {
                if !nodes.contains(granted) {
                    nodes.push(granted.clone());
                }
            }
        }

        if let Some(base) = self
            .permission()
            .filter(|_| self.target() != TargetRule::None)
        {
            nodes.push(others(base));
        }

        nodes
    }

    /// The command, its usage after the name, and its summary when it has one.
    fn summary_line(&self, held: &PermissionSet) -> Text {
        let line = Text::new()
            .command(self.name())
            .argument(self.short_usage(held));

        match self.summary().is_empty() {
            true => line,
            false => line.muted(format!("  {}", self.summary())),
        }
    }

    /// ` <player>|off` when every line is one word long, else the shortest line.
    fn short_usage(&self, held: &PermissionSet) -> String {
        let tails: Vec<String> = self
            .usage_under(Self::ROOT, held)
            .iter()
            .map(|line| line.to_plain()[self.name().len()..].to_owned())
            .collect();

        let one_word = |tail: &String| !tail.trim_start().contains(' ');
        if tails.len() > 1 && tails.iter().all(one_word) {
            let words: Vec<&str> = tails.iter().map(|tail| tail.trim_start()).collect();
            return format!(" {}", words.join("|"));
        }

        tails
            .into_iter()
            .min_by_key(String::len)
            .unwrap_or_default()
    }
}

impl NamedParam {
    fn help_line(&self) -> Text {
        let line = Text::new()
            .muted("Parameter: ")
            .argument(format!("{}=<{}>", self.prefix, self.name));

        match self.summary.is_empty() {
            true => line,
            false => line.muted(format!("  {}", self.summary)),
        }
    }
}

impl TargetRule {
    fn description(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Player => Some("Targets a player, online or offline."),
            Self::Online => Some("Targets an online player."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arg::ArgType;
    use crate::render::plain;
    use crate::testing::{self, Handler};
    use crate::tree::{CommandDef, arg, command, literal, param, player};

    fn summon() -> CommandDef<Handler> {
        command("summon", "command.summon")
            .summary("Summon a creature beside a player.")
            .target(TargetRule::Online)
            .then(
                literal("beast").then(
                    player().then(
                        arg("level", ArgType::int(1, 90))
                            .summary("At a level of your choice.")
                            .param(param("x", "count", ArgType::int(1, 9)).summary("How many."))
                            .param(
                                param("e", "elite", ArgType::int(1, 3))
                                    .requires("command.summon.elite"),
                            )
                            .runs("beast"),
                    ),
                ),
            )
    }

    fn describe(held: &str, words: &[&str]) -> Vec<String> {
        let registry = CommandRegistry::new(vec![summon(), testing::heal()]).unwrap();
        let held = PermissionSet::parse(held).unwrap();

        plain(&registry.describe(words[0], &words[1..], &held).unwrap())
    }

    #[test]
    fn a_command_is_described_with_its_paths_parameters_aliases_and_target() {
        assert_eq!(
            describe("command.summon.beast", &["summon"]),
            [
                "summon: Summon a creature beside a player.",
                "summon beast <player> <level> [x=<count>]  At a level of your choice.",
                "Parameter: x=<count>  How many.",
                "Targets an online player.",
            ]
        );
    }

    #[test]
    fn a_star_holder_also_sees_every_node_the_command_may_need() {
        let lines = describe("*", &["summon", "beast"]);

        assert_eq!(
            lines[1],
            "summon beast <player> <level> [x=<count>] [e=<elite>]  At a level of your choice."
        );
        assert_eq!(
            lines[lines.len() - 4..],
            [
                "Permission: command.summon",
                "Permission: command.summon.beast",
                "Permission: command.summon.elite",
                "Permission: command.summon.others",
            ]
        );
    }

    #[test]
    fn a_command_with_no_summary_gets_a_bare_heading() {
        assert_eq!(describe("*", &["heal"])[0], "heal");
    }

    #[test]
    fn a_word_past_a_command_with_no_subcommands_is_unexpected() {
        let registry = testing::registry();
        let held = PermissionSet::all();

        let error = registry.describe("give", &["x"], &held).unwrap_err();

        assert_eq!(error.to_string(), "The command ends before \"x\".");
    }

    #[test]
    fn a_subcommand_the_caller_lacks_is_unknown_to_them() {
        let registry = testing::registry();
        let held = PermissionSet::parse("command.quest.accept").unwrap();

        let error = registry.describe("quest", &["clear"], &held).unwrap_err();

        assert_eq!(error.to_string(), "Expected accept, but got \"clear\".");
    }
}
