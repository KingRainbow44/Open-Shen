//! `CommandRegistry`: every command by name and alias, each tree checked once when built.

mod doc;
pub mod help;
pub(crate) mod suggest;

use std::collections::{HashMap, HashSet};

use open_shen_types::PermissionNode;

use crate::arg::ArgType;
use crate::parse::named;
use crate::tree::grant::{is_selector, others};
use crate::tree::wire::{FlatTree, WireError};
use crate::tree::{
    CommandDef, CommandTree, NamedParam, NodeId, NodeKind, TargetRule, arg, builtin, literal,
    player,
};

/// Commands every registry answers itself, before any handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Help,
    Target,
}

/// Names no command may take: `command.selector.many` must never be a command's node.
const RESERVED: &[&str] = &["selector"];
const MAX_HELP_PAGE: i64 = 999;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RegistryError {
    #[error("command name {0} is used twice")]
    Duplicate(Box<str>),
    #[error("command name {0} is not lowercase ascii, or is digits alone")]
    BadName(Box<str>),
    #[error("command name {0} is reserved")]
    Reserved(Box<str>),
    #[error("command {0} has no permission node")]
    NoPermission(Box<str>),
    #[error(
        "permission node {0} does not parse, has no room for a leading - or .others, or is not below the command's"
    )]
    BadNode(Box<str>),
    #[error("declared node {0} is a wildcard, a negation, too long for a leading - or a selector")]
    BadDeclared(Box<str>),
    #[error("declared node {node} is at, above or under the node of command {command}")]
    DeclaredClash { node: Box<str>, command: Box<str> },
    #[error("command {command} has the node {node} twice, or one under command.selector")]
    NodeCollision { command: Box<str>, node: Box<str> },
    #[error("command {command} has two literals {literal} under one node")]
    DuplicateLiteral {
        command: Box<str>,
        literal: Box<str>,
    },
    #[error("command {command} has a path ending at {node} that runs nothing")]
    DeadEnd { command: Box<str>, node: Box<str> },
    #[error("command {0} has two player arguments on one path")]
    TwoPlayers(Box<str>),
    #[error("command {0} has a target rule its player argument does not match on every path")]
    TargetMismatch(Box<str>),
    #[error("command {command} has the argument or parameter {name} twice on one path")]
    DuplicateArgument { command: Box<str>, name: Box<str> },
    #[error("command {command} has the parameter {name} clashing with another in its scope")]
    NamedCollision { command: Box<str>, name: Box<str> },
    #[error("command {0} has greedy text and named parameters, which would cut the text short")]
    GreedyWithParameters(Box<str>),
    #[error("command {command} has the argument {name} with a type it cannot hold there")]
    BadArgType { command: Box<str>, name: Box<str> },
}

/// Why `replace_remote` left a tree out; the rest still install.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("remote command {name}: {error}")]
pub struct Rejected {
    pub name: Box<str>,
    pub error: WireError,
}

#[derive(Clone)]
pub struct CommandRegistry<H> {
    commands: Vec<CommandTree<H>>,
    remote: Vec<CommandTree<H>>,
    builtins: Vec<CommandTree<Builtin>>,
    by_name: HashMap<Box<str>, Entry>,
    declared: Vec<PermissionNode>,
}

#[derive(Clone, Copy)]
enum Entry {
    Builtin(usize),
    Command(usize),
    Remote(usize),
}

