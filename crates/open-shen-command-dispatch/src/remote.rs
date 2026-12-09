//! Other games' commands from node's merged table.

use std::collections::HashSet;

use open_shen_commands::{CommandRegistry, FlatTree, TargetRule, legacy};
use open_shen_transport::proto::{CommandInfo, CommandTargetRule, ListCommandsRsp};
use open_shen_types::Retcode;
use tracing::warn;

/// Each listed command as a `legacy` tree; a name or alias clash costs the alias, not the command.
pub(crate) fn legacy_trees(
    listing: ListCommandsRsp,
    local: &HashSet<String>,
) -> Result<Vec<FlatTree>, Retcode> {
    if !Retcode(listing.retcode).is_success() {
        return Err(Retcode(listing.retcode));
    }

    let rows = listing.commands.into_iter();
    let infos: Vec<CommandInfo> = rows.map(|row| row.info.unwrap_or_default()).collect();
    let mut taken = local.clone();
    taken.extend(infos.iter().map(|info| info.name.to_ascii_lowercase()));

    let trees = infos.into_iter().filter_map(|mut info| {
        info.aliases
            .retain(|alias| taken.insert(alias.to_ascii_lowercase()));
        legacy_tree(info)
    });

    Ok(trees.collect())
}

fn legacy_tree(info: CommandInfo) -> Option<FlatTree> {
    let Some(rule) = player_target(info.target) else {
        warn!(
            "node's command {} skipped: it has no player target",
            info.name
        );
        return None;
    };

    let mut def = legacy(&info.name, &info.node, rule, ()).summary(&info.usage);
    for alias in &info.aliases {
        def = def.alias(alias);
    }

    match CommandRegistry::new(vec![def]) {
        Ok(registry) => Some(registry.commands()[0].flatten()),
        Err(error) => {
            warn!("node's command {} skipped: {error}", info.name);
            None
        }
    }
}

/// A command from node runs on its target's world, so a `SERVER` rule has nowhere to go.
fn player_target(rule: CommandTargetRule) -> Option<TargetRule> {
    match rule {
        CommandTargetRule::PLAYER => Some(TargetRule::Player),
        CommandTargetRule::ONLINE => Some(TargetRule::Online),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::proto::RegisteredCommand;

    use super::*;

    fn row(name: &str, node: &str, target: CommandTargetRule) -> RegisteredCommand {
        RegisteredCommand {
            info: Some(CommandInfo {
                name: name.to_owned(),
                aliases: vec!["flurry".to_owned()],
                usage: format!("{name} <seconds>"),
                node: node.to_owned(),
                target,
                ..CommandInfo::default()
            }),
            server_ids: vec![2],
            ..RegisteredCommand::default()
        }
    }

    fn listing(commands: Vec<RegisteredCommand>) -> ListCommandsRsp {
        ListCommandsRsp { commands, ..ListCommandsRsp::default() }
    }

    #[test]
    fn a_listed_command_becomes_a_legacy_tree_with_its_names_node_and_rule() {
        let rows = vec![row("snow", "command.snow", CommandTargetRule::PLAYER)];

        let trees = legacy_trees(listing(rows), &HashSet::new()).unwrap();

        let tree = trees[0].clone().into_tree().unwrap();
        assert_eq!(tree.name(), "snow");
        assert_eq!(tree.aliases(), [Box::from("flurry")]);
        assert_eq!(
            tree.permission().map(|node| node.as_str()),
            Some("command.snow")
        );
        assert_eq!(tree.target(), TargetRule::Player);
        assert_eq!(tree.summary(), "snow <seconds>");
    }

    #[test]
    fn a_row_without_a_player_target_or_a_valid_node_is_skipped() {
        let rows = vec![
            row("hail", "command.hail", CommandTargetRule::SERVER),
            row("sleet", "command.*", CommandTargetRule::ONLINE),
            row("Rain", "command.rain", CommandTargetRule::ONLINE),
            row("snow", "command.snow", CommandTargetRule::ONLINE),
        ];

        let trees = legacy_trees(listing(rows), &HashSet::new()).unwrap();

        let names: Vec<String> = trees
            .into_iter()
            .map(|flat| flat.into_tree().unwrap().name().to_owned())
            .collect();
        assert_eq!(names, ["snow"]);
    }

    #[test]
    fn a_name_beats_another_rows_alias_and_the_first_alias_wins() {
        let mut rain = row("rain", "command.rain", CommandTargetRule::PLAYER);
        rain.info.as_mut().unwrap().aliases = vec!["snow".to_owned(), "g".to_owned()];
        let rows = vec![
            rain,
            row("snow", "command.snow", CommandTargetRule::PLAYER),
            row("hail", "command.hail", CommandTargetRule::PLAYER),
        ];
        let local = HashSet::from(["g".to_owned()]);

        let trees = legacy_trees(listing(rows), &local).unwrap();

        let aliases: Vec<(String, Vec<Box<str>>)> = trees
            .into_iter()
            .map(|flat| flat.into_tree().unwrap())
            .map(|tree| (tree.name().to_owned(), tree.aliases().to_vec()))
            .collect();
        assert_eq!(
            aliases,
            [
                ("rain".to_owned(), Vec::new()),
                ("snow".to_owned(), vec![Box::from("flurry")]),
                ("hail".to_owned(), Vec::new()),
            ]
        );
    }

    #[test]
    fn a_refused_listing_installs_nothing() {
        let refused = ListCommandsRsp {
            retcode: Retcode::FAIL.0,
            ..ListCommandsRsp::default()
        };

        assert_eq!(legacy_trees(refused, &HashSet::new()), Err(Retcode::FAIL));
    }
}
