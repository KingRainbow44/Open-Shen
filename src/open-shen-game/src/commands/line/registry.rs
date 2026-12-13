use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use open_shen_commands::{ArgType, CommandDef, CommandTree, NodeKind, RegistryError, Text};
use open_shen_ecs::prelude::DeclaredNode;
use open_shen_types::{PermissionError, PermissionNode};
use tokio::sync::watch;

use super::handler::{CommandTrees, Handler};

/// Every command as a tree, with each world command's hash.
pub struct CommandRegistry {
    trees: CommandTrees,
    /// Each world command's tree hash, flattened once rather than per op.
    world_hashes: HashMap<String, u64>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CommandError {
    #[error("plugin {plugin} declares {node}: {error}")]
    UnparsedDeclaredNode {
        plugin: &'static str,
        node: &'static str,
        error: PermissionError,
    },
    #[error("plugin {plugin} declares {node}: {error}")]
    BadDeclaredNode {
        plugin: &'static str,
        node: &'static str,
        error: RegistryError,
    },
    #[error("world command {0} needs a target")]
    WorldNeedsTarget(String),
    #[error(
        "command {0} takes a position, but a world or remote handler forwards its ~ unresolved"
    )]
    PositionForwarded(String),
    #[error("command {0} takes a position but no target, so a player it names skips .others")]
    PositionWithoutTarget(String),
    #[error("command tree: {0}")]
    Tree(#[from] RegistryError),
}

impl CommandRegistry {
    pub fn new(commands: Vec<CommandDef<Handler>>) -> Result<Self, CommandError> {
        let trees = CommandTrees::new(commands)?;
        // The router won't route a custom op without a target, so it would never run.
        let untargeted = trees
            .commands()
            .iter()
            .find(|tree| is_world(tree) && tree.target() == open_shen_commands::TargetRule::None);
        if let Some(tree) = untargeted {
            return Err(CommandError::WorldNeedsTarget(tree.name().to_owned()));
        }

        // The dispatcher resolves `~` in `Args`, but these send their words as typed.
        let forwarded = trees.commands().iter().find(|tree| {
            takes_position(tree)
                && runs(tree)
                    .any(|handler| matches!(handler, Handler::World(_) | Handler::Remote(_)))
        });
        if let Some(tree) = forwarded {
            return Err(CommandError::PositionForwarded(tree.name().to_owned()));
        }

        // A position's player counts for `.others` only beside a target.
        let untargeted = trees.commands().iter().find(|tree| {
            takes_position(tree) && tree.target() == open_shen_commands::TargetRule::None
        });
        if let Some(tree) = untargeted {
            return Err(CommandError::PositionWithoutTarget(tree.name().to_owned()));
        }

        let world_hashes = trees
            .commands()
            .iter()
            .filter(|tree| is_world(tree))
            .map(|tree| (tree.name().to_owned(), tree.flatten().hash()))
            .collect();

        Ok(Self { trees, world_hashes })
    }

    /// Adds the nodes plugins check outside any command, for `help` to list.
    pub fn declare(&mut self, nodes: &[DeclaredNode]) -> Result<(), CommandError> {
        for &DeclaredNode { plugin, node } in nodes {
            let parsed = PermissionNode::parse(node)
                .map_err(|error| CommandError::UnparsedDeclaredNode { plugin, node, error })?;
            self.trees
                .declare(parsed)
                .map_err(|error| CommandError::BadDeclaredNode { plugin, node, error })?;
        }

        Ok(())
    }

    pub fn trees(&self) -> &CommandTrees {
        &self.trees
    }

    /// A plugin's command by its name only, as another game routes it.
    pub fn world_command(&self, name: &str) -> Option<&CommandTree<Handler>> {
        self.trees
            .commands()
            .iter()
            .find(|tree| tree.name() == name && is_world(tree))
    }

    /// The hash a `CustomOp` for `name` carries, so the target can tell another build's tree.
    pub fn tree_hash(&self, name: &str) -> u64 {
        self.world_hashes.get(name).copied().unwrap_or(0)
    }
}

/// The registry the game runs now. A server plugin reload swaps in one rebuilt with its commands.
pub struct LiveCommands {
    current: RwLock<Arc<CommandRegistry>>,
    changed: watch::Sender<u64>,
    /// Every command but the server plugins', which a rebuild starts from.
    base: Vec<CommandDef<Handler>>,
    declared: Vec<DeclaredNode>,
}

impl LiveCommands {
    pub fn new(
        registry: CommandRegistry,
        base: Vec<CommandDef<Handler>>,
        declared: Vec<DeclaredNode>,
    ) -> Self {
        Self {
            current: RwLock::new(Arc::new(registry)),
            changed: watch::Sender::new(0),
            base,
            declared,
        }
    }