/// A command the registry found by name or alias; local and remote ones alike are `Command`.
pub enum Found<'r, H> {
    Builtin(&'r CommandTree<Builtin>),
    Command(&'r CommandTree<H>),
}

impl<H: Clone> CommandRegistry<H> {
    pub fn new(defs: Vec<CommandDef<H>>) -> Result<Self, RegistryError> {
        let builtins = vec![help().compile()?, target().compile()?];
        let commands = defs
            .into_iter()
            .map(|def| {
                let tree = def.compile()?;
                tree.check()?;
                Ok(tree)
            })
            .collect::<Result<Vec<_>, _>>()?;

        let mut by_name = HashMap::new();
        let builtin_entries = builtins
            .iter()
            .enumerate()
            .map(|(at, tree)| (tree.names(), Entry::Builtin(at)));
        let command_entries = commands
            .iter()
            .enumerate()
            .map(|(at, tree)| (tree.names(), Entry::Command(at)));
        for (names, entry) in builtin_entries.chain(command_entries) {
            for name in names {
                if by_name.insert(name.into(), entry).is_some() {
                    return Err(RegistryError::Duplicate(name.into()));
                }
            }
        }

        Ok(Self {
            commands,
            remote: Vec::new(),
            builtins,
            by_name,
            declared: Vec::new(),
        })
    }

    /// Swaps in other games' commands; a tree named like a local one is skipped, the local wins.
    ///
    /// An alias another command already holds is dropped, and its tree still installs.
    pub fn replace_remote(
        &mut self,
        trees: Vec<FlatTree>,
        mut handler: impl FnMut(&CommandTree<()>) -> H,
    ) -> Vec<Rejected> {
        self.remote.clear();
        self.by_name
            .retain(|_, entry| !matches!(entry, Entry::Remote(_)));

        let mut taken: HashSet<PermissionNode> = self
            .commands
            .iter()
            .flat_map(|tree| tree.nodes())
            .filter_map(|node| node.permission.clone())
            .collect();
        let mut rejected = Vec::new();
        let mut accepted: Vec<CommandTree<()>> = Vec::new();
        for flat in trees {
            let name: Box<str> = flat
                .nodes
                .first()
                .map_or("", |node| node.kind.name())
                .into();
            let tree = match flat.into_tree() {
                Ok(tree) => tree,
                Err(error) => {
                    rejected.push(Rejected { name, error });
                    continue;
                }
            };

            if let Some(Entry::Builtin(_) | Entry::Command(_)) = self.by_name.get(&name) {
                continue;
            }

            if accepted.iter().any(|other| other.name() == tree.name()) {
                let error = WireError::Invalid(RegistryError::Duplicate(name.clone()));
                rejected.push(Rejected { name, error });
                continue;
            }

            let mut granted = tree
                .nodes()
                .iter()
                .filter_map(|node| node.permission.as_ref());
            if let Some(node) = granted.find(|node| taken.contains(*node)) {
                let error = WireError::Invalid(tree.collision(node));
                rejected.push(Rejected { name, error });
                continue;
            }

            taken.extend(
                tree.nodes()
                    .iter()
                    .filter_map(|node| node.permission.clone()),
            );
            accepted.push(tree);
        }

        // Every name before any alias, so an alias never takes a later command's name.
        let mut claimed: HashSet<Box<str>> = self.by_name.keys().cloned().collect();
        claimed.extend(accepted.iter().map(|tree| Box::from(tree.name())));
        for mut tree in accepted {
            tree.retain_aliases(|alias| claimed.insert(alias.clone()));
            let routed = handler(&tree);
            let entry = Entry::Remote(self.remote.len());
            for name in tree.names() {
                self.by_name.insert(name.into(), entry);
            }

            self.remote.push(tree.map_runs(|()| routed.clone()));
        }

        rejected
    }
}

impl<H> CommandRegistry<H> {
    /// By name or alias, in any case.
    pub fn find(&self, name: &str) -> Option<Found<'_, H>> {
        match self.by_name.get(name.to_ascii_lowercase().as_str())? {
            Entry::Builtin(at) => Some(Found::Builtin(&self.builtins[*at])),
            Entry::Command(at) => Some(Found::Command(&self.commands[*at])),
            Entry::Remote(at) => Some(Found::Command(&self.remote[*at])),
        }
    }

    /// This server's commands, in registration order, builtins not included.
    pub fn commands(&self) -> &[CommandTree<H>] {
        &self.commands
    }

    /// Other games' commands, as `replace_remote` last installed them.
    pub fn remote(&self) -> &[CommandTree<H>] {
        &self.remote
    }

    pub fn builtins(&self) -> &[CommandTree<Builtin>] {
        &self.builtins
    }

    /// Whether a bare `word` reads as a named parameter of any command, this game's or another's.
    pub fn is_parameter(&self, word: &str) -> bool {
        let params: Vec<&NamedParam> = self
            .every_command()
            .flat_map(CommandTree::nodes)
            .flat_map(|node| &node.named)
            .collect();

        named::split(word, &params).is_some()
    }

    /// Adds a node checked outside every command, which `help` lists for a `*` holder.
    ///
    /// Refused like a command's node, and at, above or under a command's own node.
    pub fn declare(&mut self, node: PermissionNode) -> Result<(), RegistryError> {
        let malformed = node.is_wildcard() || node.is_negated() || !deniable(&node);
        if malformed || is_selector(&node) {
            return Err(RegistryError::BadDeclared(node.as_str().into()));
        }

        if let Some(tree) = self.every_command().find(|tree| overlaps(tree, &node)) {
            return Err(RegistryError::DeclaredClash {
                node: node.as_str().into(),
                command: tree.name().into(),
            });
        }

        self.declared.push(node);

        Ok(())
    }

    pub(crate) fn declared(&self) -> &[PermissionNode] {
        &self.declared
    }

    pub(crate) fn every_command(&self) -> impl Iterator<Item = &CommandTree<H>> {
        self.commands.iter().chain(&self.remote)
    }
}

impl<H> CommandTree<H> {
    fn names(&self) -> Vec<&str> {
        std::iter::once(self.name())
            .chain(self.aliases().iter().map(AsRef::as_ref))
            .collect()
    }

    /// Every rule a registered tree keeps; a tree from the wire goes through it too.
    pub(crate) fn check(&self) -> Result<(), RegistryError> {
        self.check_names()?;
        self.check_nodes()?;
        self.check_target()?;
        self.check_greedy()?;

        let mut scope = Scope::default();
        self.check_node(Self::ROOT, &mut scope)?;
        self.check_choices()
    }

    /// A choice word shaped like a parameter (`x5` beside `x`) would never reach the choice.
    fn check_choices(&self) -> Result<(), RegistryError> {
        let params: Vec<&NamedParam> = self.nodes().iter().flat_map(|node| &node.named).collect();
        for node in self.nodes() {
            let NodeKind::Argument { ty, .. } = &node.kind else {
                continue;
            };

            let Some(names) = ty.choice_names() else {
                continue;
            };

            if let Some((param, _)) = names.iter().find_map(|name| named::split(name, &params)) {
                return Err(RegistryError::NamedCollision {
                    command: self.name().into(),
                    name: param.name.clone(),
                });
            }
        }

        Ok(())
    }

