use open_shen_transport::proto::{CommandInfo, CommandTargetRule};

use super::{CommandRegistry, CommandSpec, SpecKind, TargetRule};

/// Maps `None` to `SERVER`, as `CommandTargetRule::NONE` (0) is unset.
impl From<TargetRule> for CommandTargetRule {
    fn from(rule: TargetRule) -> Self {
        match rule {
            TargetRule::None => Self::SERVER,
            TargetRule::Player => Self::PLAYER,
            TargetRule::Online => Self::ONLINE,
        }
    }
}

/// What a game reports to node for one of its specs.
pub fn command_info(spec: &CommandSpec) -> CommandInfo {
    CommandInfo {
        name: spec.name.to_owned(),
        aliases: spec.aliases.iter().map(|&alias| alias.to_owned()).collect(),
        usage: spec.usage.to_owned(),
        node: spec.node.unwrap_or_default().to_owned(),
        target: spec.target.into(),
        stock: !matches!(spec.kind, SpecKind::Custom(_)),
        ..Default::default()
    }
}

/// Every spec of `registry` for node to route `run` lines, though it lists only the custom ones.
pub fn reported(registry: &CommandRegistry) -> Vec<CommandInfo> {
    registry.specs().iter().map(command_info).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Builtin;

    fn info(name: &str, aliases: &[&str], target: CommandTargetRule) -> CommandInfo {
        CommandInfo {
            name: name.to_owned(),
            aliases: aliases.iter().map(|&alias| alias.to_owned()).collect(),
            usage: format!("{name} <seconds>"),
            node: format!("command.{name}"),
            target,
            ..Default::default()
        }
    }

    #[test]
    fn target_rule_none_travels_as_server() {
        let rules = [
            (TargetRule::None, CommandTargetRule::SERVER),
            (TargetRule::Player, CommandTargetRule::PLAYER),
            (TargetRule::Online, CommandTargetRule::ONLINE),
        ];
        for (rule, wire) in rules {
            assert_eq!(CommandTargetRule::from(rule), wire);
        }
    }

    #[test]
    fn the_reported_info_carries_the_spec() {
        fn rain(
            _: &mut open_shen_ecs::prelude::World,
            _: open_shen_ecs::prelude::Entity,
            _: &[String],
        ) -> Result<Vec<String>, String> {
            Ok(Vec::new())
        }

        let spec = CommandSpec {
            name: "rain",
            aliases: &["r"],
            usage: "rain <seconds>",
            summary: "start rain",
            node: Some("command.rain"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(rain),
        };

        assert_eq!(
            command_info(&spec),
            info("rain", &["r"], CommandTargetRule::ONLINE)
        );
        let help = CommandSpec {
            kind: SpecKind::Builtin(Builtin::Help),
            target: TargetRule::None,
            ..spec
        };

        assert_eq!(command_info(&help).target, CommandTargetRule::SERVER);
    }

    #[test]
    fn every_spec_is_reported_and_only_a_custom_one_is_not_stock() {
        fn rain(
            _: &mut open_shen_ecs::prelude::World,
            _: open_shen_ecs::prelude::Entity,
            _: &[String],
        ) -> Result<Vec<String>, String> {
            Ok(Vec::new())
        }

        let custom = CommandSpec {
            name: "rain",
            aliases: &[],
            usage: "rain",
            summary: "start rain",
            node: Some("command.rain"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(rain),
        };

        let help = CommandSpec {
            name: "help",
            node: None,
            target: TargetRule::None,
            kind: SpecKind::Builtin(Builtin::Help),
            ..custom
        };

        let registry = CommandRegistry::new(vec![help, custom]).unwrap();

        let reported: Vec<(String, bool)> = reported(&registry)
            .into_iter()
            .map(|info| (info.name, info.stock))
            .collect();

        assert_eq!(
            reported,
            [("help".to_owned(), true), ("rain".to_owned(), false)]
        );
    }
}
