//! The Markdown command reference, `docs/wiki/COMMANDS.md`, generated from a registry.

use open_shen_i18n::Locale;
use open_shen_types::PermissionSet;

use crate::registry::CommandRegistry;
use crate::tree::{CommandTree, NamedParam, localized};

const NOTATION: &str = "\
Each usage line is one form of the command:

- a plain word is typed as shown;
- `<name>` is a value the line must give, and `[name]` is one it may leave out;
- `<name>...` takes one or more words, `<name...>` takes the rest of the line, and `[name...]` is
  either but may be left out;
- `[x=<count>]` is a named parameter, written `x5`, `x=5` or `count=5`, after the other values and
  in any order;
- a value with spaces, or one that would read as a named parameter, goes in double quotes:
  `\"Mystic Enhancement Ore\"`;
- `<player>` is `@<uid>`, `@s` (the player who runs the line), `@a` (every online player), `@w`
  (every player in the caller's world), or the uid or nickname of an online player. An offline
  player takes `@<uid>`. `@a` and `@w` need `command.selector.many`. After `target`, a line may
  leave `<player>` out;
- `<player|x y z>` is a position: one player online on the target's game server, written as for
  `<player>` but never `@a` or `@w`, or three coordinates. A coordinate is a number, `~` for the
  caller's own coordinate on that axis, or `~` followed by a number to add to it (`~ ~10 ~`,
  `100 ~ ~-5`). `~` reads the position of the player who runs the line, so the console, the CLI
  and the admin API must type numbers, and it may only move a player in the caller's own world. A
  `[scene]` may follow three coordinates only, and with `~` it must be the caller's own scene.