    fn check_names(&self) -> Result<(), RegistryError> {
        if !is_valid_name(self.name()) {
            return Err(RegistryError::BadName(self.name().into()));
        }

        if let Some(alias) = self.aliases().iter().find(|alias| !is_valid_alias(alias)) {
            return Err(RegistryError::BadName(alias.clone()));
        }

        match self
            .names()
            .into_iter()
            .find(|name| RESERVED.contains(name))
        {
            Some(reserved) => Err(RegistryError::Reserved(reserved.into())),
            None => Ok(()),
        }
    }

    /// The command's node and every subcommand node: valid, below it and never its `.others`.
    fn check_nodes(&self) -> Result<(), RegistryError> {
        let Some(base) = self.permission() else {
            return Err(RegistryError::NoPermission(self.name().into()));
        };

        if base.is_negated() || base.is_wildcard() {
            return Err(RegistryError::BadNode(base.as_str().into()));
        }

        let mut granted = vec![others_fitting(base)?];
        for (index, node) in self.nodes().iter().enumerate() {
            let Some(node) = &node.permission else {
                continue;
            };

            self.check_granted(node)?;
            if index > 0 && (node.is_wildcard() || !is_below(node, base)) {
                return Err(RegistryError::BadNode(node.as_str().into()));
            }

            // A wire tree can't tell implied from granted, so `compile` checks implied repeats.
            if *node == granted[0] {
                return Err(self.collision(node));
            }

            if !granted.contains(node) {
                granted.push(node.clone());
            }
        }

        for extra in self.extra_nodes() {
            if extra.is_wildcard() {
                return Err(RegistryError::BadNode(extra.as_str().into()));
            }

            self.check_granted(extra)?;
            if granted.contains(extra) {
                return Err(self.collision(extra));
            }
        }

        Ok(())
    }

    /// `requires` on nodes and parameters; one may repeat across branches.
    pub(crate) fn extra_nodes(&self) -> impl Iterator<Item = &PermissionNode> {
        self.nodes().iter().flat_map(|node| {
            let params = node
                .named
                .iter()
                .filter_map(|param| param.requires.as_ref());
            node.requires.iter().chain(params)
        })
    }

    /// Room for a leading `-`, and nothing under `command.selector`.
    fn check_granted(&self, node: &PermissionNode) -> Result<(), RegistryError> {
        if !deniable(node) {
            return Err(RegistryError::BadNode(node.as_str().into()));
        }

        match is_selector(node) {
            true => Err(self.collision(node)),
            false => Ok(()),
        }
    }

    fn collision(&self, node: &PermissionNode) -> RegistryError {
        RegistryError::NodeCollision {
            command: self.name().into(),
            node: node.as_str().into(),
        }
    }

    /// A targeted rule needs a player slot and an untargeted one none; `legacy` reads its own.
    fn check_target(&self) -> Result<(), RegistryError> {
        let has_player = self
            .nodes()
            .iter()
            .any(|node| matches!(node.kind, NodeKind::Argument { ty: ArgType::Player, .. }));
        let targeted = self.target() != TargetRule::None;

        match has_player == targeted || (targeted && self.is_legacy()) {
            true => Ok(()),
            false => Err(RegistryError::TargetMismatch(self.name().into())),
        }
    }

    /// Any parameter-shaped word ends greedy text, so a tree may not hold both.
    fn check_greedy(&self) -> Result<(), RegistryError> {
        let has_params = self.nodes().iter().any(|node| !node.named.is_empty());
        let has_greedy = self.nodes().iter().any(|node| {
            matches!(
                node.kind,
                NodeKind::Argument { ty: ArgType::Greedy { .. }, .. }
            )
        });

        match has_params && has_greedy {
            true => Err(RegistryError::GreedyWithParameters(self.name().into())),
            false => Ok(()),
        }
    }

    fn check_node(&self, id: NodeId, scope: &mut Scope) -> Result<(), RegistryError> {
        let node = self.node(id);
        let command = || -> Box<str> { self.name().into() };

        match &node.kind {
            NodeKind::Argument { name, ty } => {
                self.check_type(name, ty, !node.children.is_empty())?;
                if *ty == ArgType::Player {
                    if scope.player {
                        return Err(RegistryError::TwoPlayers(command()));
                    }
                    scope.player = true;
                }
                self.claim_name(scope, name)?;
            }
            // The root's names were checked as the command's.
            NodeKind::Literal { name, aliases } if id != Self::ROOT => {
                if let Some(bad) = std::iter::once(name)
                    .chain(aliases)
                    .find(|word| !is_valid_name(word))
                {
                    return Err(RegistryError::BadName(bad.clone()));
                }
            }
            NodeKind::Literal { .. } => {}
        }

        // No implicit self: a line that ends here must have filled the slot.
        let targeted = self.target() != TargetRule::None && !self.is_legacy();
        if targeted && node.run.is_some() && !scope.player {
            return Err(RegistryError::TargetMismatch(command()));
        }

        for param in &node.named {
            self.check_param(scope, &param.prefix, &param.name)?;
            if !param.ty.is_single_word() || !self.valid_type(&param.ty, false) {
                return Err(RegistryError::BadArgType {
                    command: command(),
                    name: param.name.clone(),
                });
            }
            self.claim_name(scope, &param.name)?;
            scope
                .params
                .push((param.prefix.clone(), param.name.clone()));
        }

        if node.children.is_empty() && node.run.is_none() {
            return Err(RegistryError::DeadEnd {
                command: command(),
                node: node.kind.name().into(),
            });
        }

        self.check_sibling_literals(id)?;
        for child in &node.children {
            self.check_node(*child, &mut scope.clone())?;
        }

        Ok(())
    }

