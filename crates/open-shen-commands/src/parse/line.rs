//! The line path every frontend shares: words, the command, the parse, the grant check.

use open_shen_i18n::Locale;
use open_shen_types::PermissionNode;

use crate::arg::player::PlayerSpec;
use crate::error::{ErrorKind, ParseError};
use crate::parse::{Context, Parsed, command_words, parse_words};
use crate::reader::Word;
use crate::registry::{Builtin, CommandRegistry, Found};
use crate::text::Reply;
use crate::tree::CommandTree;

/// What a line came to; only `Run` reaches a handler.
pub enum LineOutcome<'r, H> {
    Run(Dispatch<'r, H>),
    /// Answered here: `help` and the empty line.
    Reply(Reply),
    /// `target`: `None` forgets the remembered target.
    SetTarget(Option<PlayerSpec>),
    /// A line that does not parse, or names no command.
    Invalid(Reply),
    /// Parsed, but the caller lacks a grant; the frontend writes the audit row.
    Denied(Denied),
}

/// A line the caller may run; `.others` and selector grants wait for `for_target`.
pub struct Dispatch<'r, H> {
    pub command: &'r CommandTree<H>,
    pub handler: &'r H,
    pub parsed: Parsed,
    pub required: Vec<PermissionNode>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Denied {
    pub command: Box<str>,
    pub node: PermissionNode,
    pub target: Option<PlayerSpec>,
    /// The caller's, which `reply` is written in.
    pub locale: Locale,
}

impl Denied {
    pub fn reply(&self) -> Reply {
        denied(&self.node, self.locale)
    }
}

/// The refusal of a line that needs `node`, which the caller lacks.
pub fn denied(node: &PermissionNode, locale: Locale) -> Reply {
    let node = [("node", node.as_str().to_owned().into())];

    Reply::error(locale.format("commands-denied", &node))
}

impl<H> CommandRegistry<H> {
    pub fn run_line<'r>(&'r self, line: &str, cx: &Context<'_>) -> LineOutcome<'r, H> {
        let words = match command_words(line) {
            Ok(words) => words,
            Err(error) => return LineOutcome::Invalid(error.reply(line, &[], cx.locale)),
        };

        let Some(first) = words.first() else {
            let hint = cx.locale.text("commands-type-help");
            return LineOutcome::Reply(Reply::info(hint));
        };

        match self.find(&first.text) {
            Some(Found::Builtin(tree)) => self.builtin(tree, &words, line, cx),
            // One the caller may not run answers like a missing one, so nothing parses for them.
            Some(Found::Command(tree)) if tree.allows_any(cx.permissions) => {
                tree.run_words(&words, line, cx)
            }
            Some(Found::Command(_)) | None => {
                let kind = self.unknown_command(&first.text, cx.permissions);
                let error = ParseError { kind, span: first.span.clone(), node: None };
                LineOutcome::Invalid(error.reply(line, &[], cx.locale))
            }
        }
    }

    fn builtin<'r>(
        &self,
        tree: &CommandTree<Builtin>,
        words: &[Word],
        line: &str,
        cx: &Context<'_>,
    ) -> LineOutcome<'r, H> {
        let parsed = match parse_words(tree, words, line.len(), cx) {
            Ok(parsed) => parsed,
            Err(error) => return tree.invalid(&error, line, cx),
        };

        let args = &parsed.args;
        match tree.run(parsed.run) {
            Builtin::Target => LineOutcome::SetTarget(parsed.target),
            Builtin::Help if args.has("command") => {
                let command = args.str("command").unwrap_or_default();
                let subcommands = args.strs("subcommands").unwrap_or_default();
                let described =
                    self.describe_in(command, &subcommands, cx.permissions, cx.help, cx.locale);
                help_outcome(described, words, line, cx.locale)
            }
            Builtin::Help => {
                let page = args
                    .u32_or("page", 1)
                    .expect("help's page is a whole number");
                let page = self.page(cx.permissions, cx.help, page, cx.locale);
                help_outcome(page, words, line, cx.locale)
            }
        }
    }
}

/// A help error marks every word after `help`.
fn help_outcome<'r, H>(
    reply: Result<Reply, ErrorKind>,
    words: &[Word],
    line: &str,
    locale: Locale,
) -> LineOutcome<'r, H> {
    match reply {
        Ok(reply) => LineOutcome::Reply(reply),
        Err(kind) => {
            let start = words.get(1).map_or(line.len(), |word| word.span.start);
            let end = words.last().map_or(line.len(), |word| word.span.end);
            let error = ParseError { kind, span: start..end.max(start), node: None };
            LineOutcome::Invalid(error.reply(line, &[], locale))
        }
    }
}

