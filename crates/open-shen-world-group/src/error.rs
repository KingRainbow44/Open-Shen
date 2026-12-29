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
    #[error("group {0} is not a flow group")]
    NotFlow(GroupId),
    #[error("group {0} is not a world quest flow group")]
    NotWorldQuestFlow(GroupId),
    #[error("group {group} is already in flow suite {suite}")]
    SameFlowSuite { group: GroupId, suite: u32 },
    #[error("group {0} has random suites or no end suite, so it cannot go back")]
    NoGoingBack(GroupId),
    #[error("group {group} is already in suite {suite}")]
    SameSuite { group: GroupId, suite: u32 },
    #[error("group {0} has random suites, so it goes to none by index")]
    RandomSuites(GroupId),
    #[error("group {group}: variable {name} is not declared")]
    NoSuchVariable { group: GroupId, name: String },
    #[error("group {group}: variable {name} already exists")]
    VariableExists { group: GroupId, name: String },
    #[error("group {group}: temp value {name} would shadow a declared variable")]
    TempShadowsVariable { group: GroupId, name: String },
    #[error("group {group}: temp value {name} was never set")]
    NoSuchTempValue { group: GroupId, name: String },
    #[error("group {group}: no trigger {name} in the script")]
    NoSuchTrigger { group: GroupId, name: String },
    #[error("group {group}: trigger {name} is already added")]
    TriggerExists { group: GroupId, name: String },
    #[error("group {0}: time axis points must start above 0 and never decrease")]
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
    #[error("group {group} config {config} is a dead one-off")]
    OneoffDead { group: GroupId, config: ConfigId },
    #[error("group {group} config {config} is already a member")]
    MemberExists { group: GroupId, config: ConfigId },
    #[error("no pattern group script {0}")]
    NoPatternScript(u32),
    #[error("{0:?} has 9999 live pattern groups")]
    PatternIdsExhausted(Entity),
    #[error("parent quest {parent_quest} already owns a pattern {pattern_id} group here")]
    PatternGroupExists { parent_quest: u32, pattern_id: u32 },
    #[error("{0:?} is not a group entity")]
    NotAGroup(Entity),
    #[error("{0:?} already runs monster tide {1}")]
    TideExists(Entity, u32),
    #[error("no monster pool {0}")]
    NoMonsterPool(u32),
    #[error("a pool tide of {needed} alive found {found} free points")]
    PoolTooSmall { needed: u32, found: usize },
    #[error(transparent)]
    Timer(#[from] TimerError),
    #[error(transparent)]
    Persist(#[from] PersistError),
}
