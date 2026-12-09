//! Command trees: parsing, completion, usage, styled replies and the line path, with no I/O.

pub mod arg;
pub mod args;
pub mod error;
pub mod grant;
pub mod help;
pub mod line;
pub mod lookup;
mod named;
pub mod parse;
pub mod player;
pub mod reader;
pub mod registry;
pub mod render;
pub mod suggest;
pub mod text;
pub mod tree;
pub mod usage;
pub mod wire;

#[cfg(test)]
mod testing;

pub use arg::{ArgType, ArgValue};
pub use args::Args;
pub use error::{ErrorKind, Expectation, Failure, FailureKind, ParseError};
pub use line::{Denied, Dispatch, LineOutcome, run_line};
pub use lookup::{Candidate, Lookup, LookupCx, LookupKey, Resolved};
pub use parse::{Context, Parsed, TargetSource, parse};
pub use player::{Caller, OnlinePlayer, PlayerSpec, Players};
pub use registry::{Builtin, CommandRegistry, Found, RegistryError};
pub use suggest::{Suggestion, Suggestions, suggest};
pub use text::{Reply, Span, Status, Style, Text};
pub use tree::{
    CommandDef, CommandTree, NamedParam, Node, NodeDef, NodeId, NodeKind, RAW_WORDS, RunId,
    TargetRule, arg, command, legacy, literal, player,
};
pub use wire::{FlatNode, FlatTree, WireError};