    pub fn get(&self) -> Arc<CommandRegistry> {
        Arc::clone(&self.current.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Changes after every rebuild.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// Swaps in the base commands plus what `extra` adds beside them. An error changes nothing.
    pub fn rebuild(
        &self,
        extra: impl FnOnce(&CommandRegistry) -> Vec<CommandDef<Handler>>,
    ) -> Result<(), CommandError> {
        let present = CommandRegistry::new(self.base.clone())?;
        let mut commands = self.base.clone();
        commands.extend(extra(&present));
        let mut registry = CommandRegistry::new(commands)?;
        registry.declare(&self.declared)?;

        *self.current.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(registry);
        self.changed.send_modify(|count| *count += 1);

        Ok(())
    }
}

/// Every path of the command on one line: `a | b`.
pub(crate) fn one_line_usage<H>(tree: &CommandTree<H>) -> String {
    let lines: Vec<String> = tree.usage().iter().map(Text::to_plain).collect();

    lines.join(" | ")
}

fn runs(tree: &CommandTree<Handler>) -> impl Iterator<Item = &Handler> {
    tree.nodes()
        .iter()
        .filter_map(|node| node.run)
        .map(|run| tree.run(run))
}

fn takes_position(tree: &CommandTree<Handler>) -> bool {
    tree.nodes().iter().any(|node| {
        matches!(
            node.kind,
            NodeKind::Argument { ty: ArgType::Position | ArgType::Location, .. }
        )
    })
}

/// A plugin's command, which the target's world runs.
pub(super) fn is_world(tree: &CommandTree<Handler>) -> bool {
    runs(tree).any(|handler| match handler {
        Handler::World(_) => true,
        #[cfg(feature = "plugins")]
        Handler::Plugin(command) => command.targeted,
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{Args, Failure, Reply, TargetRule as TreeRule, arg, command, player};
    use open_shen_ecs::prelude::{Entity, World};

    use super::*;
    use crate::runtime::RuntimeEnv;

    fn snow(_: &mut World, _: Entity, _: &Args) -> Result<Reply, Failure> {
        Ok(Reply::success("It snows."))
    }

    fn snow_command() -> CommandDef<Handler> {
        command("snow", "command.snow")
            .target(TreeRule::Online)
            .then(player().runs(Handler::World(snow)))
    }

    #[test]
    fn a_world_command_without_a_target_fails_the_build() {
        let rain = command("rain", "command.rain").runs(Handler::World(snow));

        let built = CommandRegistry::new(vec![rain]);

        let refused = CommandError::WorldNeedsTarget("rain".to_owned());
        assert_eq!(built.err(), Some(refused));
    }

    fn here(_: &RuntimeEnv, _: Args) -> Result<Reply, Failure> {
        Ok(Reply::success("It is here."))
    }

    #[test]
    fn a_position_under_a_handler_that_forwards_its_words_fails_the_build() {
        let rain = command("rain", "command.rain")
            .target(TreeRule::Online)
            .then(player().then(arg("at", ArgType::Location).runs(Handler::World(snow))));
        let hail = command("hail", "command.hail")
            .target(TreeRule::Online)
            .then(player().then(arg("at", ArgType::Position).runs(Handler::Remote(None))));

        let built = [rain, hail].map(|tree| CommandRegistry::new(vec![tree]).err());

        let refused =
            ["rain", "hail"].map(|name| Some(CommandError::PositionForwarded(name.to_owned())));
        assert_eq!(built, refused);
    }

    #[test]
    fn a_position_under_a_local_handler_with_a_target_builds() {
        let fog = command("fog", "command.fog")
            .target(TreeRule::Online)
            .then(player().then(arg("at", ArgType::Position).runs(Handler::Local(here))));

        assert!(CommandRegistry::new(vec![fog]).is_ok());
    }

    #[test]
    fn a_position_in_a_command_without_a_target_fails_the_build() {
        let fog = command("fog", "command.fog")
            .then(arg("at", ArgType::Position).runs(Handler::Local(here)));

        let built = CommandRegistry::new(vec![fog]);

        let refused = CommandError::PositionWithoutTarget("fog".to_owned());
        assert_eq!(built.err(), Some(refused));
    }

    #[test]
    fn a_world_command_is_found_by_name_and_hashed_for_its_op() {
        let give = crate::commands::player::give::give();
        let registry = CommandRegistry::new(vec![snow_command(), give]).unwrap();

        let snow = registry.world_command("snow").unwrap();

        assert_eq!(registry.tree_hash("snow"), snow.flatten().hash());
        assert!(registry.world_command("give").is_none());
        assert!(registry.world_command("SNOW").is_none());
        assert_eq!(registry.tree_hash("give"), 0);
    }
}