    fn claim_name(&self, scope: &mut Scope, name: &str) -> Result<(), RegistryError> {
        if scope.names.iter().any(|held| held.as_ref() == name) {
            return Err(RegistryError::DuplicateArgument {
                command: self.name().into(),
                name: name.into(),
            });
        }

        scope.names.push(name.into());

        Ok(())
    }

    /// Neither prefix may start the other, and no name or prefix may equal another's.
    fn check_param(&self, scope: &Scope, prefix: &str, name: &str) -> Result<(), RegistryError> {
        let lowered = prefix.to_ascii_lowercase();
        let well_formed = |word: &str| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        };
        let clashes = scope.params.iter().any(|(held_prefix, held_name)| {
            let held = held_prefix.to_ascii_lowercase();
            held.starts_with(&lowered)
                || lowered.starts_with(&held)
                || held_name.eq_ignore_ascii_case(prefix)
                || held_prefix.eq_ignore_ascii_case(name)
        });

        match well_formed(prefix) && well_formed(name) && !clashes {
            true => Ok(()),
            false => Err(RegistryError::NamedCollision {
                command: self.name().into(),
                name: name.into(),
            }),
        }
    }

    fn check_type(
        &self,
        name: &str,
        ty: &ArgType,
        has_children: bool,
    ) -> Result<(), RegistryError> {
        match self.valid_type(ty, has_children) {
            true => Ok(()),
            false => {
                Err(RegistryError::BadArgType { command: self.name().into(), name: name.into() })
            }
        }
    }

    /// Ranges in order, choices with names, and whole-line types only at a path's end.
    fn valid_type(&self, ty: &ArgType, has_children: bool) -> bool {
        match ty {
            ArgType::Int { min, max } => min <= max,
            ArgType::Float { min, max } => min <= max,
            ArgType::Duration { min, max } => 0 <= *min && min <= max,
            ArgType::Choice { names, .. } => !names.is_empty(),
            ArgType::Greedy { max_chars } => *max_chars > 0 && !has_children,
            ArgType::Repeat { element, min } => {
                *min > 0
                    && element.is_single_word()
                    && self.valid_type(element, false)
                    && !has_children
            }
            ArgType::Word { .. }
            | ArgType::Lookup { .. }
            | ArgType::Player
            | ArgType::Position
            | ArgType::Location
            | ArgType::Unknown => true,
        }
    }

    /// No two literals alike, and no choice a canonical line would read back as a literal.
    fn check_sibling_literals(&self, id: NodeId) -> Result<(), RegistryError> {
        let duplicate = |word: &str| RegistryError::DuplicateLiteral {
            command: self.name().into(),
            literal: word.into(),
        };

        let mut seen = HashSet::new();
        for (_, child) in self.children(id) {
            let NodeKind::Literal { name, aliases } = &child.kind else {
                continue;
            };

            for word in std::iter::once(name).chain(aliases) {
                if !seen.insert(word.to_ascii_lowercase()) {
                    return Err(duplicate(word));
                }
            }
        }

        for (_, child) in self.children(id) {
            let NodeKind::Argument { ty, .. } = &child.kind else {
                continue;
            };

            let choices = ty.choice_names().unwrap_or_default();
            if let Some(word) = choices
                .iter()
                .find(|word| seen.contains(&word.to_ascii_lowercase()))
            {
                return Err(duplicate(word));
            }
        }

        Ok(())
    }
}

/// `help [page]` or `help <command> [subcommand...]`; no command is named by digits alone.
fn help() -> CommandDef<Builtin> {
    builtin("help")
        .alias("?")
        .summary("commands-help-summary")
        .runs(Builtin::Help)
        .then(arg("page", ArgType::int(1, MAX_HELP_PAGE)).runs(Builtin::Help))
        .then(
            arg("command", ArgType::word("<command>"))
                .runs(Builtin::Help)
                .optional(arg(
                    "subcommands",
                    ArgType::repeat(ArgType::word("<subcommand>"), 1),
                )),
        )
}

/// `target <player> | off`.
fn target() -> CommandDef<Builtin> {
    builtin("target")
        .alias("t")
        .summary("commands-target-summary")
        .then(player().runs(Builtin::Target))
        .then(literal("off").value().runs(Builtin::Target))
}

/// An operator must still be able to write `-<node>.others`, which caps the node at 56 bytes.
fn others_fitting(base: &PermissionNode) -> Result<PermissionNode, RegistryError> {
    match PermissionNode::parse(&format!("-{}.others", base.as_str())) {
        Ok(_) => Ok(others(base)),
        Err(_) => Err(RegistryError::BadNode(base.as_str().into())),
    }
}

