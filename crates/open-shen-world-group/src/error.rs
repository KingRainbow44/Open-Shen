use open_shen_ecs::prelude::*;
use open_shen_lua::LuaError;
use open_shen_types::{ConfigId, GroupId, SceneId};

use crate::spawn::SpawnError;

#[derive(Debug, thiserror::Error)]
pub enum GroupError {
    #[error("group {0} has no script in scene {1}")]
    NoScript(GroupId, SceneId),
    #[error("group {0}: {1}")]
    Lua(GroupId, #[source] LuaError),
    #[error("script VM: {0}")]
    Vm(#[source] LuaError),
    #[error("no ScriptInputs in this world, scripts cannot run")]
    NoScriptInputs,
    #[error("the script VM is held by a running call")]
    LuaRunning,
    #[error("group {group}: suite {suite} does not exist")]
    NoSuchSuite { group: GroupId, suite: u32 },
    #[error("group {group}: variable {name} is not declared")]
    NoSuchVariable { group: GroupId, name: String },
    #[error("group {0}: time axis points must strictly increase")]
    AxisPoints(GroupId),
    #[error("group {0} is not loaded")]
    NotLoaded(GroupId),
    #[error("group {group} config {config}: {source}")]
    Spawn {
        group: GroupId,
        config: ConfigId,
        #[source]
        source: SpawnError,
    },
    #[error("group {group} has no config {config}")]
    NoSuchConfig { group: GroupId, config: ConfigId },
    #[error("{0:?} is not a group entity")]
    NotAGroup(Entity),
    #[error(transparent)]
    Timer(#[from] TimerError),
    #[error(transparent)]
    Persist(#[from] PersistError),
}
