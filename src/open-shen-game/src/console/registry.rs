use std::collections::HashMap;

use open_shen_types::PermissionNode;

use super::{CommandSpec, CustomExec, SpecKind, TargetRule};

pub struct CommandRegistry {
    specs: Vec<CommandSpec>,
    by_name: HashMap<&'static str, usize>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CommandError {
    #[error("command name {0} is used twice")]
    Duplicate(&'static str),
    #[error("command name {0} is not lowercase ascii")]
    BadName(&'static str),
    #[error("permission node {0} does not parse")]
    BadNode(&'static str),
    #[error("custom command {0} needs a target")]
    CustomNeedsTarget(&'static str),
    #[error("command {0} needs a permission node")]
    MissingNode(&'static str),
    #[error("local or account command {0} runs without a target")]
    NoTargetAllowed(&'static str),
}

impl CommandRegistry {
    pub fn new(specs: Vec<CommandSpec>) -> Result<Self, CommandError> {
        let mut by_name = HashMap::new();
        for (index, spec) in specs.iter().enumerate() {
            check(spec)?;
            for name in std::iter::once(spec.name).chain(spec.aliases.iter().copied()) {
                if by_name.insert(name, index).is_some() {
                    return Err(CommandError::Duplicate(name));
                }
            }
        }
        Ok(Self { specs, by_name })
    }

    pub fn specs(&self) -> &[CommandSpec] {
        &self.specs
    }

    /// By name or alias, in any case.
    pub fn get(&self, name: &str) -> Option<&CommandSpec> {
        let index = self.by_name.get(name.to_ascii_lowercase().as_str())?;
        Some(&self.specs[*index])
    }

    /// By name only, in any case: an alias here may be another game's name for its own command.
    pub fn custom(&self, name: &str) -> Option<CustomExec> {
        let spec = self.get(name)?;
        match spec.kind {
            SpecKind::Custom(exec) if spec.name == name.to_ascii_lowercase() => Some(exec),
            _ => None,
        }
    }

    /// The specs whose node `allowed` accepts, and every spec without one, in registration order.
    pub fn visible_to(&self, allowed: impl Fn(&str) -> bool) -> impl Iterator<Item = &CommandSpec> {
        self.specs
            .iter()
            .filter(move |spec| spec.node.is_none_or(&allowed))
    }
}

fn check(spec: &CommandSpec) -> Result<(), CommandError> {
    if !is_valid_name(spec.name) {
        return Err(CommandError::BadName(spec.name));
    }
    if let Some(alias) = spec.aliases.iter().find(|alias| !is_valid_alias(alias)) {
        return Err(CommandError::BadName(alias));
    }
    match (spec.node, &spec.kind) {
        (Some(node), _) => check_node(node)?,
        (None, SpecKind::Builtin(_)) => {}
        (None, _) => return Err(CommandError::MissingNode(spec.name)),
    }
    match (&spec.kind, spec.target) {
        (SpecKind::Custom(_), TargetRule::None) => Err(CommandError::CustomNeedsTarget(spec.name)),
        (
            SpecKind::Local { .. } | SpecKind::Account(_),
            TargetRule::Player | TargetRule::Online,
        ) => Err(CommandError::NoTargetAllowed(spec.name)),
        _ => Ok(()),
    }
}

fn check_node(node: &'static str) -> Result<(), CommandError> {
    match is_command_node(node) {
        true => Ok(()),
        false => Err(CommandError::BadNode(node)),
    }
}

/// Also checked on another game's reported node, which could come from an older build.
pub(super) fn is_command_node(node: &str) -> bool {
    // `PermissionSet::allows` refuses a wildcard requirement, so such a command could never run.
    let runnable =
        PermissionNode::parse(node).is_ok_and(|node| !node.is_negated() && !node.is_wildcard());
    // An operator must still be able to write `-<node>.others`, which caps the node at 56 bytes.
    runnable && PermissionNode::parse(&format!("-{node}.others")).is_ok()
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
    use open_shen_ecs::prelude::{Entity, World};
    use open_shen_types::PermissionSet;

    use open_shen_transport::admin::AdminOp;

    use super::*;
    use crate::console::args::{ArgError, ArgReader, Names};
    use crate::console::{AccountCall, Builtin};
    use crate::runtime::RuntimeEnv;

    fn spec(
        name: &'static str,
        aliases: &'static [&'static str],
        node: &'static str,
    ) -> CommandSpec {
        CommandSpec {
            name,
            aliases,
            usage: name,
            summary: "",
            node: Some(node),
            target: TargetRule::Online,
            kind: SpecKind::Builtin(Builtin::Help),
        }
    }

    fn rain(_: &mut World, _: Entity, _: &[String]) -> Result<Vec<String>, String> {
        Ok(vec!["raining".to_owned()])
    }

    fn custom(name: &'static str, target: TargetRule) -> CommandSpec {
        CommandSpec {
            target,
            kind: SpecKind::Custom(rain),
            ..spec(name, &[], "command.rain")
        }
    }

    #[test]
    fn a_command_is_found_by_any_alias_in_any_case() {
        let registry = CommandRegistry::new(vec![
            spec("give", &["g", "item"], "command.give"),
            spec("heal", &["h"], "command.heal"),
        ])
        .unwrap();

        for name in ["give", "G", "Item", "GIVE"] {
            assert_eq!(registry.get(name).map(|spec| spec.name), Some("give"));
        }
        assert_eq!(registry.get("H").map(|spec| spec.name), Some("heal"));
        assert!(registry.get("gi").is_none());
    }

    #[test]
    fn a_duplicate_alias_fails_the_build() {
        let built = CommandRegistry::new(vec![
            spec("give", &["g"], "command.give"),
            spec("godmode", &["g"], "command.godmode"),
        ]);

        assert_eq!(built.err(), Some(CommandError::Duplicate("g")));
    }

    #[test]
    fn an_alias_equal_to_another_name_fails_the_build() {
        let built = CommandRegistry::new(vec![
            spec("give", &[], "command.give"),
            spec("item", &["give"], "command.item"),
        ]);

        assert_eq!(built.err(), Some(CommandError::Duplicate("give")));
    }

    #[test]
    fn a_name_outside_lowercase_ascii_fails_the_build() {
        for name in ["Give", "give me", "", "gíve", "?"] {
            let built = CommandRegistry::new(vec![spec(name, &[], "command.give")]);
            assert_eq!(built.err(), Some(CommandError::BadName(name)), "{name:?}");
        }
    }

    #[test]
    fn a_punctuation_alias_is_allowed_but_not_a_line_grammar_character() {
        assert!(CommandRegistry::new(vec![spec("help", &["?"], "command.help")]).is_ok());
        let refused: [&'static [&'static str]; 7] =
            [&["/"], &["!"], &["@"], &["\""], &["-"], &["G"], &["a b"]];
        for aliases in refused {
            let built = CommandRegistry::new(vec![spec("help", aliases, "command.help")]);
            assert_eq!(
                built.err(),
                Some(CommandError::BadName(aliases[0])),
                "{aliases:?}"
            );
        }
    }

    #[test]
    fn a_command_with_an_unparsable_node_fails_the_build() {
        for node in [
            "Command.Give",
            "command..give",
            "",
            "-command.give",
            "command.*",
            "*",
            "command.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            let built = CommandRegistry::new(vec![spec("give", &[], node)]);
            assert_eq!(built.err(), Some(CommandError::BadNode(node)), "{node:?}");
        }
        let longest = "command.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        assert!(CommandRegistry::new(vec![spec("give", &[], longest)]).is_ok());
    }

    #[test]
    fn a_custom_command_without_a_target_fails_the_build() {
        let built = CommandRegistry::new(vec![custom("rain", TargetRule::None)]);

        assert_eq!(built.err(), Some(CommandError::CustomNeedsTarget("rain")));
    }

    fn no_args(_: &mut ArgReader<'_>) -> Result<(), ArgError> {
        Ok(())
    }

    fn report(_: &RuntimeEnv, _: &[String]) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    fn grant(_: &mut ArgReader<'_>) -> Result<AccountCall, ArgError> {
        Err(ArgError::Missing("account_id"))
    }

    #[test]
    fn a_local_or_account_command_with_a_target_fails_the_build() {
        let local = |target| CommandSpec {
            target,
            kind: SpecKind::Local {
                check: no_args,
                exec: report,
            },
            ..spec("report", &[], "command.report")
        };
        let account = |target| CommandSpec {
            target,
            kind: SpecKind::Account(grant),
            ..spec("grant", &[], "command.grant")
        };

        for target in [TargetRule::Player, TargetRule::Online] {
            let built = CommandRegistry::new(vec![local(target)]);
            assert_eq!(built.err(), Some(CommandError::NoTargetAllowed("report")));
            let built = CommandRegistry::new(vec![account(target)]);
            assert_eq!(built.err(), Some(CommandError::NoTargetAllowed("grant")));
        }
        let server_wide = vec![local(TargetRule::None), account(TargetRule::None)];
        assert!(CommandRegistry::new(server_wide).is_ok());
    }

    #[test]
    fn a_custom_command_runs_by_its_name_in_any_case_but_never_by_alias() {
        let registry = CommandRegistry::new(vec![
            CommandSpec {
                aliases: &["drizzle"],
                ..custom("rain", TargetRule::Online)
            },
            spec("give", &[], "command.give"),
        ])
        .unwrap();
        let mut world = World::new();
        let player = world.spawn_empty().id();

        let exec = registry.custom("RAIN").unwrap();

        assert_eq!(
            exec(&mut world, player, &[]),
            Ok(vec!["raining".to_owned()])
        );
        assert!(registry.custom("drizzle").is_none());
        assert!(registry.custom("give").is_none());
        assert!(registry.custom("snow").is_none());
    }

    fn give_op(_: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
        Ok(AdminOp::default())
    }

    #[test]
    fn only_a_builtin_may_have_no_node() {
        let help = CommandSpec {
            node: None,
            ..spec("help", &[], "command.help")
        };
        let give = CommandSpec {
            node: None,
            kind: SpecKind::Op(give_op),
            ..spec("give", &[], "command.give")
        };
        let rain = CommandSpec {
            node: None,
            ..custom("rain", TargetRule::Online)
        };

        assert!(CommandRegistry::new(vec![help]).is_ok());
        assert_eq!(
            CommandRegistry::new(vec![give]).err(),
            Some(CommandError::MissingNode("give"))
        );
        assert_eq!(
            CommandRegistry::new(vec![rain]).err(),
            Some(CommandError::MissingNode("rain"))
        );
    }

    #[test]
    fn help_lists_only_commands_the_caller_may_run() {
        let registry = CommandRegistry::new(vec![
            spec("give", &[], "command.give"),
            spec("heal", &[], "command.heal"),
            spec("kick", &[], "command.kick"),
            CommandSpec {
                node: None,
                ..spec("help", &["?"], "command.help")
            },
        ])
        .unwrap();
        let held = PermissionSet::parse("command.*,-command.heal").unwrap();
        let allowed = |node: &str| held.allows(&PermissionNode::parse(node).unwrap());

        let visible: Vec<_> = registry.visible_to(allowed).map(|spec| spec.name).collect();

        assert_eq!(visible, ["give", "kick", "help"]);
    }
}
