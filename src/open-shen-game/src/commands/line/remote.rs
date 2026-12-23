use open_shen_commands::{Builtin, CommandTree};
use open_shen_transport::proto::{CommandInfo, CommandTargetRule};

use super::handler::Handler;
use super::registry::{CommandRegistry, is_world, one_line_usage};

/// What a game reports to node for a builtin: no node, no tree, run on any game.
fn builtin_info(tree: &CommandTree<Builtin>) -> CommandInfo {
    CommandInfo {
        name: tree.name().to_owned(),
        aliases: tree.aliases().iter().map(ToString::to_string).collect(),
        usage: one_line_usage(tree),
        target: CommandTargetRule::SERVER,
        stock: true,
        ..CommandInfo::default()
    }
}

/// What a game reports to node for a command on the tree, the tree included.
fn typed_info(tree: &CommandTree<Handler>) -> CommandInfo {
    let info = CommandInfo {
        usage: one_line_usage(tree),
        stock: !is_world(tree),
        ..CommandInfo::default()
    };

    info.with_tree(&tree.flatten())
}

/// Every command of `registry` for node to route `run` lines, though it lists only custom ones.
pub fn reported(registry: &CommandRegistry) -> Vec<CommandInfo> {
    let trees = registry.trees();
    let builtins = trees.builtins().iter().map(builtin_info);

    builtins
        .chain(trees.commands().iter().map(typed_info))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_builtins_are_reported_as_stock_server_wide_commands_without_a_tree() {
        let registry = CommandRegistry::new(Vec::new()).unwrap();

        let reported = reported(&registry);

        let names: Vec<&str> = reported.iter().map(|info| info.name.as_str()).collect();
        assert_eq!(names, ["help", "target"]);
        for info in &reported {
            assert!(info.stock && info.tree.is_empty() && info.node.is_empty());
            assert_eq!(info.target, CommandTargetRule::SERVER);
        }
        assert_eq!(reported[0].aliases, ["?"]);
    }

    #[test]
    fn a_typed_command_is_reported_with_its_tree_and_a_world_one_is_not_stock() {
        use open_shen_commands::{ArgType, Args, Failure, Reply, arg, command, player};

        fn snow(
            _: &mut open_shen_ecs::prelude::World,
            _: open_shen_ecs::prelude::Entity,
            _: &Args,
        ) -> Result<Reply, Failure> {
            Ok(Reply::success("It snows."))
        }

        let snow = command("snow", "command.snow")
            .target(open_shen_commands::TargetRule::Online)
            .then(player().then(arg("depth", ArgType::int(1, 9)).runs(Handler::World(snow))));
        let give = crate::commands::player::give::give();
        let registry = CommandRegistry::new(vec![snow, give]).unwrap();

        let reported = reported(&registry);

        let snow = reported.iter().find(|info| info.name == "snow").unwrap();
        let give = reported.iter().find(|info| info.name == "give").unwrap();
        assert!(!snow.stock && give.stock);
        assert_eq!(
            give.usage,
            "give <player> <item> [count] [lv=<level>] [asc=<ascension>] [r=<refinement>]"
        );
        assert_eq!(give.aliases, ["g"]);
        assert_ne!(give.tree_hash, 0);
        assert!(!snow.tree.is_empty());
        assert_eq!(snow.node, "command.snow");
    }
}
