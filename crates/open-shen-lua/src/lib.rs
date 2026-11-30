//! Sandboxed Lua 5.4 for scene, group, gadget and quest scripts.

mod cache;
mod config;
mod context;
mod error;
mod extract;
mod inline;
mod sandbox;
mod vm;

pub use mlua;

pub use cache::{CompiledScript, ScriptCache};
pub use config::group::{
    BossChestConfig, CrucibleConfig, Explore, FlowGadgetScript, FlowPlatform, GROUP_IO_TYPE_FLOW,
    GadgetScript, GroupMonsterPool, GroupScript, InitConfig, MOVING_PLATFORM_USE_CONFIG,
    MonsterPoolScript, MonsterScript, NpcScript, PointScript, RegionScript, SubFlowType,
    SuiteDiskScript, SuiteScript, TriggerScript, VariableScript, WorktopConfig,
};
pub use config::scene::{
    BlockGroupEntry, BlockScript, DummyPointScript, Replaceable, SceneScript, VisionTypeMutex,
};
pub use context::{ContextFields, HOST_KEY, ScriptEvent, context_table, host};
pub use error::LuaError;
pub use extract::TableReader;
pub use sandbox::{ConstTable, SandboxSpec, UNKNOWN_CONSTANT};
pub use vm::{
    CallArg, ChunkKey, ENVS_REGISTRY, Vm, VmLimits, group_script_in_call, load_group_chunk,
    load_group_chunk_at, run_chunk_in_call,
};