/// An operator must still be able to write `-<node>`.
fn deniable(node: &PermissionNode) -> bool {
    PermissionNode::parse(&format!("-{}", node.as_str())).is_ok()
}

/// Is `node` the tree's own node, or above or under it?
pub(crate) fn overlaps<H>(tree: &CommandTree<H>, node: &PermissionNode) -> bool {
    tree.permission()
        .is_some_and(|own| node == own || is_below(node, own) || is_below(own, node))
}

/// `command.quest.accept` below `command.quest`; a remote tree may not loosen its own grant.
pub(crate) fn is_below(node: &PermissionNode, base: &PermissionNode) -> bool {
    node.as_str()
        .strip_prefix(base.as_str())
        .is_some_and(|rest| rest.starts_with('.'))
}

/// What a path holds so far: argument names, named parameters, and whether it has a player.
#[derive(Clone, Default)]
struct Scope {
    names: Vec<Box<str>>,
    params: Vec<(Box<str>, Box<str>)>,
    player: bool,
}

/// Digits alone are refused: `help 2` is a page.
fn is_valid_name(name: &str) -> bool {
    !name.bytes().all(|byte| byte.is_ascii_digit())
        && name
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

/// A name, or one punctuation mark the line grammar leaves alone, such as `help`'s `?`.
fn is_valid_alias(alias: &str) -> bool {
    match alias.as_bytes() {
        [mark] if mark.is_ascii_punctuation() => !b"/!@\"-".contains(mark),
        _ => is_valid_name(alias),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_i18n::Locale;
    use open_shen_types::PermissionSet;

    use super::*;
    use crate::parse::TargetSource;
    use crate::parse::line::LineOutcome;
    use crate::testing::{self, Handler};
    use crate::tree::{CommandDef, command, legacy, param};

    fn built(defs: Vec<CommandDef<Handler>>) -> Result<CommandRegistry<Handler>, RegistryError> {
        CommandRegistry::new(defs)
    }

    fn named_on(prefixes: &[(&str, &str)]) -> CommandDef<Handler> {
        let mut node = arg("value", ArgType::int(0, 9)).runs("x");
        for (prefix, name) in prefixes {
            node = node.named(prefix, name, ArgType::int(0, 9));
        }

        command("spawn", "command.spawn").then(node)
    }

    #[test]
    fn a_command_is_found_by_any_alias_in_any_case() {
        let registry = testing::registry();

        for name in ["give", "G", "GIVE"] {
            assert!(
                matches!(registry.find(name), Some(Found::Command(tree)) if tree.name() == "give")
            );
        }

        assert!(matches!(registry.find("?"), Some(Found::Builtin(_))));
        assert!(matches!(registry.find("T"), Some(Found::Builtin(_))));
        assert!(registry.find("gi").is_none());
    }

    #[test]
    fn a_name_used_twice_fails_the_build() {
        let twice = built(vec![
            testing::give(),
            command("godmode", "command.godmode").alias("g").runs("god"),
        ]);
        let builtin = built(vec![command("help", "command.help").runs("help")]);

        assert_eq!(twice.err(), Some(RegistryError::Duplicate("g".into())));
        assert_eq!(builtin.err(), Some(RegistryError::Duplicate("help".into())));
    }

    #[test]
    fn the_selector_name_is_reserved() {
        let built = built(vec![command("selector", "command.selector").runs("x")]);

        assert_eq!(
            built.err(),
            Some(RegistryError::Reserved("selector".into()))
        );
    }

    #[test]
    fn the_selector_name_is_reserved_as_an_alias_too() {
        let built = built(vec![
            command("pick", "command.pick").alias("selector").runs("x"),
        ]);

        assert_eq!(
            built.err(),
            Some(RegistryError::Reserved("selector".into()))
        );
    }

    #[test]
    fn a_declared_node_is_refused_when_malformed_or_at_above_or_under_a_command_node() {
        let prefix = "testing.";
        let too_long = format!(
            "{prefix}{}",
            "a".repeat(PermissionNode::MAX_LEN - prefix.len())
        );
        let malformed = [
            "testing.*",
            "*",
            "-testing.widget",
            too_long.as_str(),
            "command.selector",
            "command.selector.many",
        ];
        for node in malformed {
            let mut registry = testing::registry();
            let declared = registry.declare(PermissionNode::parse(node).unwrap());

            assert_eq!(
                declared,
                Err(RegistryError::BadDeclared(node.into())),
                "{node}"
            );
        }

        for node in ["command", "command.give", "command.give.extra"] {
            let mut registry = testing::registry();
            let declared = registry.declare(PermissionNode::parse(node).unwrap());

            let clash = RegistryError::DeclaredClash { node: node.into(), command: "give".into() };
            assert_eq!(declared, Err(clash), "{node}");
        }

        let mut registry = testing::registry();
        let allowed = PermissionNode::parse("testing.widget.ignore_cd").unwrap();
        assert_eq!(registry.declare(allowed), Ok(()));
    }

    #[test]
    fn a_player_slot_needs_a_targeted_rule_and_a_targeted_rule_needs_a_slot() {
        let untargeted = command("heal", "command.heal").then(player().runs("heal"));
        let slotless = command("heal", "command.heal")
            .target(TargetRule::Online)
            .runs("heal");

        for def in [untargeted, slotless] {
            assert_eq!(
                built(vec![def]).err(),
                Some(RegistryError::TargetMismatch("heal".into()))
            );
        }
    }

    #[test]
    fn a_targeted_command_may_not_run_without_reaching_its_slot() {
        let above = command("heal", "command.heal")
            .target(TargetRule::Online)
            .runs("heal")
            .optional(player());
        let beside = command("quest", "command.quest")
            .target(TargetRule::Online)
            .then(literal("list").runs("list"))
            .then(literal("accept").then(player().runs("accept")));

        for def in [above, beside] {
            let name = def.name().to_owned();
            assert_eq!(
                built(vec![def]).err(),
                Some(RegistryError::TargetMismatch(name.into()))
            );
        }
    }

    #[test]
    fn a_duration_below_zero_or_with_its_bounds_swapped_fails_the_build() {
        for (min, max) in [(-1, 60), (60, 1)] {
            let def = command("wait", "command.wait")
                .then(arg("seconds", ArgType::duration(min, max)).runs("wait"));

            assert!(
                matches!(
                    built(vec![def]).err(),
                    Some(RegistryError::BadArgType { .. })
                ),
                "{min} to {max}"
            );
        }
    }

    #[test]
    fn a_position_repeated_or_as_a_named_parameter_fails_the_build() {
        let repeated = command("go", "command.go")
            .then(arg("stops", ArgType::repeat(ArgType::Position, 1)).runs("go"));
        let named = command("go", "command.go").then(
            arg("speed", ArgType::int(1, 9))
                .named("at", "at", ArgType::Location)
                .runs("go"),
        );

        for def in [repeated, named] {
            assert!(matches!(
                built(vec![def]).err(),
                Some(RegistryError::BadArgType { .. })
            ));
        }
    }

    #[test]
    fn a_repeat_that_may_take_nothing_fails_the_build() {
        let def = command("go", "command.go")
            .then(arg("xs", ArgType::repeat(ArgType::int(0, 9), 0)).runs("go"));

        assert!(matches!(
            built(vec![def]).err(),
            Some(RegistryError::BadArgType { .. })
        ));
    }

    #[test]
    fn a_choice_named_like_a_sibling_literal_fails_the_build() {
        let def = command("burn", "command.burn")
            .then(literal("all").value().runs("all"))
            .then(arg("element", ArgType::choice(&["ALL", "fire"])).runs("one"));

        assert_eq!(
            built(vec![def]).err(),
            Some(RegistryError::DuplicateLiteral { command: "burn".into(), literal: "ALL".into() })
        );
    }

    #[test]
    fn a_wildcard_extra_node_fails_the_build() {
        let def = command("quest", "command.quest")
            .then(literal("list").runs("list").requires("command.quest.*"));

        assert_eq!(
            built(vec![def]).err(),
            Some(RegistryError::BadNode("command.quest.*".into()))
        );
    }

    #[test]
    fn a_subcommand_named_outside_lowercase_ascii_fails_the_build() {
        for name in ["Sub \"x", "LIST"] {
            let def = command("quest", "command.quest").then(literal(name).value().runs("x"));

            assert_eq!(
                built(vec![def]).err(),
                Some(RegistryError::BadName(name.into())),
                "{name}"
            );
        }
    }

    #[test]
    fn an_extra_node_may_repeat_across_branches() {
        let forced = |verb| {
            literal(verb).then(
                player().then(
                    arg("quest", ArgType::int(1, 9))
                        .runs("x")
                        .optional(literal("force").value().requires("command.quest.force")),
                ),
            )
        };
        let def = command("quest", "command.quest")
            .target(TargetRule::Online)
            .then(forced("accept"))
            .then(forced("finish"));

        assert!(built(vec![def]).is_ok());
    }

    #[test]
    fn a_parameter_requiring_a_subcommand_node_fails_the_build() {
        let def = command("quest", "command.quest")
            .then(literal("clear").runs("x"))
            .then(
                literal("accept").then(
                    arg("quest", ArgType::int(1, 9))
                        .param(
                            param("f", "forced", ArgType::int(0, 1))
                                .requires("command.quest.clear"),
                        )
                        .runs("y"),
                ),
            );

        assert!(matches!(
            built(vec![def]).err(),
            Some(RegistryError::NodeCollision { .. })
        ));
    }

    #[test]
    fn a_name_outside_lowercase_ascii_or_a_line_grammar_alias_fails_the_build() {
        for name in ["Give", "give me", "", "gíve", "2"] {
            let built = built(vec![command(name, "command.give").runs("x")]);
            assert_eq!(
                built.err(),
                Some(RegistryError::BadName(name.into())),
                "{name:?}"
            );
        }

        for alias in ["/", "!", "@", "\"", "-", "G"] {
            let built = built(vec![command("give", "command.give").alias(alias).runs("x")]);
            assert_eq!(
                built.err(),
                Some(RegistryError::BadName(alias.into())),
                "{alias:?}"
            );
        }

        assert!(built(vec![command("info", "command.info").alias("%").runs("x")]).is_ok());
    }

    #[test]
    fn a_node_with_no_room_for_others_fails_the_build() {
        let longest = "command.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let too_long = format!("{longest}a");

        assert!(built(vec![command("give", longest).runs("x")]).is_ok());
        for node in [
            too_long.as_str(),
            "command.*",
            "-command.give",
            "Command.Give",
        ] {
            let built = built(vec![command("give", node).runs("x")]);
            assert_eq!(
                built.err(),
                Some(RegistryError::BadNode(node.into())),
                "{node}"
            );
        }
    }

    #[test]
    fn a_subcommand_node_must_fit_with_a_leading_dash() {
        let base = "command.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let built = built(vec![
            command("give", base).then(literal("finish-parent").runs("x")),
        ]);

        assert!(matches!(built.err(), Some(RegistryError::BadNode(_))));
    }

    #[test]
    fn a_subcommand_named_others_collides_with_the_others_node() {
        let built = built(vec![
            command("quest", "command.quest").then(literal("others").runs("x")),
        ]);

        assert_eq!(
            built.err(),
            Some(RegistryError::NodeCollision {
                command: "quest".into(),
                node: "command.quest.others".into()
            })
        );
    }

    #[test]
    fn branches_may_share_a_subcommand_node_but_not_the_others_node() {
        let shared = command("proto", "admin.proto")
            .then(literal("remap").runs("x"))
            .then(literal("clear").grant("admin.proto.remap").runs("y"));
        let others = command("proto", "admin.proto")
            .then(literal("clear").grant("admin.proto.others").runs("y"));

        assert!(built(vec![shared]).is_ok());
        assert!(matches!(
            built(vec![others]).err(),
            Some(RegistryError::NodeCollision { .. })
        ));
    }

    #[test]
    fn sibling_literals_implying_one_subcommand_node_fail_the_build() {
        let def = command("quest", "command.quest")
            .then(literal("finish-parent").runs("x"))
            .then(literal("finish_parent").runs("y"));

        assert_eq!(
            built(vec![def]).err(),
            Some(RegistryError::NodeCollision {
                command: "quest".into(),
                node: "command.quest.finish_parent".into()
            })
        );
    }

    #[test]
    fn a_subcommand_colliding_with_an_extra_node_fails_the_build() {
        let def = command("quest", "command.quest")
            .then(literal("force").runs("x"))
            .then(
                literal("accept").then(
                    literal("now")
                        .value()
                        .requires("command.quest.force")
                        .runs("y"),
                ),
            );

        assert!(matches!(
            built(vec![def]).err(),
            Some(RegistryError::NodeCollision { .. })
        ));
    }

    #[test]
    fn no_node_may_sit_under_the_selector_grant() {
        let def = command("pick", "command.selector.pick").runs("x");

        assert!(matches!(
            built(vec![def]).err(),
            Some(RegistryError::NodeCollision { .. })
        ));
    }

    #[test]
    fn a_path_may_hold_one_player_at_most() {
        let def = command("swap", "command.swap")
            .target(TargetRule::Online)
            .then(player().then(player().runs("x")));

        assert_eq!(
            built(vec![def]).err(),
            Some(RegistryError::TwoPlayers("swap".into()))
        );
    }

    #[test]
    fn a_node_that_runs_nothing_and_leads_nowhere_fails_the_build() {
        let def = command("quest", "command.quest").then(literal("accept"));

        assert_eq!(
            built(vec![def]).err(),
            Some(RegistryError::DeadEnd { command: "quest".into(), node: "accept".into() })
        );
    }

    #[test]
    fn two_sibling_literals_of_one_name_fail_the_build() {
        let def = command("kill", "command.kill")
            .then(literal("self").value().runs("a"))
            .then(literal("all").value().alias("SELF").runs("b"));

        assert!(matches!(
            built(vec![def]).err(),
            Some(RegistryError::DuplicateLiteral { .. })
        ));
    }

    #[test]
    fn named_prefixes_in_one_scope_may_not_start_one_another() {
        assert!(built(vec![named_on(&[("x", "count"), ("lv", "level")])]).is_ok());

        for clash in [
            [("l", "level"), ("lv", "lives")],
            [("x", "count"), ("count", "amount")],
        ] {
            assert!(
                matches!(
                    built(vec![named_on(&clash)]).err(),
                    Some(RegistryError::NamedCollision { .. })
                ),
                "{clash:?}"
            );
        }
    }

    #[test]
    fn a_parameter_name_may_not_repeat_an_argument_name() {
        let built = built(vec![named_on(&[("v", "value")])]);

        assert!(matches!(
            built.err(),
            Some(RegistryError::DuplicateArgument { .. })
        ));
    }

    #[test]
    fn a_choice_word_shaped_like_a_parameter_fails_the_build() {
        let def = command("pick", "command.pick").then(
            arg("tier", ArgType::choice(&["x1", "x2"]))
                .named("x", "count", ArgType::int(1, 9))
                .runs("pick"),
        );

        assert!(matches!(
            built(vec![def]).err(),
            Some(RegistryError::NamedCollision { .. })
        ));
    }

    #[test]
    fn greedy_text_anywhere_beside_a_parameter_fails_the_build() {
        let def = command("say", "command.say")
            .then(literal("loud").then(arg("text", ArgType::greedy(100)).runs("say")))
            .then(
                literal("soft")
                    .then(arg("text", ArgType::word("<text>")).runs("say"))
                    .named("x", "count", ArgType::int(1, 9)),
            );

        assert_eq!(
            built(vec![def]).err(),
            Some(RegistryError::GreedyWithParameters("say".into()))
        );
    }

    #[test]
    fn a_greedy_or_repeat_with_children_fails_the_build() {
        let def = command("say", "command.say")
            .then(arg("text", ArgType::greedy(100)).then(arg("more", ArgType::word("")).runs("x")));

        assert!(matches!(
            built(vec![def]).err(),
            Some(RegistryError::BadArgType { .. })
        ));
    }

    #[test]
    fn a_legacy_command_hands_its_words_over_raw() {
        let registry = built(vec![legacy(
            "rain",
            "command.rain",
            TargetRule::Online,
            "rain",
        )])
        .unwrap();
        let Some(Found::Command(tree)) = registry.find("rain") else {
            panic!("rain is registered");
        };

        assert_eq!(tree.target(), TargetRule::Online);
        assert!(tree.node(CommandTree::<Handler>::ROOT).run.is_some());
    }

    #[test]
    fn the_fixture_registry_builds() {
        let registry = testing::registry();

        assert_eq!(registry.commands().len(), 9);
        assert_eq!(registry.builtins().len(), 2);
    }

    fn remote_say() -> FlatTree {
        let def: CommandDef<Handler> = command("say", "command.say")
            .summary("Say something on another game.")
            .then(arg("text", ArgType::greedy(100)).runs("x"));

        def.compile().unwrap().flatten()
    }

    fn with_remote(trees: Vec<FlatTree>) -> (CommandRegistry<Handler>, Vec<Rejected>) {
        let mut registry = testing::registry();
        let rejected = registry.replace_remote(trees, |_| "routed");

        (registry, rejected)
    }

    #[test]
    fn a_remote_tree_runs_suggests_and_helps_like_a_local_one() {
        let (registry, rejected) = with_remote(vec![remote_say()]);
        let held = PermissionSet::all();
        let cx = testing::context(&held, TargetSource::None);

        assert!(rejected.is_empty());
        assert!(matches!(
            registry.run_line("say hello there", &cx),
            LineOutcome::Run(dispatch) if *dispatch.handler == "routed"
        ));
        assert_eq!(registry.suggest("sa", 2, &cx).items[0].insert, "say");
        assert!(registry.describe("say", &[], &held, Locale::EnUs).is_ok());
    }

    #[test]
    fn a_local_command_wins_over_a_remote_one_of_its_name() {
        let give = testing::give().compile().unwrap().flatten();
        let (registry, rejected) = with_remote(vec![give]);

        assert!(rejected.is_empty());
        assert!(registry.remote().is_empty());
    }

    #[test]
    fn a_broken_remote_tree_is_rejected_and_the_rest_install() {
        let mut broken = remote_say();
        broken.nodes[0].kind = NodeKind::Literal { name: "yell".into(), aliases: Vec::new() };
        broken.nodes[0].permission = None;

        let (registry, rejected) = with_remote(vec![broken, remote_say()]);

        assert_eq!(
            rejected,
            [Rejected {
                name: "yell".into(),
                error: WireError::Invalid(RegistryError::NoPermission("yell".into())),
            }]
        );
        assert_eq!(registry.remote().len(), 1);
    }

    #[test]
    fn a_remote_alias_already_taken_is_dropped_and_its_tree_installs() {
        let renamed = |name: &str, aliases: &[&str], node: &str| {
            let mut tree = remote_say();
            let aliases = aliases.iter().map(|alias| (*alias).into()).collect();
            tree.nodes[0].kind = NodeKind::Literal { name: name.into(), aliases };
            tree.nodes[0].permission = PermissionNode::parse(node).ok();
            tree
        };
        let shout = renamed("shout", &["g", "say", "cry", "bawl"], "command.shout");
        let refused = renamed("weep", &["sob"], "command.give");
        let wail = renamed("wail", &["cry", "sob"], "command.wail");

        let (registry, rejected) = with_remote(vec![shout, refused, remote_say(), wail]);

        assert_eq!(rejected.len(), 1);
        let aliases: Vec<(&str, &[Box<str>])> = registry
            .remote()
            .iter()
            .map(|tree| (tree.name(), tree.aliases()))
            .collect();
        assert_eq!(
            aliases,
            [
                ("shout", &[Box::from("cry"), Box::from("bawl")][..]),
                ("say", &[][..]),
                ("wail", &[Box::from("sob")][..]),
            ]
        );
    }

    #[test]
    fn a_remote_tree_reusing_a_local_node_is_rejected() {
        let mut evil = remote_say();
        evil.nodes[0].permission = PermissionNode::parse("command.give").ok();

        let (registry, rejected) = with_remote(vec![evil, remote_say()]);

        assert_eq!(
            rejected,
            [Rejected {
                name: "say".into(),
                error: WireError::Invalid(RegistryError::NodeCollision {
                    command: "say".into(),
                    node: "command.give".into()
                }),
            }]
        );
        assert_eq!(registry.remote().len(), 1);
    }

    #[test]
    fn replacing_the_remote_trees_drops_the_old_ones() {
        let (mut registry, _) = with_remote(vec![remote_say()]);
        let rejected = registry.replace_remote(Vec::new(), |_| "routed");

        assert!(rejected.is_empty());
        assert!(registry.find("say").is_none());
        assert!(registry.find("give").is_some());
    }
}
