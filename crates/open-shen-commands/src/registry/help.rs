//! `help`: the commands a caller may run, a page at a time, or one command in full.

use open_shen_i18n::Locale;
use open_shen_types::{PermissionNode, PermissionSet};

use crate::error::{ErrorKind, Expectation, closest};
use crate::registry::{CommandRegistry, Found, is_below, overlaps};
use crate::text::{Reply, Status, Text};
use crate::tree::grant::others;
use crate::tree::{CommandTree, NamedParam, NodeId, NodeKind, TargetRule, localized};

/// How `help` lays the command list out for the frontend that asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpLayout {
    Terminal,
    /// Each command its own message, between a header and a footer message.
    Chat,
    /// Every command at once, for GM talk.
    Unpaged,
}

impl HelpLayout {
    /// Chat's 8 with a header and a footer fill the 10 messages a reply may send.
    const fn commands_per_page(self) -> Option<usize> {
        match self {
            Self::Terminal => Some(15),
            Self::Chat => Some(8),
            Self::Unpaged => None,
        }
    }

    const fn max_paths(self) -> usize {
        match self {
            Self::Chat => 8,
            Self::Terminal | Self::Unpaged => usize::MAX,
        }
    }
}

impl<H> CommandRegistry<H> {
    /// One line per command `held` may run, alphabetical: name, shortest usage, summary.
    pub fn list(&self, held: &PermissionSet, locale: Locale) -> Reply {
        let builtins = self
            .builtins()
            .iter()
            .map(|tree| (tree.name(), tree.summary_line(held, locale)));
        let commands = self
            .every_command()
            .filter(|tree| tree.allows_any(held))
            .map(|tree| (tree.name(), tree.summary_line(held, locale)));

        let mut lines: Vec<(&str, Text)> = builtins.chain(commands).collect();
        lines.sort_by(|a, b| a.0.cmp(b.0));

        Reply {
            status: Status::Info,
            lines: lines.into_iter().map(|(_, line)| line).collect(),
            breaks: Vec::new(),
        }
    }

    /// `help [page]`: one page of `list`, between a header and a footer.
    pub fn page(
        &self,
        held: &PermissionSet,
        layout: HelpLayout,
        page: u32,
        locale: Locale,
    ) -> Result<Reply, ErrorKind> {
        let commands = self.list(held, locale).lines;
        let others = self
            .other_nodes(held)
            .into_iter()
            .map(|node| permission_line(node, locale));

        paged_in(commands, others.collect(), layout, page, locale)
    }

    /// `help <command> [subcommand...]`: the paths `held` may run there, and what they need.
    pub fn describe(
        &self,
        command: &str,
        subcommands: &[&str],
        held: &PermissionSet,
        locale: Locale,
    ) -> Result<Reply, ErrorKind> {
        self.describe_in(command, subcommands, held, HelpLayout::Unpaged, locale)
    }

    pub(crate) fn describe_in(
        &self,
        command: &str,
        subcommands: &[&str],
        held: &PermissionSet,
        layout: HelpLayout,
        locale: Locale,
    ) -> Result<Reply, ErrorKind> {
        let max_paths = layout.max_paths();
        match self.find(command) {
            Some(Found::Builtin(tree)) => tree.describe(subcommands, held, max_paths, locale),
            Some(Found::Command(tree)) if tree.allows_any(held) => {
                tree.describe(subcommands, held, max_paths, locale)
            }
            _ => Err(self.unknown_command(command, held)),
        }
    }

