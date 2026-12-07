use std::collections::{BTreeSet, HashMap};

use open_shen_transport::ServerId;
use open_shen_transport::proto::{CommandInfo, CommandTargetRule, ListCommandsRsp};
use open_shen_types::Retcode;
use tracing::warn;

use super::{CommandRegistry, CommandSpec, SpecKind, TargetRule};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("command target rule {0:?} is unset or unknown")]
pub struct UnknownTargetRule(pub CommandTargetRule);

/// `None` travels as `SERVER`.
///
/// `CommandTargetRule::NONE` (0) is unset.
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

/// Every spec of `registry`, so node can route a `run` line to it.
///
/// Node lists only the custom ones.
pub fn reported(registry: &CommandRegistry) -> Vec<CommandInfo> {
    registry.specs().iter().map(command_info).collect()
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
    /// Refused on a non-zero retcode.
    ///
    /// A row with no player target rule is skipped with `warn!`.
    pub fn from_listing(listing: ListCommandsRsp) -> Result<Self, Retcode> {
        if !Retcode(listing.retcode).is_success() {
            return Err(Retcode(listing.retcode));
        }

        let mut table = Self::default();
        for row in listing.commands {
            let info = row.info.unwrap_or_default();
            let Some(target) = player_target(&info) else {
                continue;
            };

            let servers = row
                .server_ids
                .into_iter()
                .filter_map(ServerId::new)
                .collect();
            table.rows.push(RemoteCommand { info, target, servers });
        }

        table.index_names();

        Ok(table)
    }

    /// Names first, so an alias never shadows another row's name.
    ///
    /// Then the first alias wins.
    fn index_names(&mut self) {
        for (index, row) in self.rows.iter().enumerate() {
            self.by_name
                .entry(row.info.name.to_ascii_lowercase())
                .or_insert(index);
        }

        for (index, row) in self.rows.iter().enumerate() {
            for alias in &row.info.aliases {
                self.by_name
                    .entry(alias.to_ascii_lowercase())
                    .or_insert(index);
            }
        }
    }

    /// By name or alias, in any case.
    pub fn get(&self, name: &str) -> Option<(&CommandInfo, TargetRule, &BTreeSet<ServerId>)> {
        let row = &self.rows[*self.by_name.get(&name.to_ascii_lowercase())?];
        Some((&row.info, row.target, &row.servers))
    }

    pub fn rows(&self) -> impl Iterator<Item = &CommandInfo> {
        self.rows.iter().map(|row| &row.info)
    }

    pub fn registered_on(&self, name: &str, server: ServerId) -> bool {
        self.get(name)
            .is_some_and(|(_, _, servers)| servers.contains(&server))
    }
}

/// A custom command runs on its target's world, so a `SERVER` rule has nowhere to go.
fn player_target(info: &CommandInfo) -> Option<TargetRule> {
    match TargetRule::try_from(info.target) {
        Ok(TargetRule::None) => {
            warn!(
                "node's command {} skipped: it has no player target",
                info.name
            );
            None
        }
        Ok(target) => Some(target),
        Err(error) => {
            warn!("node's command {} skipped: {error}", info.name);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::proto::RegisteredCommand;

    use super::*;
    use crate::console::Builtin;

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
        ListCommandsRsp { commands, ..Default::default() }
    }

    #[test]
    fn a_custom_command_is_registered_only_on_the_servers_that_reported_it() {
        let table = RemoteCommands::from_listing(listing(vec![
            (info("rain", &["r"], CommandTargetRule::ONLINE), vec![1, 3]),
            (info("snow", &[], CommandTargetRule::PLAYER), vec![2]),
        ]))
        .unwrap();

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
    fn a_row_without_a_player_target_is_skipped() {
        let table = RemoteCommands::from_listing(listing(vec![
            (info("rain", &[], CommandTargetRule::NONE), vec![1]),
            (info("snow", &[], CommandTargetRule(7)), vec![1]),
            (info("hail", &[], CommandTargetRule::SERVER), vec![1]),
            (info("fog", &[], CommandTargetRule::PLAYER), vec![1, 0]),
        ]))
        .unwrap();

        for skipped in ["rain", "snow", "hail"] {
            assert!(table.get(skipped).is_none(), "{skipped}");
        }

        let (_, target, servers) = table.get("fog").unwrap();
        assert_eq!(target, TargetRule::Player);
        assert_eq!(servers, &BTreeSet::from([sid(1)]));
    }

    #[test]
    fn a_name_beats_another_rows_alias() {
        let table = RemoteCommands::from_listing(listing(vec![
            (
                info("alpha", &["beta", "b"], CommandTargetRule::ONLINE),
                vec![1],
            ),
            (info("beta", &[], CommandTargetRule::PLAYER), vec![2]),
            (info("gamma", &["b"], CommandTargetRule::PLAYER), vec![3]),
        ]))
        .unwrap();

        assert_eq!(table.get("beta").unwrap().0.name, "beta");
        assert!(table.registered_on("BETA", sid(2)));
        assert!(!table.registered_on("beta", sid(1)));
        assert_eq!(table.get("b").unwrap().0.name, "alpha");
    }

    #[test]
    fn a_refused_listing_is_an_error() {
        let refused = ListCommandsRsp {
            retcode: Retcode::FAIL.0,
            ..listing(vec![(
                info("rain", &[], CommandTargetRule::ONLINE),
                vec![1],
            )])
        };

        assert_eq!(
            RemoteCommands::from_listing(refused).err(),
            Some(Retcode::FAIL)
        );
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