impl<H> CommandTree<H> {
    fn run_words<'r>(&'r self, words: &[Word], line: &str, cx: &Context<'_>) -> LineOutcome<'r, H> {
        let parsed = match parse_words(self, words, line.len(), cx) {
            Ok(parsed) => parsed,
            Err(error) => return self.invalid(&error, line, cx),
        };

        let required = self.required(&parsed);
        if let Some(node) = required.iter().find(|node| !cx.permissions.allows(node)) {
            return LineOutcome::Denied(Denied {
                command: self.name().into(),
                node: node.clone(),
                target: parsed.target,
                locale: cx.locale,
            });
        }

        LineOutcome::Run(Dispatch {
            command: self,
            handler: self.run(parsed.run),
            parsed,
            required,
        })
    }

    fn invalid<'r, R>(
        &self,
        error: &ParseError,
        line: &str,
        cx: &Context<'_>,
    ) -> LineOutcome<'r, R> {
        let usage = self.usage_for_error(error.node, cx.permissions);

        LineOutcome::Invalid(error.reply(line, &usage, cx.locale))
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::PermissionSet;

    use super::*;
    use crate::parse::TargetSource;
    use crate::registry::help::HelpLayout;
    use crate::render::plain;
    use crate::testing::{self, Handler, LUMINE};
    use crate::tree::{RAW_WORDS, TargetRule, legacy};

    fn outcome(registry: &CommandRegistry<Handler>, held: &str, line: &str) -> Vec<String> {
        let held = PermissionSet::parse(held).unwrap();
        let cx = testing::context(&held, TargetSource::None);

        match registry.run_line(line, &cx) {
            LineOutcome::Run(dispatch) => vec![format!("run {}", dispatch.handler)],
            LineOutcome::Reply(reply) | LineOutcome::Invalid(reply) => plain(&reply),
            LineOutcome::SetTarget(target) => vec![format!("target {target:?}")],
            LineOutcome::Denied(denied) => plain(&denied.reply()),
        }
    }

    fn run(line: &str) -> Vec<String> {
        outcome(&testing::registry(), "*", line)
    }

    #[test]
    fn an_empty_line_points_at_help() {
        assert_eq!(run("  "), ["Type help to list the commands."]);
        assert_eq!(run("/"), ["Type help to list the commands."]);
        assert_eq!(run(""), ["Type help to list the commands."]);
    }

    #[test]
    fn a_parsed_line_runs_its_handler() {
        assert_eq!(run("give @s mora 10"), ["run give"]);
    }

    #[test]
    fn an_unknown_command_offers_the_closest_names_the_caller_may_run() {
        let registry = testing::registry();

        assert_eq!(
            outcome(&registry, "*", "gvie @s mora")[0],
            "Error: There is no command called \"gvie\". Did you mean give?"
        );
        assert_eq!(
            outcome(&registry, "command.heal", "gvie @s mora")[0],
            "Error: There is no command called \"gvie\". Type help to list the commands."
        );
    }

    #[test]
    fn a_command_the_caller_may_not_run_reads_as_unknown() {
        let registry = testing::registry();

        for (line, name) in [
            ("quest", "quest"),
            ("give Paimon 202", "give"),
            ("give 8 202", "give"),
        ] {
            assert_eq!(
                outcome(&registry, "", line)[0],
                format!(
                    "Error: There is no command called \"{name}\". Type help to list the commands."
                ),
                "{line}"
            );
        }
    }

    #[test]
    fn a_parse_error_names_only_the_subcommands_the_caller_may_run() {
        let registry = testing::registry();
        let held = "command.quest.accept";

        assert_eq!(
            outcome(&registry, held, "quest")[0],
            "Error: Expected accept at the end of the line."
        );
        assert_eq!(
            outcome(&registry, held, "quest clea")[0],
            "Error: Expected accept, but got \"clea\"."
        );
    }

    #[test]
    fn a_subcommand_the_caller_lacks_is_denied_after_the_parse() {
        let registry = testing::registry();
        let held = "command.quest.*,-command.quest.clear";

        assert_eq!(
            outcome(&registry, held, "quest accept @s 351"),
            ["run accept"]
        );
        assert_eq!(
            outcome(&registry, held, "quest clear @s 351"),
            [
                "Error: You do not have the permission command.quest.clear, which this command needs."
            ]
        );
        assert_eq!(
            outcome(
                &registry,
                "command.quest.accept",
                "quest accept @s 351 force"
            )[0],
            "Error: You do not have the permission command.quest.force, which this command needs."
        );
    }

    #[test]
    fn a_parse_error_shows_the_usage_under_its_subcommand() {
        assert_eq!(
            run("quest accept @s"),
            [
                "Error: Expected <quest> at the end of the line.",
                "quest accept @s ",
                "               ^",
                "Usage: quest accept <player> <quest> [force]",
            ]
        );
    }

    #[test]
    fn a_parse_error_shows_only_the_usage_the_caller_may_run() {
        let lines = outcome(
            &testing::registry(),
            "command.quest.accept",
            "quest accept @s",
        );

        assert_eq!(lines[3], "Usage: quest accept <player> <quest>");
    }

    #[test]
    fn target_remembers_a_player_or_forgets() {
        assert_eq!(run("target @s"), ["target Some(Caller)"]);
        assert_eq!(run("T lumine"), [format!("target Some(Uid({LUMINE:?}))")]);
        assert_eq!(run("target OFF"), ["target None"]);
    }

    #[test]
    fn help_lists_only_what_the_caller_may_run_in_alphabetical_order() {
        let lines = outcome(&testing::registry(), "command.give,command.heal", "help");

        assert_eq!(
            lines,
            [
                "give <player> <item> [count]  Give an item to a player.",
                "heal <player>",
                "help [page]  List the commands you may run, or describe one.",
                "target <player>|off  Remember a target for the commands that follow, or forget it.",
            ]
        );
    }

    fn paged(layout: HelpLayout, line: &str) -> Reply {
        let registry = testing::registry();
        let held = PermissionSet::all();
        let cx = Context {
            help: layout,
            ..testing::context(&held, TargetSource::None)
        };

        match registry.run_line(line, &cx) {
            LineOutcome::Reply(reply) | LineOutcome::Invalid(reply) => reply,
            _ => panic!("help answers with a reply"),
        }
    }

    #[test]
    fn help_pages_for_the_frontend_that_asked() {
        let terminal = paged(HelpLayout::Terminal, "help");
        let chat = paged(HelpLayout::Chat, "? 1");

        assert_eq!(terminal.lines[0].to_plain(), "Commands (page 1 of 1)");
        assert!(terminal.breaks.is_empty());
        assert_eq!(chat.breaks, (1..chat.lines.len()).collect::<Vec<_>>());
    }

    #[test]
    fn help_past_the_last_page_marks_the_page() {
        let reply = paged(HelpLayout::Terminal, "help 9");

        assert_eq!(
            plain(&reply),
            [
                "Error: There is no page 9. Type help 1 for the last page.",
                "help 9",
                "     ^",
            ]
        );
    }

    #[test]
    fn help_on_one_command_shows_its_paths_and_nodes_only_to_a_star_holder() {
        let registry = testing::registry();
        let held = "command.quest.*";

        let star = outcome(&registry, "*", "help quest accept");
        let plain = outcome(&registry, held, "help quest accept");
        let aliased = outcome(&registry, "*", "help QUESTREPORT");

        assert_eq!(star[1], "quest accept <player> <quest> [force]");
        assert!(
            star.iter()
                .any(|line| line == "Permission: command.quest.accept")
        );
        assert_eq!(plain[1], star[1]);
        assert!(!plain.iter().any(|line| line.starts_with("Permission")));
        assert!(aliased.iter().any(|line| line == "Aliases: questreport."));
    }

    #[test]
    fn help_on_an_unknown_command_offers_the_closest() {
        assert_eq!(
            run("help gvie")[0],
            "Error: There is no command called \"gvie\". Did you mean give?"
        );
        assert_eq!(
            run("help quest acept")[0],
            "Error: Expected accept, finish, clear or finish-parent, but got \"acept\". Did you \
             mean accept?"
        );
    }

    #[test]
    fn a_legacy_command_receives_its_words_as_typed() {
        let registry = CommandRegistry::new(vec![legacy(
            "rain",
            "command.rain",
            TargetRule::Online,
            "rain",
        )])
        .unwrap();
        let held = PermissionSet::all();
        let cx = testing::context(&held, TargetSource::None);

        let LineOutcome::Run(dispatch) = registry.run_line(r#"rain @7 x5 "b c""#, &cx) else {
            panic!("rain runs");
        };

        assert_eq!(
            dispatch.parsed.args.strs(RAW_WORDS),
            Ok(vec!["@7", "x5", "b c"])
        );
        assert!(matches!(
            registry.run_line("rain", &cx),
            LineOutcome::Run(_)
        ));
    }
}
