//! `CommandRegistry`: every command by name and alias, each tree checked once when built.

use std::collections::HashMap;

use open_shen_types::PermissionNode;

use crate::arg::ArgType;
use crate::grant::{is_selector, others};
use crate::named;
use crate::tree::{
    CommandDef, CommandTree, NamedParam, NodeId, NodeKind, arg, builtin, literal, player,
};

/// Commands every registry answers itself, before any handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Help,
    Target,
}

/// Names no command may take: `command.selector.many` must never be a command's node.
const RESERVED: &[&str] = &["selector"];

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RegistryError {
    #[error("command name {0} is used twice")]
    Duplicate(Box<str>),
    #[error("command name {0} is not lowercase ascii")]
    BadName(Box<str>),
    #[error("command name {0} is reserved")]
    Reserved(Box<str>),
    #[error("permission node {0} does not parse, or has no room for a leading - or .others")]
    BadNode(Box<str>),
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
    #[error("command {command} has the argument or parameter {name} twice on one path")]
    DuplicateArgument { command: Box<str>, name: Box<str> },
    #[error("command {command} has the parameter {name} clashing with another in its scope")]
    NamedCollision { command: Box<str>, name: Box<str> },
    #[error("command {command} has the argument {name} with a type it cannot hold there")]
    BadArgType { command: Box<str>, name: Box<str> },
}

pub struct CommandRegistry<H> {
    commands: Vec<CommandTree<H>>,
    builtins: Vec<CommandTree<Builtin>>,
    by_name: HashMap<Box<str>, Entry>,
}

#[derive(Clone, Copy)]
enum Entry {
    Builtin(usize),
    Command(usize),
}

/// A command the registry found by name or alias.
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
                if RESERVED.contains(&def.name()) {
                    return Err(RegistryError::Reserved(def.name().into()));
                }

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

        Ok(Self { commands, builtins, by_name })
    }
}

impl<H> CommandRegistry<H> {
    /// By name or alias, in any case.
    pub fn find(&self, name: &str) -> Option<Found<'_, H>> {
        match self.by_name.get(name.to_ascii_lowercase().as_str())? {
            Entry::Builtin(at) => Some(Found::Builtin(&self.builtins[*at])),
            Entry::Command(at) => Some(Found::Command(&self.commands[*at])),
        }
    }

    /// The registered commands, in registration order, builtins not included.
    pub fn commands(&self) -> &[CommandTree<H>] {
        &self.commands
    }

    pub fn builtins(&self) -> &[CommandTree<Builtin>] {
        &self.builtins
    }
}

impl<H> CommandTree<H> {
    fn names(&self) -> Vec<&str> {
        std::iter::once(self.name())
            .chain(self.aliases().iter().map(AsRef::as_ref))
            .collect()
    }

