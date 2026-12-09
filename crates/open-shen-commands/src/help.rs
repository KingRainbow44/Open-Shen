//! `help`: the commands a caller may run, or one command in full; unpaged.

use open_shen_types::PermissionSet;

use crate::args::Args;
use crate::error::{ErrorKind, Expectation, closest};
use crate::registry::{CommandRegistry, Found};
use crate::text::{Reply, Status, Text};
use crate::tree::{CommandTree, NodeId, NodeKind};

/// One line per command `held` may run, alphabetical: name, shortest usage, summary.
pub fn list<H>(registry: &CommandRegistry<H>, held: &PermissionSet) -> Reply {
    let mut lines: Vec<(String, Text)> = Vec::new();
    for tree in registry.builtins() {
        lines.push((tree.name().to_owned(), summary_line(tree)));
    }

    for tree in registry.commands() {
        if tree.allows_any(held) {
            lines.push((tree.name().to_owned(), summary_line(tree)));
        }
    }

    lines.sort_by(|a, b| a.0.cmp(&b.0));

    Reply {
        status: Status::Info,
        lines: lines.into_iter().map(|(_, line)| line).collect(),
        breaks: Vec::new(),
    }
}

/// `help <command> [subcommand...]`: usage under that path, summary, aliases, and nodes for `*`.
pub fn describe<H>(
    registry: &CommandRegistry<H>,
    args: &Args,
    held: &PermissionSet,
) -> Result<Reply, ErrorKind> {
    let name = args.str("command").unwrap_or_default();
    let subcommands = args.strs("subcommands").unwrap_or_default();

    match registry.find(name) {
        Some(Found::Builtin(tree)) => describe_tree(tree, &subcommands, held),
        Some(Found::Command(tree)) if tree.allows_any(held) => {
            describe_tree(tree, &subcommands, held)
        }
        _ => Err(unknown_command(registry, name, held)),
    }
}

pub(crate) fn unknown_command<H>(
    registry: &CommandRegistry<H>,
    name: &str,
    held: &PermissionSet,
) -> ErrorKind {
    let builtins = registry.builtins().iter().map(CommandTree::name);
    let commands = registry
        .commands()
        .iter()
        .filter(|tree| tree.allows_any(held))
        .map(CommandTree::name);

    ErrorKind::UnknownCommand {
        name: name.into(),
        closest: closest(name, builtins.chain(commands)),
    }
}

fn describe_tree<H>(
    tree: &CommandTree<H>,
    subcommands: &[&str],
    held: &PermissionSet,
) -> Result<Reply, ErrorKind> {
    let mut node = CommandTree::<H>::ROOT;
    for word in subcommands {
        node = subcommand(tree, node, word)?;
    }

    let mut reply = Reply::info(
        Text::new()
            .heading(tree.name())
            .plain(": ")
            .plain(tree.summary()),
    );
    for line in tree.usage_under(node) {
        reply = reply.line(line);
    }

    if !tree.aliases().is_empty() {
        reply = reply.line(Text::new().muted(format!("Aliases: {}", tree.aliases().join(", "))));
    }

    if held.iter().any(|node| node.as_str() == "*") {
        for granted in tree
            .nodes()
            .iter()
            .filter_map(|node| node.permission.as_ref())
        {
            reply = reply.line(Text::new().muted(format!("Permission: {}", granted.as_str())));
        }
    }

    Ok(reply)
}

fn subcommand<H>(tree: &CommandTree<H>, node: NodeId, word: &str) -> Result<NodeId, ErrorKind> {
    if let Some((id, _)) = tree
        .children(node)
        .find(|(_, child)| child.kind.matches_literal(word))
    {
        return Ok(id);
    }

    let names: Vec<&str> = tree
        .children(node)
        .filter(|(_, child)| matches!(child.kind, NodeKind::Literal { .. }))
        .map(|(_, child)| child.kind.name())
        .collect();

    Err(ErrorKind::Expected {
        expected: names
            .iter()
            .map(|name| Expectation::Literal((*name).into()))
            .collect(),
        got: Some(word.into()),
        closest: closest(word, names),
    })
}

/// The command, its shortest usage after the name, and its summary.
fn summary_line<H>(tree: &CommandTree<H>) -> Text {
    let shortest = tree
        .usage()
        .into_iter()
        .min_by_key(|line| line.to_plain().len())
        .unwrap_or_default();
    let tail = shortest.to_plain()[tree.name().len()..].to_owned();

    Text::new()
        .command(tree.name())
        .argument(tail)
        .muted(format!("  {}", tree.summary()))
}
