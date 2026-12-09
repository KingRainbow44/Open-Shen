//! Other games' commands from node's merged table.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use open_shen_commands::{CommandRegistry, TargetRule};
use open_shen_transport::proto::{CommandInfo, ListCommandsRsp};
use open_shen_transport::{CommandTreeError, RowTree};
use open_shen_types::{PermissionNode, Retcode};
use tracing::debug;

/// What a refresh installed, and what it should warn about.
#[derive(Debug, Default)]
pub(crate) struct Installed {
    /// A command's name, then why it is missing or reads as raw words here.
    pub warnings: Vec<(String, String)>,
    /// The nodes of trees we read as raw words, which their own game checks properly.
    pub lenient: Vec<PermissionNode>,
}

/// Installs the listed commands as `registry`'s remote ones, each routed by `handler(tree_hash)`.
///
/// A refused listing keeps the old ones.
pub(crate) fn install<H: Clone>(
    registry: &mut CommandRegistry<H>,
    listing: ListCommandsRsp,
    handler: impl Fn(Option<u64>) -> H,
) -> Result<Installed, Retcode> {
    if !Retcode(listing.retcode).is_success() {
        return Err(Retcode(listing.retcode));
    }

    let mut installed = Installed::default();
    let mut hashes = HashMap::new();
    let mut unread = Vec::new();
    let mut trees = Vec::new();
    for info in listing.commands.into_iter().filter_map(|row| row.info) {
        let row = match remote_tree(&info) {
            Ok(Some(row)) => row,
            Ok(None) => continue,
            // A local command of the same name wins anyway, so only a lost one is worth a warning.
            Err(_) if is_local(registry, &info.name) => continue,
            Err(error) => {
                let message = format!("node's command {} skipped: {error}", info.name);
                installed.warnings.push((info.name.clone(), message));
                continue;
            }
        };

        // Node lists a name once, so a second one is a tree named unlike its row.
        let name = row.tree.nodes[0].kind.name().to_owned();
        match hashes.entry(name.clone()) {
            Entry::Occupied(_) => debug!("node's command {} skipped: listed twice", info.name),
            Entry::Vacant(slot) => {
                slot.insert(row.sent);
                if let Some(error) = row.unread {
                    unread.push((name, error.to_string()));
                }
                trees.push(row.tree);
            }
        }
    }

    let rejected = registry.replace_remote(trees, |tree| handler(hashes[tree.name()]));
    let rejected = rejected.into_iter().map(|rejected| {
        let message = format!("node's command table: {rejected}");
        (rejected.name.to_string(), message)
    });
    installed.warnings.extend(rejected);

    // Only an installed tree reads as raw words, a local command of its name having won.
    for (name, error) in unread {
        let Some(tree) = registry.remote().iter().find(|tree| tree.name() == name) else {
            continue;
        };
        installed.lenient.extend(tree.permission().cloned());
        let message = format!("node's command {name} reads as raw words: {error}");
        installed.warnings.push((name, message));
    }

    Ok(installed)
}

/// The row's tree, `None` for a builtin's or one with no player target.
fn remote_tree(info: &CommandInfo) -> Result<Option<RowTree>, CommandTreeError> {
    let Some(row) = info.row_tree()? else {
        return Ok(None);
    };

    // A command from node runs on its target's world, so an untargeted one has nowhere to go.
    if row.tree.target == TargetRule::None {
        debug!(
            "node's command {} skipped: it has no player target",
            info.name
        );
        return Ok(None);
    }

    Ok(Some(row))
}

