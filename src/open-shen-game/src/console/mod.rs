//! Admin commands: specs, the registry, the shared line path, the executor and the frontends.

pub mod args;
#[cfg(feature = "feature-social")]
pub(crate) mod chat;
pub mod commands;
pub mod exec;
pub mod frontend;
pub(crate) mod handle;
pub mod registry;
pub mod remote;
pub(crate) mod serve;
pub mod stdin;

use std::sync::Arc;

use open_shen_ecs::prelude::{Entity, Resource, World};
use open_shen_transport::admin::AdminOp;

pub use handle::{ConsoleHandle, Executed, LineCall, TargetChange};
pub use registry::{CommandError, CommandRegistry};
pub use stdin::{run_stdin, serve_with_stdin};

use args::{ArgError, ArgReader, Names};

pub struct CommandSpec {
    /// `[a-z0-9_-]`, unique across every name and alias.
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    /// `"give <item_id> [count]"`
    pub usage: &'static str,
    pub summary: &'static str,
    /// A `PermissionNode`, checked when the registry is built; `None` only for a builtin.
    pub node: Option<&'static str>,
    pub target: TargetRule,
    pub kind: SpecKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetRule {
    /// Server-wide: list, announce.
    None,
    /// Any existing player; offline targets go through the offline queue.
    Player,
    /// The target must be online somewhere in the region.
    Online,
}

pub enum SpecKind {
    /// Parsed here into a stock op that `AdminRouter` sends wherever its owner is.
    Op(OpParser),
    /// A builder command: args travel raw as `AdminOp::Custom` and run on the target's world.
    Custom(CustomExec),
    /// Answered by the frontend itself.
    Builtin(Builtin),
}

pub type OpParser = fn(&mut ArgReader<'_>, &Names<'_>) -> Result<AdminOp, ArgError>;

pub type CustomExec = fn(&mut World, Entity, &[String]) -> Result<Vec<String>, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Help,
    Target,
}

/// The registry in every world, for the executor's custom commands.
#[derive(Resource, Clone)]
pub struct Commands(pub Arc<CommandRegistry>);