Each section ends with the permission nodes of its command: the command's own node, those of its
subcommands and of the words and named parameters that need their own grant, and `.others`, which
a line aimed at another player, or naming another player as a position, needs.
[Permissions](ADMINISTRATION.md#permissions) describes how nodes are granted.
";

impl<H> CommandRegistry<H> {
    /// This server's commands and the builtins in alphabetical order, other games' left out.
    pub fn reference(&self, regenerate: &str) -> String {
        let builtins = self
            .builtins()
            .iter()
            .map(|tree| (tree.name(), section(tree)));
        let commands = self
            .commands()
            .iter()
            .map(|tree| (tree.name(), section(tree)));
        let mut sections: Vec<(&str, String)> = builtins.chain(commands).collect();
        sections.sort_by(|a, b| a.0.cmp(b.0));

        let mut page = format!(
            "# Commands\n\nThis page lists every command the game server accepts, in alphabetical \
             order.\n\n> [!IMPORTANT]\n> This page is generated from the command tree. Do not edit \
             it by hand. Regenerate it\n> with `{regenerate}`.\n\n{NOTATION}"
        );
        for (_, section) in sections {
            page.push('\n');
            page.push_str(&section);
        }

        page
    }
}

fn section<T>(tree: &CommandTree<T>) -> String {
    let mut paragraphs = typed_paragraphs(tree);

    if !tree.aliases().is_empty() {
        let aliases: Vec<String> = tree.aliases().iter().map(|alias| code(alias)).collect();
        paragraphs.push(format!("Aliases: {}.", aliases.join(", ")));
    }

    if let Some(target) = tree.target().description() {
        paragraphs.push(Locale::EnUs.text(target));
    }

    paragraphs.push(permissions(tree));

    format!("## {}\n\n{}\n", tree.name(), paragraphs.join("\n\n"))
}

/// The summary, a usage line per path with its own summary, and the named parameters.
fn typed_paragraphs<T>(tree: &CommandTree<T>) -> Vec<String> {
    let held = PermissionSet::all();
    let mut paragraphs = Vec::new();
    if !tree.summary().is_empty() {
        paragraphs.push(prose(&tree.summary_in(Locale::EnUs)));
    }

    let usage: Vec<String> = tree
        .paths_under(CommandTree::<T>::ROOT, &held)
        .iter()
        .map(|path| {
            let line = format!("- {}", code(&tree.usage_line(path, &held).to_plain()));
            match tree.path_summary(path) {
                Some(summary) => format!("{line}: {}", prose(&localized(summary, Locale::EnUs))),
                None => line,
            }
        })
        .collect();
    paragraphs.push(usage.join("\n"));

    let allowed = tree.allowed_nodes(&held);
    let params = tree.params_around(CommandTree::<T>::ROOT, &allowed, &held);
    if !params.is_empty() {
        let lines: Vec<String> = params.into_iter().map(param_line).collect();
        paragraphs.push(format!("Named parameters:\n\n{}", lines.join("\n")));
    }

    paragraphs
}

fn param_line(param: &NamedParam) -> String {
    let short = code(&format!("{}=<{}>", param.prefix, param.name));
    let forms = match param.prefix == param.name {
        true => short,
        false => format!("{short} or {}", code(&format!("{0}=<{0}>", param.name))),
    };

    let mut notes: Vec<String> = Vec::new();
    if !param.summary.is_empty() {
        notes.push(prose(&param.summary_in(Locale::EnUs)));
    }
    if let Some(node) = &param.requires {
        notes.push(format!("Requires {}.", code(node.as_str())));
    }

    match notes.is_empty() {
        true => format!("- {forms}"),
        false => format!("- {forms}: {}", notes.join(" ")),
    }
}

fn permissions<T>(tree: &CommandTree<T>) -> String {
    let nodes: Vec<String> = tree
        .nodes_around(CommandTree::<T>::ROOT)
        .iter()
        .map(|node| code(node.as_str()))
        .collect();

    match nodes.is_empty() {
        true => "Any caller may run this command.".to_owned(),
        false => format!("Permissions: {}.", nodes.join(", ")),
    }
}

fn code(text: &str) -> String {
    format!("`{text}`")
}

/// Summaries are plain text: GitHub would read `<text>` as a tag and `*x*` as emphasis.
fn prose(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '*' | '_' | '`' | '\\' => {
                escaped.push('\\');
                escaped.push(c);
            }
            _ => escaped.push(c),
        }
    }

    escaped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arg::ArgType;
    use crate::testing::{self, Handler};
    use crate::tree::{CommandDef, TargetRule, arg, command, literal, param, player};

    fn summon() -> CommandDef<Handler> {
        command("summon", "command.summon")
            .alias("sm")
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
            .then(literal("bird").then(player().runs("bird")))
    }

    fn reference(defs: Vec<CommandDef<Handler>>) -> String {
        CommandRegistry::new(defs).unwrap().reference("bless it")
    }

    /// The text from `## name` up to the next heading.
    fn section(page: &str, name: &str) -> String {
        let start = page.find(&format!("\n## {name}\n")).unwrap() + 1;
        let rest = &page[start..];
        let end = rest[3..].find("\n\n## ").map_or(rest.len(), |at| at + 4);

        rest[..end].to_owned()
    }

    #[test]
    fn a_command_lists_its_usage_parameters_aliases_target_and_permissions() {
        let page = reference(vec![summon()]);

        assert_eq!(
            section(&page, "summon"),
            "## summon

Summon a creature beside a player.

- `summon beast <player> <level> [x=<count>] [e=<elite>]`: At a level of your choice.
- `summon bird <player>`

Named parameters:

- `x=<count>` or `count=<count>`: How many.
- `e=<elite>` or `elite=<elite>`: Requires `command.summon.elite`.

Aliases: `sm`.

Targets an online player.

Permissions: `command.summon`, `command.summon.beast`, `command.summon.elite`, \
`command.summon.bird`, `command.summon.others`.
"
        );
    }

    #[test]
    fn commands_and_builtins_come_in_alphabetical_order() {
        let page = reference(vec![testing::kill(), summon(), testing::give()]);

        let headings: Vec<&str> = page
            .lines()
            .filter_map(|line| line.strip_prefix("## "))
            .collect();

        assert_eq!(headings, ["give", "help", "kill", "summon", "target"]);
    }

    #[test]
    fn a_builtin_says_that_anyone_may_run_it() {
        let page = reference(Vec::new());

        assert!(
            section(&page, "target").ends_with("Any caller may run this command.\n"),
            "{page}"
        );
    }

    #[test]
    fn markup_in_a_summary_stays_text() {
        let def = command("echo", "command.echo")
            .summary("Repeat <text> with *stars*, `ticks` and_underscores.")
            .runs("echo");

        assert!(
            reference(vec![def])
                .contains(r"Repeat &lt;text&gt; with \*stars\*, \`ticks\` and\_underscores."),
        );
    }

    #[test]
    fn other_games_commands_are_left_out() {
        let mut registry = CommandRegistry::new(vec![testing::give()]).unwrap();
        let remote = summon().compile().unwrap().flatten();
        registry.replace_remote(vec![remote], |_| "remote");

        assert!(!registry.reference("bless it").contains("## summon"));
    }

    #[test]
    fn the_page_says_how_to_regenerate_it() {
        let page = reference(Vec::new());

        assert!(page.starts_with("# Commands\n\nThis page lists"), "{page}");
        assert!(page.contains("`bless it`"), "{page}");
    }
}
