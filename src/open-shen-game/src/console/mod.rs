//! Admin commands: specs, the registry, argument parsing and the region's command table.

pub mod args;
pub mod registry;
pub mod remote;

use open_shen_ecs::prelude::{Entity, World};

pub use registry::{CommandError, CommandRegistry};

pub struct CommandSpec {
    /// `[a-z0-9_-]`, unique across every name and alias.
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    /// `"give <item_id> [count]"`
    pub usage: &'static str,
    pub summary: &'static str,
    /// A `PermissionNode`, checked when the registry is built.
    pub node: &'static str,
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
    /// A builder command: args travel raw as `AdminOp::Custom` and run on the target's world.
    Custom(CustomExec),
    /// Answered by the frontend itself.
    Builtin(Builtin),
}

pub type CustomExec = fn(&mut World, Entity, &[String]) -> Result<Vec<String>, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Help,
    Target,
}