/// Whether this game's own command or a builtin goes by `name`.
fn is_local<H>(registry: &CommandRegistry<H>, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let commands = registry.commands().iter().map(|tree| tree.name());
    let builtins = registry.builtins().iter().map(|tree| tree.name());

    commands.chain(builtins).any(|local| local == name)
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{ArgType, CommandDef, FlatTree, Found, arg, command, legacy, player};
    use open_shen_transport::proto::{
        CommandArgType, CommandTargetRule, RegisteredCommand, command_tree_node,
    };

    use super::*;

    type Routes = CommandRegistry<Option<u64>>;

    fn row(name: &str, node: &str, target: CommandTargetRule) -> RegisteredCommand {
        info_row(CommandInfo {
            name: name.to_owned(),
            aliases: vec!["flurry".to_owned()],
            usage: format!("{name} <seconds>"),
            node: node.to_owned(),
            target,
            ..CommandInfo::default()
        })
    }

    fn info_row(info: CommandInfo) -> RegisteredCommand {
        RegisteredCommand {
            info: Some(info),
            server_ids: vec![2],
            ..RegisteredCommand::default()
        }
    }

    fn snow() -> CommandDef<()> {
        command("snow", "command.snow")
            .alias("flurry")
            .target(TargetRule::Online)
            .then(player().then(arg("depth", ArgType::int(0, 100)).runs(())))
    }

    fn flat(def: CommandDef<()>) -> FlatTree {
        CommandRegistry::new(vec![def]).unwrap().commands()[0].flatten()
    }

    /// `name` as an older game sends it, aliased `flurry`.
    fn flat_legacy(name: &str) -> FlatTree {
        let def = legacy(name, &format!("command.{name}"), TargetRule::Online, ()).alias("flurry");

        flat(def)
    }

    /// `snow` with its tree, as a game of another build hashed it.
    fn typed_snow(tree_hash: u64) -> RegisteredCommand {
        let info = CommandInfo::default().with_tree(&flat(snow()));

        info_row(CommandInfo { tree_hash, ..info })
    }

    fn listing(commands: Vec<RegisteredCommand>) -> ListCommandsRsp {
        ListCommandsRsp { commands, ..ListCommandsRsp::default() }
    }

    fn installed_with(rows: Vec<RegisteredCommand>) -> (Routes, Installed) {
        let mut registry = Routes::new(Vec::new()).unwrap();
        let installed = install(&mut registry, listing(rows), |hash| hash).unwrap();

        (registry, installed)
    }

    fn installed(rows: Vec<RegisteredCommand>) -> Routes {
        installed_with(rows).0
    }

    /// `snow` with a node this build reads no type from.
    fn unread_snow() -> RegisteredCommand {
        let mut newer = typed_snow(42);
        let info = newer.info.as_mut().unwrap();
        let Some(command_tree_node::Kind::Argument(depth)) = &mut info.tree[2].kind else {
            panic!("snow's third node is not its depth");
        };
        depth.arg_type = Some(CommandArgType::default());

        newer
    }

    fn warned(installed: &Installed) -> Vec<&str> {
        installed
            .warnings
            .iter()
            .map(|(name, _)| name.as_str())
            .collect()
    }

    fn names(registry: &Routes) -> Vec<&str> {
        registry.remote().iter().map(|tree| tree.name()).collect()
    }

    /// The handler of the first runnable node of `name`.
    fn route(registry: &Routes, name: &str) -> Option<u64> {
        let Some(Found::Command(tree)) = registry.find(name) else {
            panic!("{name} is not installed");
        };
        let run = tree.nodes().iter().find_map(|node| node.run).unwrap();

        *tree.run(run)
    }

    #[test]
    fn a_row_with_a_tree_installs_that_tree_routed_by_the_hash_it_came_with() {
        let registry = installed(vec![typed_snow(42)]);

        let Some(Found::Command(tree)) = registry.find("snow") else {
            panic!("snow is not installed");
        };
        assert_eq!(tree.flatten(), flat(snow()));
        assert_ne!(tree.flatten().hash(), 42);
        assert_eq!(route(&registry, "snow"), Some(42));
    }

    #[test]
    fn a_row_without_a_tree_becomes_a_legacy_tree_with_its_names_node_and_usage() {
        let rows = vec![row("snow", "command.snow", CommandTargetRule::PLAYER)];

        let registry = installed(rows);

        let tree = &registry.remote()[0];
        assert_eq!(tree.name(), "snow");
        assert_eq!(tree.aliases(), [Box::from("flurry")]);
        assert_eq!(
            tree.permission().map(|node| node.as_str()),
            Some("command.snow")
        );
        assert_eq!(tree.target(), TargetRule::Player);
        assert_eq!(tree.summary(), "snow <seconds>");
        assert_eq!(route(&registry, "snow"), None);
    }

    #[test]
    fn a_row_without_a_player_target_or_a_valid_node_is_skipped() {
        let rows = vec![
            row("hail", "command.hail", CommandTargetRule::SERVER),
            row("sleet", "command.*", CommandTargetRule::ONLINE),
            row("Rain", "command.rain", CommandTargetRule::ONLINE),
            row("mist", "command.mist", CommandTargetRule::ONLINE),
        ];

        let (registry, installed) = installed_with(rows);

        assert_eq!(names(&registry), ["mist"]);
        assert_eq!(warned(&installed), ["sleet", "Rain"]);
    }

    #[test]
    fn a_tree_we_cannot_read_installs_as_raw_words_routed_by_its_hash() {
        let (registry, installed) = installed_with(vec![unread_snow()]);

        let tree = &registry.remote()[0];
        assert_eq!(tree.flatten(), flat_legacy("snow"));
        assert_eq!(route(&registry, "snow"), Some(42));
        assert_eq!(warned(&installed), ["snow"]);
        let lenient: Vec<&str> = installed.lenient.iter().map(|node| node.as_str()).collect();
        assert_eq!(lenient, ["command.snow"]);
    }

    #[test]
    fn a_row_we_cannot_read_named_like_a_local_command_warns_of_nothing() {
        let snow = legacy("snow", "command.snowfall", TargetRule::Player, None);
        let mist = legacy("mist", "command.mistfall", TargetRule::Player, None);
        let mut registry = Routes::new(vec![snow, mist]).unwrap();
        let rows = vec![
            unread_snow(),
            row("Mist", "command.*", CommandTargetRule::ONLINE),
        ];

        let installed = install(&mut registry, listing(rows), |hash| hash).unwrap();

        assert!(registry.remote().is_empty());
        assert!(installed.warnings.is_empty(), "{:?}", installed.warnings);
        assert!(installed.lenient.is_empty());
    }

    #[test]
    fn a_tree_with_no_hash_installs_as_raw_words_routed_without_one() {
        let registry = installed(vec![typed_snow(0)]);

        assert_eq!(registry.remote()[0].flatten(), flat_legacy("snow"));
        assert_eq!(route(&registry, "snow"), None);
    }

    #[test]
    fn a_tree_the_registry_refuses_installs_as_raw_words_routed_by_its_hash() {
        let mut nameless = typed_snow(42);
        let info = nameless.info.as_mut().unwrap();
        info.tree[0].permission = String::new();
        let rows = vec![
            nameless,
            row("mist", "command.mist", CommandTargetRule::ONLINE),
        ];

        let (registry, installed) = installed_with(rows);

        assert_eq!(names(&registry), ["snow", "mist"]);
        assert_eq!(registry.remote()[0].flatten(), flat_legacy("snow"));
        assert_eq!(route(&registry, "snow"), Some(42));
        assert_eq!(warned(&installed), ["snow"]);
    }

    #[test]
    fn a_tree_clashing_with_a_local_node_costs_only_that_command() {
        let give = legacy("give", "command.snow", TargetRule::Player, None);
        let mut registry = Routes::new(vec![give]).unwrap();
        let rows = vec![
            typed_snow(42),
            row("mist", "command.mist", CommandTargetRule::ONLINE),
        ];

        let installed = install(&mut registry, listing(rows), |hash| hash).unwrap();

        assert_eq!(names(&registry), ["mist"]);
        assert_eq!(warned(&installed), ["snow"]);
    }

    #[test]
    fn a_name_beats_another_rows_alias_and_the_first_alias_wins() {
        let mut rain = row("rain", "command.rain", CommandTargetRule::PLAYER);
        rain.info.as_mut().unwrap().aliases = vec!["snow".to_owned(), "g".to_owned()];
        let rows = vec![
            rain,
            typed_snow(42),
            row("hail", "command.hail", CommandTargetRule::PLAYER),
        ];
        let give = legacy("give", "command.give", TargetRule::Player, None).alias("g");
        let mut registry = Routes::new(vec![give]).unwrap();

        let installed = install(&mut registry, listing(rows), |hash| hash).unwrap();

        assert!(installed.warnings.is_empty(), "{:?}", installed.warnings);
        let aliases: Vec<(&str, Vec<Box<str>>)> = registry
            .remote()
            .iter()
            .map(|tree| (tree.name(), tree.aliases().to_vec()))
            .collect();
        assert_eq!(
            aliases,
            [
                ("rain", Vec::new()),
                ("snow", vec![Box::from("flurry")]),
                ("hail", Vec::new()),
            ]
        );
        assert_eq!(route(&registry, "snow"), Some(42));
    }

    #[test]
    fn a_refused_listing_keeps_the_commands_installed_before() {
        let mut registry = installed(vec![typed_snow(42)]);
        let refused = ListCommandsRsp {
            retcode: Retcode::FAIL.0,
            ..ListCommandsRsp::default()
        };

        let installed = install(&mut registry, refused, |hash| hash);

        assert_eq!(installed.unwrap_err(), Retcode::FAIL);
        assert_eq!(names(&registry), ["snow"]);
    }
}
