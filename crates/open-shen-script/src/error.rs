use std::sync::Arc;

use open_shen_types::{ConfigId, GroupId, ItemId, Uid};
use open_shen_world_group::GroupError;

/// A binding's failure.
///
/// Lua gets the return type's `Ret::failure`, never an error.
#[derive(Debug, thiserror::Error)]
pub enum ScriptError {
    #[error("no active group {0} in this scene")]
    NoGroup(GroupId),
    #[error("no entity with config id {config_id} in group {group_id}")]
    NoEntity {
        group_id: GroupId,
        config_id: ConfigId,
    },
    #[error("group {group_id} has no function {function}")]
    NoFunction { group_id: GroupId, function: String },
    #[error("player {0} is not in this world")]
    NoPlayer(Uid),
    #[error("item {0} is in no item table")]
    NoItem(ItemId),
    #[error("bad argument {name}: {message}")]
    BadArgument { name: &'static str, message: String },
    #[error("wrong arguments: {0}")]
    WrongArguments(String),
    #[error("call depth over {0}")]
    TooDeep(usize),
    #[error("the call has no context gadget")]
    NoContextGadget,
    #[error("the call has no context monster")]
    NoContextMonster,
    #[error("controller {0} has no loadable script")]
    NoController(Arc<str>),
    #[error("nested call: {0}")]
    Nested(String),
    /// A server plugin's function gave no answer, or answered an error.
    #[error("plugin: {0}")]
    Plugin(String),
    #[error(transparent)]
    Group(#[from] GroupError),
}