    fn check(&self) -> Result<(), RegistryError> {
        self.check_names()?;
        self.check_nodes()?;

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

            let names = match ty {
                ArgType::Choice { names, .. } => names,
                ArgType::Repeat { element, .. } => match element.as_ref() {
                    ArgType::Choice { names, .. } => names,
                    _ => continue,
                },
                _ => continue,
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

        match self.aliases().iter().find(|alias| !is_valid_alias(alias)) {
            Some(alias) => Err(RegistryError::BadName(alias.clone())),
            None => Ok(()),
        }
    }

    /// The command's node, its `.others`, every subcommand and extra node: valid and distinct.
    fn check_nodes(&self) -> Result<(), RegistryError> {
        let base = self.permission().expect("a registered command has a node");
        if base.is_negated() || base.is_wildcard() {
            return Err(RegistryError::BadNode(base.as_str().into()));
        }

        let mut seen = vec![others_fitting(base)?];
        let nodes = self.nodes().iter();
        let granted = nodes.flat_map(|node| node.permission.iter().chain(&node.requires));
        for node in granted {
            if PermissionNode::parse(&format!("-{}", node.as_str())).is_err() {
                return Err(RegistryError::BadNode(node.as_str().into()));
            }

            if seen.contains(node) || is_selector(node) {
                return Err(RegistryError::NodeCollision {
                    command: self.name().into(),
                    node: node.as_str().into(),
                });
            }

            seen.push(node.clone());
        }

        Ok(())
    }

    fn check_node(&self, id: NodeId, scope: &mut Scope) -> Result<(), RegistryError> {
        let node = self.node(id);
        let command = || -> Box<str> { self.name().into() };

        if let NodeKind::Argument { name, ty } = &node.kind {
            self.check_type(name, ty, !node.children.is_empty())?;
            if *ty == ArgType::Player {
                if scope.player {
                    return Err(RegistryError::TwoPlayers(command()));
                }
                scope.player = true;
            }
            self.claim_name(scope, name)?;
        }

        for param in &node.named {
            self.check_param(scope, &param.prefix, &param.name)?;
            if !is_single_word(&param.ty) {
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

        let greedy = matches!(
            &node.kind,
            NodeKind::Argument { ty: ArgType::Greedy { .. }, .. }
        );
        if let Some((_, name)) = scope.params.first().filter(|_| greedy) {
            return Err(RegistryError::NamedCollision { command: command(), name: name.clone() });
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
        let valid = match ty {
            ArgType::Int { min, max } => min <= max,
            ArgType::Float { min, max } => min <= max,
            ArgType::Choice { names, .. } => !names.is_empty(),
            ArgType::Greedy { max_chars } => *max_chars > 0 && !has_children,
            ArgType::Repeat { element, .. } => is_single_word(element) && !has_children,
            ArgType::Word { .. } | ArgType::Lookup { .. } | ArgType::Player => true,
        };

        match valid {
            true => Ok(()),
            false => {
                Err(RegistryError::BadArgType { command: self.name().into(), name: name.into() })
            }
        }
    }

    fn check_sibling_literals(&self, id: NodeId) -> Result<(), RegistryError> {
        let mut seen: Vec<String> = Vec::new();
        for (_, child) in self.children(id) {
            let NodeKind::Literal { name, aliases } = &child.kind else {
                continue;
            };

            for word in std::iter::once(name).chain(aliases) {
                let lowered = word.to_ascii_lowercase();
                if seen.contains(&lowered) {
                    return Err(RegistryError::DuplicateLiteral {
                        command: self.name().into(),
                        literal: word.clone(),
                    });
                }
                seen.push(lowered);
            }
        }

        Ok(())
    }
}

/// `help [command] [subcommand...]`.
fn help() -> CommandDef<Builtin> {
    builtin("help")
        .alias("?")
        .summary("List the commands you may run, or describe one.")
        .runs(Builtin::Help)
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
        .summary("Remember a target for the commands that follow, or forget it.")
        .then(literal("off").value().runs(Builtin::Target))
        .then(player().runs(Builtin::Target))
}

/// An operator must still be able to write `-<node>.others`, which caps the node at 56 bytes.
fn others_fitting(base: &PermissionNode) -> Result<PermissionNode, RegistryError> {
    match PermissionNode::parse(&format!("-{}.others", base.as_str())) {
        Ok(_) => Ok(others(base)),
        Err(_) => Err(RegistryError::BadNode(base.as_str().into())),
    }
}

/// What a path holds so far: argument names, named parameters, and whether it has a player.
#[derive(Clone, Default)]
struct Scope {
    names: Vec<Box<str>>,
    params: Vec<(Box<str>, Box<str>)>,
    player: bool,
}

/// A type that reads exactly one word, as a repeated element or a parameter's value must.
fn is_single_word(ty: &ArgType) -> bool {
    !matches!(
        ty,
        ArgType::Player | ArgType::Greedy { .. } | ArgType::Repeat { .. }
    )
}

fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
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
    use super::*;
    use crate::testing::{self, Handler};
    use crate::tree::{CommandDef, TargetRule, command, legacy};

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
    fn a_name_outside_lowercase_ascii_or_a_line_grammar_alias_fails_the_build() {
        for name in ["Give", "give me", "", "gíve"] {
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
        let def = command("swap", "command.swap").then(player().then(player().runs("x")));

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
    fn a_parameter_in_a_greedy_scope_fails_the_build() {
        let def = command("say", "command.say").then(
            arg("text", ArgType::greedy(100))
                .named("x", "count", ArgType::int(1, 9))
                .runs("say"),
        );

        assert!(matches!(
            built(vec![def]).err(),
            Some(RegistryError::NamedCollision { .. })
        ));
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
}