    /// For a `*` holder, the declared nodes and those commands require outside their own node.
    fn other_nodes(&self, held: &PermissionSet) -> Vec<&PermissionNode> {
        if !holds_star(held) {
            return Vec::new();
        }

        // Other games' trees arrive after `declare`, so we check against them again here.
        let mut nodes: Vec<&PermissionNode> = self
            .declared()
            .iter()
            .filter(|node| !self.every_command().any(|tree| overlaps(tree, node)))
            .collect();
        for tree in self.every_command() {
            let others = tree
                .extra_nodes()
                .filter(|node| tree.permission().is_none_or(|own| !is_below(node, own)));
            nodes.extend(others);
        }

        // A `*,-testing.*` holder still holds `*`, so we only list what it allows.
        nodes.retain(|node| held.allows(node));
        nodes.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        nodes.dedup();

        nodes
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
    fn describe(
        &self,
        subcommands: &[&str],
        held: &PermissionSet,
        max_paths: usize,
        locale: Locale,
    ) -> Result<Reply, ErrorKind> {
        let allowed = self.allowed_nodes(held);
        let mut node = Self::ROOT;
        for word in subcommands {
            node = self.subcommand(node, word, &allowed)?;
        }

        let paths = self.paths_under(node, held);
        let mut reply = Reply::info(self.heading(locale));
        for path in paths.iter().take(max_paths) {
            reply = reply.line(self.path_line(path, held, locale));
        }

        for param in self.params_around(node, &allowed, held) {
            reply = reply.line(param.help_line(locale));
        }

        if !self.aliases().is_empty() {
            let aliases = [("aliases", self.aliases().join(", ").into())];
            reply = reply.line(Text::new().muted(locale.format("commands-help-aliases", &aliases)));
        }

        if let Some(target) = self.target().description() {
            reply = reply.line(Text::new().muted(locale.text(target)));
        }

        if holds_star(held) {
            for granted in self.nodes_around(node) {
                reply = reply.line(permission_line(&granted, locale));
            }
        }

        if paths.len() > max_paths {
            let narrows = !self.literals(node, &allowed).is_empty();
            let narrow = self.narrow_down(subcommands, max_paths, paths.len(), narrows, locale);
            reply = reply.line(narrow);
        }

        Ok(reply)
    }

    /// `Showing 8 of 12 paths. Type help quest <subcommand> to narrow them down.`
    fn narrow_down(
        &self,
        subcommands: &[&str],
        shown: usize,
        paths: usize,
        narrows: bool,
        locale: Locale,
    ) -> Text {
        let counts = [("shown", shown.into()), ("paths", paths.into())];
        let showing = locale.format("commands-help-showing", &counts);
        if !narrows {
            return Text::new().muted(showing);
        }

        let typed = std::iter::once(self.name()).chain(subcommands.iter().copied());
        let help = format!("help {}", typed.collect::<Vec<_>>().join(" "));
        let narrow = locale.format("commands-help-narrow", &[("help", help.into())]);

        Text::new().muted(format!("{showing} {narrow}"))
    }

    fn heading(&self, locale: Locale) -> Text {
        match self.summary().is_empty() {
            true => Text::new().heading(self.name()),
            false => Text::new()
                .heading(self.name())
                .plain(": ")
                .plain(self.summary_in(locale)),
        }
    }

    /// A usage line, then the deepest summary below the command's own.
    fn path_line(&self, path: &[NodeId], held: &PermissionSet, locale: Locale) -> Text {
        let line = self.usage_line(path, held);
        match self.path_summary(path) {
            Some(summary) => line.muted(format!("  {}", localized(summary, locale))),
            None => line,
        }
    }

    /// The deepest summary on `path` below the command's own.
    pub(crate) fn path_summary(&self, path: &[NodeId]) -> Option<&str> {
        path.iter()
            .skip(1)
            .rev()
            .map(|node| &*self.node(*node).summary)
            .find(|summary| !summary.is_empty())
    }

    /// The allowed literal children of `node`, the words `help` can step into.
    fn literals(&self, node: NodeId, allowed: &[bool]) -> Vec<(NodeId, &NodeKind)> {
        self.children(node)
            .filter(|(id, child)| {
                allowed[id.0 as usize] && matches!(child.kind, NodeKind::Literal { .. })
            })
            .map(|(id, child)| (id, &child.kind))
            .collect()
    }

    pub(crate) fn subcommand(
        &self,
        node: NodeId,
        word: &str,
        allowed: &[bool],
    ) -> Result<NodeId, ErrorKind> {
        let literals = self.literals(node, allowed);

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
    pub(crate) fn params_around(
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
    pub(crate) fn nodes_around(&self, node: NodeId) -> Vec<PermissionNode> {
        let own = self.permission().filter(|_| self.names_own_node());
        let mut nodes: Vec<PermissionNode> = own.cloned().into_iter().collect();
        for id in self.around(node) {
            let at = self.node(id);
            let path = at.permission.iter().filter(|_| id != Self::ROOT);
            let params = at.named.iter().filter_map(|param| param.requires.as_ref());
            for granted in path.chain(&at.requires).chain(params) {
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
    fn summary_line(&self, held: &PermissionSet, locale: Locale) -> Text {
        let line = Text::new()
            .command(self.name())
            .argument(self.short_usage(held));

        match self.summary().is_empty() {
            true => line,
            false => line.muted(format!("  {}", self.summary_in(locale))),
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

/// `paged_in` en-US, for a frontend with no locale of its own yet.
pub fn paged(
    commands: Vec<Text>,
    last: Vec<Text>,
    layout: HelpLayout,
    page: u32,
) -> Result<Reply, ErrorKind> {
    paged_in(commands, last, layout, page, Locale::EnUs)
}

/// One page of `commands`, then `last`, between a header and a footer.
pub fn paged_in(
    commands: Vec<Text>,
    last: Vec<Text>,
    layout: HelpLayout,
    page: u32,
    locale: Locale,
) -> Result<Reply, ErrorKind> {
    let command_count = commands.len();
    let entries: Vec<Text> = commands.into_iter().chain(last).collect();
    let Some(per_page) = layout.commands_per_page() else {
        return Ok(Reply {
            status: Status::Info,
            lines: entries,
            breaks: Vec::new(),
        });
    };

    let pages = entries.len().div_ceil(per_page);
    let index = usize::try_from(page).unwrap_or(usize::MAX);
    if !(1..=pages).contains(&index) {
        let pages = u32::try_from(pages).unwrap_or(u32::MAX);
        return Err(ErrorKind::NoSuchPage { page, pages });
    }

    let skipped = (index - 1) * per_page;
    let heading = match skipped < command_count {
        true => "commands-help-commands-page",
        false => "commands-help-permissions-page",
    };
    let at = [("page", page.into()), ("pages", pages.into())];

    let mut lines = vec![Text::new().heading(locale.format(heading, &at))];
    lines.extend(entries.into_iter().skip(skipped).take(per_page));

    let breaks = match layout {
        HelpLayout::Chat => (1..=lines.len()).collect(),
        HelpLayout::Terminal | HelpLayout::Unpaged => Vec::new(),
    };
    lines.push(footer(index, pages, locale));

    Ok(Reply { status: Status::Info, lines, breaks })
}

/// `Type help 3 for the next page, or help <command> for details.`
fn footer(page: usize, pages: usize, locale: Locale) -> Text {
    let footer = match page < pages {
        true => locale.format("commands-help-next-page", &[("next", (page + 1).into())]),
        false => locale.text("commands-help-details"),
    };

    Text::new().muted(footer)
}

fn holds_star(held: &PermissionSet) -> bool {
    held.iter().any(|node| node.as_str() == "*")
}

fn permission_line(node: &PermissionNode, locale: Locale) -> Text {
    let node = [("node", node.as_str().to_owned().into())];

    Text::new().muted(locale.format("commands-help-permission", &node))
}

impl NamedParam {
    fn help_line(&self, locale: Locale) -> Text {
        let line = Text::new()
            .muted(format!("{} ", locale.text("commands-help-parameter")))
            .argument(format!("{}=<{}>", self.prefix, self.name));

        match self.summary.is_empty() {
            true => line,
            false => line.muted(format!("  {}", self.summary_in(locale))),
        }
    }
}

impl TargetRule {
    /// The message id of the line `help` describes the target with.
    pub(crate) fn description(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Player => Some("commands-help-targets-player"),
            Self::Online => Some("commands-help-targets-online"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arg::ArgType;
    use crate::render::{plain, unity_rich};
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

        plain(
            &registry
                .describe(words[0], &words[1..], &held, Locale::EnUs)
                .unwrap(),
        )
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
    fn a_star_holder_is_not_shown_a_command_node_that_runs_nothing_beside_granted_branches() {
        let registry = CommandRegistry::new(vec![testing::proto()]).unwrap();
        let lines = plain(
            &registry
                .describe("proto", &[], &PermissionSet::all(), Locale::EnUs)
                .unwrap(),
        );
        let nodes: Vec<&str> = lines
            .iter()
            .map(String::as_str)
            .filter(|line| line.starts_with("Permission:"))
            .collect();

        assert_eq!(
            nodes,
            [
                "Permission: admin.proto.remap",
                "Permission: admin.proto.schema"
            ]
        );
    }

    #[test]
    fn a_command_with_no_summary_gets_a_bare_heading() {
        assert_eq!(describe("*", &["heal"])[0], "heal");
    }

    #[test]
    fn a_summary_naming_a_message_is_read_in_the_callers_locale() {
        let gacha = command("gacha", "command.gacha")
            .summary("command-gacha-summary")
            .runs("gacha");
        let registry = CommandRegistry::new(vec![gacha]).unwrap();
        let held = PermissionSet::all();
        let japanese = Locale::JaJp.text("command-gacha-summary");

        let described = registry.describe("gacha", &[], &held, Locale::JaJp);
        let listed = plain(&registry.list(&held, Locale::JaJp));

        assert_ne!(japanese, Locale::EnUs.text("command-gacha-summary"));
        assert_eq!(plain(&described.unwrap())[0], format!("gacha: {japanese}"));
        assert!(
            listed.iter().any(|line| line.ends_with(&japanese)),
            "{listed:?}"
        );
    }

    const NAMES: [&str; 20] = [
        "c01", "c02", "c03", "c04", "c05", "c06", "c07", "c08", "c09", "c10", "c11", "c12", "c13",
        "c14", "c15", "c16", "c17", "c18", "c19", "c20",
    ];

    /// Twenty commands and the two builtins: two terminal pages, three chat pages.
    fn crowded() -> CommandRegistry<Handler> {
        let commands = NAMES
            .iter()
            .map(|name| command(name, &format!("command.{name}")).runs(*name))
            .collect();

        CommandRegistry::new(commands).unwrap()
    }

    fn page(layout: HelpLayout, page: u32) -> Result<Reply, ErrorKind> {
        crowded().page(&PermissionSet::all(), layout, page, Locale::EnUs)
    }

    #[test]
    fn a_terminal_page_holds_15_commands_between_a_header_and_a_footer() {
        let lines = plain(&page(HelpLayout::Terminal, 1).unwrap());

        assert_eq!(lines.len(), 17);
        assert_eq!(lines[0], "Commands (page 1 of 2)");
        assert_eq!(lines[1], "c01");
        assert_eq!(lines[15], "c15");
        assert_eq!(
            lines[16],
            "Type help 2 for the next page, or help <command> for details."
        );
    }

    #[test]
    fn the_last_page_points_only_at_help_on_one_command() {
        let lines = plain(&page(HelpLayout::Terminal, 2).unwrap());

        assert_eq!(lines[0], "Commands (page 2 of 2)");
        assert_eq!(lines[1..lines.len() - 1].len(), 7);
        assert_eq!(lines[lines.len() - 1], "Type help <command> for details.");
    }

    #[test]
    fn a_chat_page_sends_each_command_as_its_own_message() {
        let reply = page(HelpLayout::Chat, 2).unwrap();

        let messages = unity_rich(&reply, Locale::EnUs);

        assert_eq!(messages.len(), 10);
        assert!(
            messages[0].contains("Commands (page 2 of 3)"),
            "{messages:?}"
        );
        assert_eq!(messages[1], "<color=#3D9BE9>c09</color>");
        assert!(messages[9].contains("help 3"), "{messages:?}");
    }

    #[test]
    fn a_page_past_the_last_names_the_last() {
        let error = page(HelpLayout::Chat, 4).unwrap_err();

        assert_eq!(
            error.to_string(),
            "There is no page 4. Type help 3 for the last page."
        );
        assert!(page(HelpLayout::Terminal, 0).is_err());
    }

    /// `widget` requires a node of another plan's and one of its own.
    fn with_other_nodes() -> CommandRegistry<Handler> {
        let widget = command("widget", "command.widget").then(
            arg("id", ArgType::int(1, 9))
                .param(
                    param("c", "cooldown", ArgType::int(0, 1)).requires("testing.widget.ignore_cd"),
                )
                .param(param("f", "fast", ArgType::int(0, 1)).requires("command.widget.fast"))
                .runs("widget"),
        );

        CommandRegistry::new(vec![widget]).unwrap()
    }

    #[test]
    fn the_last_page_lists_other_plans_nodes_to_a_star_holder() {
        let registry = with_other_nodes();

        let terminal = plain(
            &registry
                .page(&PermissionSet::all(), HelpLayout::Terminal, 1, Locale::EnUs)
                .unwrap(),
        );
        let chat = registry
            .page(&PermissionSet::all(), HelpLayout::Chat, 1, Locale::EnUs)
            .unwrap();

        assert_eq!(
            terminal[terminal.len() - 2..],
            [
                "Permission: testing.widget.ignore_cd",
                "Type help <command> for details.",
            ]
        );
        let messages = unity_rich(&chat, Locale::EnUs);
        assert_eq!(messages.len(), 6);
        assert!(
            messages[4].contains("testing.widget.ignore_cd"),
            "{messages:?}"
        );
    }

    #[test]
    fn the_last_page_hides_other_plans_nodes_from_everyone_else() {
        let held = PermissionSet::parse("command.widget,testing.widget.ignore_cd").unwrap();

        let lines = plain(
            &with_other_nodes()
                .page(&held, HelpLayout::Terminal, 1, Locale::EnUs)
                .unwrap(),
        );

        assert!(
            !lines.iter().any(|line| line.starts_with("Permission:")),
            "{lines:?}"
        );
    }

    #[test]
    fn a_star_holder_denied_a_node_does_not_see_it_listed() {
        for held in ["*,-testing.*", "*,-testing.widget.ignore_cd"] {
            let held = PermissionSet::parse(held).unwrap();

            let lines = plain(
                &with_other_nodes()
                    .page(&held, HelpLayout::Terminal, 1, Locale::EnUs)
                    .unwrap(),
            );

            assert!(
                !lines.iter().any(|line| line.contains("ignore_cd")),
                "{lines:?}"
            );
        }
    }

    #[test]
    fn many_declared_nodes_page_on_in_chat_and_none_is_cut() {
        let mut registry = CommandRegistry::<Handler>::new(Vec::new()).unwrap();
        let nodes: Vec<String> = (1..=12).map(|at| format!("testing.node{at:02}")).collect();
        for node in &nodes {
            registry
                .declare(PermissionNode::parse(node).unwrap())
                .unwrap();
        }

        let mut messages = Vec::new();
        for (page, heading) in [
            (1, "Commands (page 1 of 2)"),
            (2, "Permissions (page 2 of 2)"),
        ] {
            let reply = registry
                .page(&PermissionSet::all(), HelpLayout::Chat, page, Locale::EnUs)
                .unwrap();
            let sent = unity_rich(&reply, Locale::EnUs);
            assert!(sent[0].contains(heading), "{sent:?}");
            assert!(sent.last().unwrap().contains("for details."), "{sent:?}");
            messages.extend(sent);
        }

        for node in &nodes {
            assert!(
                messages
                    .iter()
                    .any(|message| message.contains(node.as_str())),
                "{node}"
            );
        }
    }

    #[test]
    fn a_node_declared_outside_every_command_is_listed_on_the_last_page() {
        let mut registry = CommandRegistry::<Handler>::new(Vec::new()).unwrap();
        registry
            .declare(PermissionNode::parse("testing.widget.ignore_cd").unwrap())
            .unwrap();

        let lines = plain(
            &registry
                .page(&PermissionSet::all(), HelpLayout::Terminal, 1, Locale::EnUs)
                .unwrap(),
        );

        assert_eq!(
            lines[lines.len() - 2],
            "Permission: testing.widget.ignore_cd"
        );
    }

    #[test]
    fn a_declared_node_another_game_then_takes_for_a_command_is_not_listed() {
        let mut registry = CommandRegistry::<Handler>::new(Vec::new()).unwrap();
        registry
            .declare(PermissionNode::parse("command.say.loud").unwrap())
            .unwrap();
        let say: CommandDef<Handler> =
            command("say", "command.say").then(arg("text", ArgType::greedy(100)).runs("x"));

        let rejected = registry.replace_remote(vec![say.compile().unwrap().flatten()], |_| "x");
        let lines = plain(
            &registry
                .page(&PermissionSet::all(), HelpLayout::Terminal, 1, Locale::EnUs)
                .unwrap(),
        );

        assert!(rejected.is_empty());
        assert!(
            !lines.iter().any(|line| line.contains("command.say.loud")),
            "{lines:?}"
        );
    }

    #[test]
    fn a_declared_node_a_command_also_requires_is_listed_once() {
        let mut registry = with_other_nodes();
        registry
            .declare(PermissionNode::parse("testing.widget.ignore_cd").unwrap())
            .unwrap();
        registry
            .declare(PermissionNode::parse("testing.widget.ignore_cd").unwrap())
            .unwrap();

        let lines = plain(
            &registry
                .page(&PermissionSet::all(), HelpLayout::Terminal, 1, Locale::EnUs)
                .unwrap(),
        );

        let listed: Vec<&String> = lines
            .iter()
            .filter(|line| line.starts_with("Permission:"))
            .collect();
        assert_eq!(listed, ["Permission: testing.widget.ignore_cd"]);
    }

    #[test]
    fn an_unpaged_list_holds_every_command_and_no_header() {
        let reply = page(HelpLayout::Unpaged, 1).unwrap();

        assert_eq!(reply.lines.len(), 22);
        assert_eq!(reply.lines[0].to_plain(), "c01");
    }

    #[test]
    fn help_on_one_command_in_chat_shows_8_paths_and_how_to_narrow_them() {
        let mut wide = command("wide", "command.wide");
        for name in &NAMES[..10] {
            wide = wide.then(literal(name).runs(*name));
        }
        let registry = CommandRegistry::new(vec![wide]).unwrap();
        let held = PermissionSet::all();

        let chat = registry
            .describe_in("wide", &[], &held, HelpLayout::Chat, Locale::EnUs)
            .unwrap();
        let terminal = registry.describe("wide", &[], &held, Locale::EnUs).unwrap();

        let lines = plain(&chat);
        assert_eq!(lines[1..9].len(), 8);
        assert_eq!(lines[8], "wide c08");
        assert_eq!(
            lines[lines.len() - 1],
            "Showing 8 of 10 paths. Type help wide <subcommand> to narrow them down."
        );
        assert!(plain(&terminal).iter().any(|line| line == "wide c10"));
    }

    #[test]
    fn paths_that_branch_after_the_player_slot_are_not_narrowed_by_subcommand() {
        let mut slot = player();
        for name in &NAMES[..9] {
            slot = slot.then(literal(name).runs(*name));
        }
        let kill = command("kill", "command.kill")
            .target(TargetRule::Online)
            .then(slot);
        let registry = CommandRegistry::new(vec![kill]).unwrap();

        let lines = plain(
            &registry
                .describe_in(
                    "kill",
                    &[],
                    &PermissionSet::all(),
                    HelpLayout::Chat,
                    Locale::EnUs,
                )
                .unwrap(),
        );

        assert_eq!(lines[lines.len() - 1], "Showing 8 of 9 paths.");
    }

    #[test]
    fn a_word_past_a_command_with_no_subcommands_is_unexpected() {
        let registry = testing::registry();
        let held = PermissionSet::all();

        let error = registry
            .describe("give", &["x"], &held, Locale::EnUs)
            .unwrap_err();

        assert_eq!(error.to_string(), "The command ends before \"x\".");
    }

    #[test]
    fn a_subcommand_the_caller_lacks_is_unknown_to_them() {
        let registry = testing::registry();
        let held = PermissionSet::parse("command.quest.accept").unwrap();

        let error = registry
            .describe("quest", &["clear"], &held, Locale::EnUs)
            .unwrap_err();

        assert_eq!(error.to_string(), "Expected accept, but got \"clear\".");
    }
}
