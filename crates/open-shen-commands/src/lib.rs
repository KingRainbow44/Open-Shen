//! Command trees: parsing, completion, usage, styled replies and the line path, with no I/O.

pub mod arg;
pub mod error;
pub mod parse;
pub mod reader;
pub mod registry;
pub mod render;
pub mod text;
pub mod tree;

#[cfg(test)]
mod testing;

pub use arg::args::Args;
pub use arg::lookup::{Candidate, Lookup, LookupCx, LookupKey, Resolved};
pub use arg::player::{Caller, OnlinePlayer, PlayerSpec, Players};
pub use arg::position::{Axis, Origin, Position, Unresolved};
pub use arg::{ArgType, ArgValue};
pub use error::{ErrorKind, Expectation, Failure, FailureKind, ParseError};
pub use parse::line::{Denied, Dispatch, LineOutcome, denied};
pub use parse::{Context, Parsed, TargetSource};
pub use registry::help::HelpLayout;
pub use registry::suggest::{Suggestion, Suggestions};
pub use registry::{Builtin, CommandRegistry, Found, RegistryError, Rejected};
pub use text::{Reply, Span, Status, Style, Text};
pub use tree::wire::{FlatNode, FlatTree, MAX_DEPTH, MAX_NODES, WireError};
pub use tree::{
    CommandDef, CommandTree, NamedParam, Node, NodeDef, NodeId, NodeKind, ParamDef, RAW_WORDS,
    RunId, TargetRule, arg, command, legacy, literal, param, player,
};
