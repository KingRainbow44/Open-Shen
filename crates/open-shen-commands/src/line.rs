//! The line path every frontend shares: words, the command, the parse, the grant check.

use open_shen_types::PermissionNode;

use crate::error::ParseError;
use crate::help;
use crate::parse::{Context, Parsed, command_words, parse_words};
use crate::player::PlayerSpec;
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
}

impl Denied {
    pub fn reply(&self) -> Reply {
        Reply::error(format!(
            "You do not have the permission {}, which this command needs.",
            self.node.as_str()
        ))
    }
}

pub fn run_line<'r, H>(
    registry: &'r CommandRegistry<H>,
    line: &str,
    cx: &Context<'_>,
) -> LineOutcome<'r, H> {
    let words = match command_words(line) {
        Ok(words) => words,
        Err(error) => return LineOutcome::Invalid(error.reply(line, &[])),
    };

    let Some(first) = words.first() else {
        return LineOutcome::Reply(Reply::info("Type help to list the commands."));
    };

    match registry.find(&first.text) {
        Some(Found::Builtin(tree)) => builtin(registry, tree, &words, line, cx),
        Some(Found::Command(tree)) => command(tree, &words, line, cx),
        None => {
            let kind = help::unknown_command(registry, &first.text, cx.permissions);
            let error = ParseError { kind, span: first.span.clone(), node: None };
            LineOutcome::Invalid(error.reply(line, &[]))
        }
    }
}

fn command<'r, H>(
    tree: &'r CommandTree<H>,
    words: &[crate::reader::Word],
    line: &str,
    cx: &Context<'_>,
) -> LineOutcome<'r, H> {
    let parsed = match parse_words(tree, words, line.len(), cx) {
        Ok(parsed) => parsed,
        Err(error) => return invalid(tree, &error, line),
    };

    let required = tree.required(&parsed.path);
    if let Some(node) = required.iter().find(|node| !cx.permissions.allows(node)) {
        return LineOutcome::Denied(Denied {
            command: tree.name().into(),
            node: node.clone(),
            target: parsed.target,
        });
    }

    LineOutcome::Run(Dispatch {
        command: tree,
        handler: tree.run(parsed.run),
        parsed,
        required,
    })
}

fn builtin<'r, H>(
    registry: &CommandRegistry<H>,
    tree: &CommandTree<Builtin>,
    words: &[crate::reader::Word],
    line: &str,
    cx: &Context<'_>,
) -> LineOutcome<'r, H> {
    let parsed = match parse_words(tree, words, line.len(), cx) {
        Ok(parsed) => parsed,
        Err(error) => return invalid(tree, &error, line),
    };

    match tree.run(parsed.run) {
        Builtin::Target => LineOutcome::SetTarget(parsed.target),
        Builtin::Help if parsed.args.has("command") => {
            match help::describe(registry, &parsed.args, cx.permissions) {
                Ok(reply) => LineOutcome::Reply(reply),
                Err(kind) => {
                    let span =
                        words[1].span.start..words.last().map_or(line.len(), |word| word.span.end);
                    let error = ParseError { kind, span, node: None };
                    LineOutcome::Invalid(error.reply(line, &[]))
                }
            }
        }
        Builtin::Help => LineOutcome::Reply(help::list(registry, cx.permissions)),
    }
}

fn invalid<'r, H, R>(tree: &CommandTree<H>, error: &ParseError, line: &str) -> LineOutcome<'r, R> {
    LineOutcome::Invalid(error.reply(line, &tree.usage_for_error(error.node)))
}

#[cfg(test)]
mod tests {
    use open_shen_types::PermissionSet;

    use super::*;
    use crate::parse::TargetSource;
    use crate::render::plain;
    use crate::testing::{self, Handler, LUMINE};
    use crate::tree::{RAW_WORDS, TargetRule, legacy};

    fn outcome(registry: &CommandRegistry<Handler>, held: &str, line: &str) -> Vec<String> {
        let held = PermissionSet::parse(held).unwrap();
        let cx = testing::context(&held, TargetSource::None);

        match run_line(registry, line, &cx) {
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
            "Error: There is no command called \"gvie\"."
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
                "heal <player>  ",
                "help [command] [subcommands...]  List the commands you may run, or describe one.",
                "target off  Remember a target for the commands that follow, or forget it.",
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
        assert!(aliased.iter().any(|line| line == "Aliases: questreport"));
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

        let LineOutcome::Run(dispatch) = run_line(&registry, r#"rain @7 x5 "b c""#, &cx) else {
            panic!("rain runs");
        };

        assert_eq!(
            dispatch.parsed.args.strs(RAW_WORDS),
            Ok(vec!["@7", "x5", "b c"])
        );
        assert!(matches!(
            run_line(&registry, "rain", &cx),
            LineOutcome::Run(_)
        ));
    }
}
