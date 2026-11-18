use std::collections::{BTreeSet, HashMap};

use open_shen_transport::ServerId;
use open_shen_transport::proto::{CommandInfo, CommandTargetRule, ListCommandsRsp};
use tracing::warn;

use super::{CommandSpec, TargetRule};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("command target rule {0:?} is unset or unknown")]
pub struct UnknownTargetRule(pub CommandTargetRule);

/// `None` travels as `SERVER`; `CommandTargetRule::NONE` (0) is unset.
impl From<TargetRule> for CommandTargetRule {
    fn from(rule: TargetRule) -> Self {
        match rule {
            TargetRule::None => Self::SERVER,
            TargetRule::Player => Self::PLAYER,
            TargetRule::Online => Self::ONLINE,
        }
    }
}

impl TryFrom<CommandTargetRule> for TargetRule {
    type Error = UnknownTargetRule;

    fn try_from(rule: CommandTargetRule) -> Result<Self, Self::Error> {
        match rule {
            CommandTargetRule::SERVER => Ok(Self::None),
            CommandTargetRule::PLAYER => Ok(Self::Player),
            CommandTargetRule::ONLINE => Ok(Self::Online),
            _ => Err(UnknownTargetRule(rule)),
        }
    }
}

/// What a game reports to node for one of its custom specs.
pub fn command_info(spec: &CommandSpec) -> CommandInfo {
    CommandInfo {
        name: spec.name.to_owned(),
        aliases: spec.aliases.iter().map(|&alias| alias.to_owned()).collect(),
        usage: spec.usage.to_owned(),
        node: spec.node.to_owned(),
        target: spec.target.into(),
        ..Default::default()
    }
}

/// The region's custom commands, from node's merged `commands.list` table.
#[derive(Debug, Default)]
pub struct RemoteCommands {
    rows: Vec<RemoteCommand>,
    by_name: HashMap<String, usize>,
}

#[derive(Debug)]
struct RemoteCommand {
    info: CommandInfo,
    target: TargetRule,
    servers: BTreeSet<ServerId>,
}

impl RemoteCommands {
    /// A row with an unset or unknown target rule is skipped with `warn!`.
    pub fn from_listing(listing: ListCommandsRsp) -> Self {
        let mut table = Self::default();
        for row in listing.commands {
            let info = row.info.unwrap_or_default();
            let target = match TargetRule::try_from(info.target) {
                Ok(target) => target,
                Err(error) => {
                    warn!("node's command {} skipped: {error}", info.name);
                    continue;
                }
            };
            let index = table.rows.len();
            for name in std::iter::once(&info.name).chain(&info.aliases) {
                table
                    .by_name
                    .entry(name.to_ascii_lowercase())
                    .or_insert(index);
            }
            let servers = row
                .server_ids
                .into_iter()
                .filter_map(ServerId::new)
                .collect();
            table.rows.push(RemoteCommand {
                info,
                target,
                servers,
            });
        }
        table
    }

    /// By name or alias, in any case.
    pub fn get(&self, name: &str) -> Option<(&CommandInfo, TargetRule, &BTreeSet<ServerId>)> {
        let row = &self.rows[*self.by_name.get(&name.to_ascii_lowercase())?];
        Some((&row.info, row.target, &row.servers))
    }

    pub fn registered_on(&self, name: &str, server: ServerId) -> bool {
        self.get(name)
            .is_some_and(|(_, _, servers)| servers.contains(&server))
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::proto::RegisteredCommand;

    use super::*;
    use crate::console::{Builtin, SpecKind};

    fn sid(id: u32) -> ServerId {
        ServerId::new(id).unwrap()
    }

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

    fn listing(rows: Vec<(CommandInfo, Vec<u32>)>) -> ListCommandsRsp {
        let commands = rows
            .into_iter()
            .map(|(info, server_ids)| RegisteredCommand {
                info: Some(info),
                server_ids,
                ..Default::default()
            })
            .collect();
        ListCommandsRsp {
            commands,
            ..Default::default()
        }
    }

    #[test]
    fn a_custom_command_is_registered_only_on_the_servers_that_reported_it() {
        let table = RemoteCommands::from_listing(listing(vec![
            (info("rain", &["r"], CommandTargetRule::ONLINE), vec![1, 3]),
            (info("snow", &[], CommandTargetRule::PLAYER), vec![2]),
        ]));

        assert!(table.registered_on("rain", sid(1)));
        assert!(table.registered_on("R", sid(3)));
        assert!(!table.registered_on("rain", sid(2)));
        assert!(table.registered_on("snow", sid(2)));
        assert!(!table.registered_on("hail", sid(1)));
        let (found, target, servers) = table.get("Rain").unwrap();
        assert_eq!(found.node, "command.rain");
        assert_eq!(target, TargetRule::Online);
        assert_eq!(servers, &BTreeSet::from([sid(1), sid(3)]));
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
            assert_eq!(TargetRule::try_from(wire), Ok(rule));
        }
        for unknown in [CommandTargetRule::NONE, CommandTargetRule(9)] {
            assert_eq!(
                TargetRule::try_from(unknown),
                Err(UnknownTargetRule(unknown))
            );
        }
    }

    #[test]
    fn an_unset_target_rule_row_is_skipped() {
        let table = RemoteCommands::from_listing(listing(vec![
            (info("rain", &[], CommandTargetRule::NONE), vec![1]),
            (info("snow", &[], CommandTargetRule(7)), vec![1]),
            (info("hail", &[], CommandTargetRule::SERVER), vec![1, 0]),
        ]));

        assert!(table.get("rain").is_none());
        assert!(table.get("snow").is_none());
        let (_, target, servers) = table.get("hail").unwrap();
        assert_eq!(target, TargetRule::None);
        assert_eq!(servers, &BTreeSet::from([sid(1)]));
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
            node: "command.rain",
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
}
