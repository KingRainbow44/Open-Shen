pub(crate) mod context;
pub(crate) mod sandbox;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};

use mlua::{Function, HookTriggers, IntoLua, Lua, Table, Value, Variadic, VmState};
use open_shen_types::{BlockId, GroupId, MainQuestId, SceneId};
use serde::Deserialize;
use tracing::warn;

use crate::cache::ScriptCache;
use crate::config::extract::TableReader;
use crate::config::group::{GroupScript, MonsterPoolScript, extract_group, extract_pools};
use crate::config::scene::{
    BlockScript, DummyPointScript, SceneScript, VisionTypeMutex, extract_block,
    extract_dummy_points, extract_replacements, extract_scene, extract_vision_type_mutex,
};
use crate::error::{BudgetExhausted, Failure, LuaError, classify};
use crate::vm::context::{ContextFields, ScriptEvent, context_table, event_table};
use crate::vm::sandbox::SandboxSpec;

/// `[game.lua]`.
///
/// A zero `memory_bytes` is mlua's no limit, zero instructions fails every call.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default)]
pub struct VmLimits {
    pub memory_bytes: usize,
    pub instructions_per_call: u64,
}

impl Default for VmLimits {
    fn default() -> Self {
        Self {
            memory_bytes: 64 << 20,
            instructions_per_call: 5_000_000,
        }
    }
}

/// One argument after the context in a gadget controller or ability call.
#[derive(Clone, Debug, PartialEq)]
pub enum CallArg {
    Int(i64),
    Bool(bool),
    /// An ability call's evaluated param.
    Float(f32),
    /// An ability call's named params.
    Table(BTreeMap<String, f32>),
}

impl IntoLua for CallArg {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        Ok(match self {
            Self::Int(value) => Value::Integer(value),
            Self::Bool(value) => Value::Boolean(value),
            Self::Float(value) => Value::Number(value.into()),
            Self::Table(values) => Value::Table(lua.create_table_from(values)?),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ChunkKey {
    Group(GroupId),
    Gadget(String),
    Monster(String),
    QuestShare(MainQuestId),
}

/// Name of the Lua registry table mirroring `envs`, keyed by `format!("{key:?}")`.
pub const ENVS_REGISTRY: &str = "open_shen.envs";

const HOOK_INTERVAL: u32 = 1000;

static ODD_RETURNS: AtomicU32 = AtomicU32::new(0);

struct LoadedChunk {
    path: String,
    env: Table,
    group: Option<Arc<GroupScript>>,
}

/// In the state's app data, so `load_group_chunk` can run a chunk holding only `&Lua`.
#[derive(Clone)]
struct ChunkLoader {
    cache: Arc<ScriptCache>,
    env_meta: Table,
    limits: VmLimits,
}

/// One per world task.
///
/// Every chunk runs in its own environment over one sandboxed state.
pub struct Vm {
    lua: Lua,
    cache: Arc<ScriptCache>,
    chunks: HashMap<ChunkKey, LoadedChunk>,
    loader: ChunkLoader,
    budget: Arc<AtomicI64>,
    limits: VmLimits,
    sandbox: SandboxSpec,
}

impl Vm {
    pub fn new(
        cache: Arc<ScriptCache>,
        sandbox: &SandboxSpec,
        limits: VmLimits,
    ) -> Result<Self, LuaError> {
        let budget = Arc::new(AtomicI64::new(0));
        let build = || -> mlua::Result<(Lua, Table)> {
            let lua = sandbox::new_state(sandbox)?;
            let env_meta = lua.create_table()?;
            env_meta.raw_set("__index", lua.globals())?;
            env_meta.raw_set("__metatable", false)?;
            lua.set_named_registry_value(ENVS_REGISTRY, lua.create_table()?)?;
            let hook_budget = budget.clone();
            let triggers = HookTriggers::new().every_nth_instruction(HOOK_INTERVAL);
            lua.set_hook(triggers, move |_, _| {
                let step = i64::from(HOOK_INTERVAL);
                if hook_budget.fetch_sub(step, Ordering::Relaxed) - step < 0 {
                    return Err(mlua::Error::external(BudgetExhausted));
                }

                Ok(VmState::Continue)
            })?;

            sandbox::guard_protected_calls(&lua, budget.clone())?;
            lua.set_memory_limit(limits.memory_bytes)?;

            Ok((lua, env_meta))
        };

        let sandbox_error = |error: mlua::Error| LuaError::Runtime {
            path: "sandbox".into(),
            message: error.to_string(),
        };

        let (lua, env_meta) = build().map_err(sandbox_error)?;
        let loader = ChunkLoader { cache: cache.clone(), env_meta, limits };
        lua.set_app_data(loader.clone());
        let vm = Self {
            lua,
            cache,
            chunks: HashMap::new(),
            loader,
            budget,
            limits,
            sandbox: sandbox.clone(),
        };

        vm.seal_globals()?;

        Ok(vm)
    }

    /// Library, constant and installed tables turn read-only.
    ///
    /// Call after the last `install_global`.
    pub fn seal_globals(&self) -> Result<(), LuaError> {
        self.reset_budget();
        sandbox::seal_globals(&self.lua).map_err(|error| self.load_error(&error, "sandbox"))
    }

    /// Lands in the base table every environment reads through.
    ///
    /// Call before the first load.
    pub fn install_global(&self, name: &str, value: Value) -> Result<(), LuaError> {
        self.lua
            .globals()
            .raw_set(name, value)
            .map_err(|error| self.load_error(&error, &format!("global {name}")))
    }

    pub fn lua(&self) -> &Lua {
        &self.lua
    }

    /// A fresh `Vm` on the same cache, sandbox and limits.
    ///
    /// `install_global` values stay behind.
    pub fn fork(&self) -> Result<Self, LuaError> {
        Self::new(self.cache.clone(), &self.sandbox, self.limits)
    }

    pub fn load_scene(&mut self, scene: SceneId) -> Result<SceneScript, LuaError> {
        let path = format!("Scene/{scene}/scene{scene}.lua");
        let result = self
            .run(&path)
            .and_then(|env| extract_scene(scene, &TableReader::root(env, &path)));

        self.reported(&path, result)
    }

    /// Loads a scene's dummy points, none without a file.
    pub fn load_dummy_points(&mut self, scene: SceneId) -> Result<Vec<DummyPointScript>, LuaError> {
        let path = format!("Scene/{scene}/scene{scene}_dummy_points.lua");
        let result = match self.run(&path) {
            Err(LuaError::NotFound { .. }) => return Ok(Vec::new()),
            ran => ran.and_then(|env| extract_dummy_points(&TableReader::root(env, &path))),
        };

        self.reported(&path, result)
    }

    /// Loads a scene's vision type mutex table, an empty one without a file.
    pub fn load_vision_type_mutex(&mut self, scene: SceneId) -> Result<VisionTypeMutex, LuaError> {
        let path = format!("Scene/{scene}/scene{scene}_vision_type_mutex.lua");
        let result = match self.run(&path) {
            Err(LuaError::NotFound { .. }) => return Ok(VisionTypeMutex::new()),
            ran => ran.and_then(|env| extract_vision_type_mutex(&TableReader::root(env, &path))),
        };

        self.reported(&path, result)
    }

    /// A missing file is an unlogged `NotFound`: the startup load sums the pack's gaps itself.
    pub fn load_block(&mut self, scene: SceneId, block: BlockId) -> Result<BlockScript, LuaError> {
        let path = format!("Scene/{scene}/scene{scene}_block{block}.lua");
        let result = match self.run(&path) {
            Err(error @ LuaError::NotFound { .. }) => return Err(error),
            ran => ran.and_then(|env| extract_block(block, &TableReader::root(env, &path))),
        };

        self.reported(&path, result)
    }

    /// A failure is already logged once per path.
    ///
    /// Callers skip the group and carry on.
    pub fn load_group(
        &mut self,
        scene: SceneId,
        group: GroupId,
    ) -> Result<Arc<GroupScript>, LuaError> {
        let path = format!("Scene/{scene}/scene{scene}_group{group}.lua");
        self.load_group_at(group, &path)
    }

    /// `load_group` from a script outside the scene folders, as a pattern group's is.
    pub fn load_group_at(
        &mut self,
        group: GroupId,
        path: &str,
    ) -> Result<Arc<GroupScript>, LuaError> {
        let key = ChunkKey::Group(group);
        if let Some(script) = self.chunks.get(&key).and_then(|chunk| chunk.group.clone()) {
            return Ok(script);
        }
        let result = self.load_group_from(key, group, path);

        self.reported(path, result)
    }

    /// A lookup, not a load: the group script outside a call, under a fresh budget.
    pub fn group_script(
        &mut self,
        scene: SceneId,
        group: GroupId,
    ) -> Result<Arc<GroupScript>, LuaError> {
        self.reset_budget();
        group_script_in_call(&self.lua, scene, group)
    }

    fn load_group_from(
        &mut self,
        key: ChunkKey,
        group: GroupId,
        path: &str,
    ) -> Result<Arc<GroupScript>, LuaError> {
        let env = match registered_env(&self.lua, &key).map_err(|e| self.load_error(&e, path))? {
            Some(env) => env,
            None => self.run(path)?,
        };
        let script = group_script(&self.cache, group, path, env.clone())?;
        self.keep(key, path, env, Some(script.clone()))?;

        Ok(script)
    }

    /// `Scene/groups_replacement.lua`: each group id and the groups it replaces.
    pub fn load_replacements(&mut self) -> Result<Vec<(GroupId, Vec<GroupId>)>, LuaError> {
        let path = "Scene/groups_replacement.lua";
        let result = self
            .run(path)
            .and_then(|env| extract_replacements(&TableReader::root(env, path)));

        self.reported(path, result)
    }

    /// `Scene/<scene>/scene<scene>_monster.pool.lua`, the monster pools of pool tides.
    pub fn load_monster_pools(
        &mut self,
        scene: SceneId,
    ) -> Result<Vec<MonsterPoolScript>, LuaError> {
        let path = format!("Scene/{scene}/scene{scene}_monster.pool.lua");
        let result = self
            .run(&path)
            .and_then(|env| extract_pools(&TableReader::root(env, &path)));

        self.reported(&path, result)
    }

    /// Runs a chunk into a kept environment and returns a reader over it.
    pub fn load_chunk(&mut self, key: ChunkKey, path: &str) -> Result<TableReader, LuaError> {
        if let Some(chunk) = self.chunks.get(&key) {
            return Ok(TableReader::root(chunk.env.clone(), &chunk.path));
        }
        let result = self.run(path).and_then(|env| {
            self.keep(key, path, env.clone(), None)?;
            Ok(TableReader::root(env, path))
        });

        self.reported(path, result)
    }

    /// Runs a chunk into a fresh environment replacing the kept one, as gadget controllers need.
    ///
    /// A missing file is an unlogged `NotFound`: the pack leaves broken controllers out.
    pub fn reload_chunk(&mut self, key: ChunkKey, path: &str) -> Result<(), LuaError> {
        match self.run(path) {
            Err(error @ LuaError::NotFound { .. }) => Err(error),
            ran => {
                let result = ran.and_then(|env| self.keep(key, path, env, None));
                self.reported(path, result)
            }
        }
    }

    pub fn unload(&mut self, key: &ChunkKey) {
        if self.chunks.remove(key).is_none() {
            return;
        }

        let unset = self
            .lua
            .named_registry_value::<Table>(ENVS_REGISTRY)
            .and_then(|envs| envs.raw_set(format!("{key:?}"), Value::Nil));
        if let Err(error) = unset {
            warn!("{key:?}: environment left in {ENVS_REGISTRY}: {error}");
        }
    }

    pub fn is_loaded(&self, key: &ChunkKey) -> bool {
        self.chunks.contains_key(key)
    }

    pub fn has_function(&self, key: &ChunkKey, name: &str) -> bool {
        self.chunks
            .get(key)
            .is_some_and(|chunk| matches!(chunk.env.raw_get::<Value>(name), Ok(Value::Function(_))))
    }

    pub fn condition<C: 'static>(
        &mut self,
        key: &ChunkKey,
        function: &str,
        host: &mut C,
        context: &ContextFields,
        event: &ScriptEvent,
    ) -> Result<bool, LuaError> {
        let value = self.call(key, function, host, context, Args::Event(event))?;
        Ok(!matches!(value, Value::Nil | Value::Boolean(false)))
    }

    pub fn action<C: 'static>(
        &mut self,
        key: &ChunkKey,
        function: &str,
        host: &mut C,
        context: &ContextFields,
        event: &ScriptEvent,
    ) -> Result<i64, LuaError> {
        let value = self.call(key, function, host, context, Args::Event(event))?;
        Ok(integer_return(key, function, value))
    }

    /// Calls `function(context, args...)`, the gadget controller shape.
    ///
    /// Returns read as `action`'s.
    pub fn call_with_args<C: 'static>(
        &mut self,
        key: &ChunkKey,
        function: &str,
        host: &mut C,
        context: &ContextFields,
        args: &[CallArg],
    ) -> Result<i64, LuaError> {
        let value = self.call(key, function, host, context, Args::Values(args))?;
        Ok(integer_return(key, function, value))
    }

    /// Global `lib.<name>` under a fresh budget, called by `run` with the context table.
    pub fn call_lib<C: 'static, R>(
        &mut self,
        lib: &str,
        name: &str,
        host: &mut C,
        context: &ContextFields,
        run: impl FnOnce(&Lua, Function, Table) -> mlua::Result<R>,
    ) -> Result<R, LuaError> {
        let path = format!("{lib}.{name}");
        let globals = self.lua.globals().raw_get::<Table>(lib);
        // Not raw: `seal_globals` moved the lib's functions behind its `__index`.
        let function = globals.and_then(|lib| lib.get::<Value>(name));
        let Ok(Value::Function(function)) = function else {
            return Err(LuaError::NotFound { path });
        };

        self.reset_budget();
        let lua = &self.lua;
        let result = lua.scope(|scope| {
            let host = scope.create_any_userdata_ref_mut(host)?;
            let context = context_table(lua, context, host)?;
            run(lua, function, context)
        });

        result.map_err(|error| match classify(&error) {
            Failure::Budget => LuaError::Runtime { path, message: BudgetExhausted.to_string() },
            Failure::Memory => LuaError::Memory { limit: self.limits.memory_bytes },
            Failure::Syntax(message) | Failure::Other(message) => {
                LuaError::Runtime { path, message }
            }
        })
    }

    fn call<C: 'static>(
        &mut self,
        key: &ChunkKey,
        function: &str,
        host: &mut C,
        context: &ContextFields,
        args: Args<'_>,
    ) -> Result<Value, LuaError> {
        let chunk = self
            .chunks
            .get(key)
            .ok_or_else(|| LuaError::NotLoaded(key.clone()))?;
        let Ok(Value::Function(body)) = chunk.env.raw_get::<Value>(function) else {
            return Err(LuaError::MissingFunction {
                key: key.clone(),
                function: function.to_owned(),
            });
        };

        self.reset_budget();
        let lua = &self.lua;
        let result = lua.scope(|scope| {
            let host = scope.create_any_userdata_ref_mut(host)?;
            let context = context_table(lua, context, host)?;
            match args {
                Args::Event(event) => body.call::<Value>((context, event_table(lua, event)?)),
                Args::Values(values) => {
                    body.call::<Value>((context, Variadic::from_iter(values.iter().cloned())))
                }
            }
        });

        result.map_err(|error| match classify(&error) {
            Failure::Budget => LuaError::Budget {
                key: key.clone(),
                function: function.to_owned(),
                budget: self.limits.instructions_per_call,
            },
            Failure::Memory => LuaError::Memory { limit: self.limits.memory_bytes },
            Failure::Syntax(message) | Failure::Other(message) => LuaError::Call {
                key: key.clone(),
                function: function.to_owned(),
                message: self.relocate(&chunk.path, message),
            },
        })
    }

    /// Runs a chunk into a fresh environment under a fresh budget.
    fn run(&mut self, path: &str) -> Result<Table, LuaError> {
        self.reset_budget();
        run_chunk(&self.lua, &self.loader, path)
    }

    /// Kept environments are mirrored in the registry for `ScriptLib` bindings holding `&Lua`.
    fn keep(
        &mut self,
        key: ChunkKey,
        path: &str,
        env: Table,
        group: Option<Arc<GroupScript>>,
    ) -> Result<(), LuaError> {
        self.lua
            .named_registry_value::<Table>(ENVS_REGISTRY)
            .and_then(|envs| envs.raw_set(format!("{key:?}"), env.clone()))
            .map_err(|error| self.load_error(&error, path))?;
        let chunk = LoadedChunk { path: path.to_owned(), env, group };
        self.chunks.insert(key, chunk);

        Ok(())
    }

    fn reset_budget(&self) {
        let budget = i64::try_from(self.limits.instructions_per_call).unwrap_or(i64::MAX);
        self.budget.store(budget, Ordering::Relaxed);
    }

    fn load_error(&self, error: &mlua::Error, path: &str) -> LuaError {
        self.loader.load_error(error, path)
    }

    fn relocate(&self, path: &str, message: String) -> String {
        self.loader.relocate(path, message)
    }

    fn reported<T>(&self, path: &str, result: Result<T, LuaError>) -> Result<T, LuaError> {
        if let Err(error) = &result {
            self.cache.report(path, error);
        }

        result
    }

    pub fn used_memory(&self) -> usize {
        self.lua.used_memory()
    }
}

/// A fresh, unkept environment for `path` from a binding holding `&Lua`, in the call's budget.
///
/// A missing file is an unlogged `NotFound`, as for `Vm::reload_chunk`.
pub fn run_chunk_in_call(lua: &Lua, key: &ChunkKey, path: &str) -> Result<Table, LuaError> {
    let Some(loader) = lua
        .app_data_ref::<ChunkLoader>()
        .map(|loader| loader.clone())
    else {
        return Err(LuaError::NotLoaded(key.clone()));
    };

    let result = run_chunk(lua, &loader, path);
    if let Err(error) = &result
        && !matches!(error, LuaError::NotFound { .. })
    {
        loader.cache.report(path, error);
    }

    result
}

/// A group chunk run from a binding holding `&Lua`, in the call's budget.
///
/// `load_group` adopts it.
pub fn load_group_chunk(
    lua: &Lua,
    scene: SceneId,
    group: GroupId,
) -> Result<Arc<GroupScript>, LuaError> {
    let path = format!("Scene/{scene}/scene{scene}_group{group}.lua");
    load_group_chunk_at(lua, group, &path)
}

/// `load_group_chunk` from a script outside the scene folders.
///
/// `load_group_at` adopts it.
pub fn load_group_chunk_at(
    lua: &Lua,
    group: GroupId,
    path: &str,
) -> Result<Arc<GroupScript>, LuaError> {
    let key = ChunkKey::Group(group);
    let Some(loader) = lua
        .app_data_ref::<ChunkLoader>()
        .map(|loader| loader.clone())
    else {
        return Err(LuaError::NotLoaded(key));
    };

    let result = registered_env(lua, &key)
        .map_err(|error| loader.load_error(&error, path))
        .and_then(|env| match env {
            Some(env) => Ok(env),
            None => {
                let env = run_chunk(lua, &loader, path)?;
                lua.named_registry_value::<Table>(ENVS_REGISTRY)
                    .and_then(|envs| envs.raw_set(format!("{key:?}"), env.clone()))
                    .map_err(|error| loader.load_error(&error, path))?;

                Ok(env)
            }
        })
        .and_then(|env| group_script(&loader.cache, group, path, env));
    if let Err(error) = &result {
        loader.cache.report(path, error);
    }

    result
}

/// The cache's struct, else one from a fresh env nobody keeps, in the call's budget.
///
/// A fresh struct is cached afterwards.
pub fn group_script_in_call(
    lua: &Lua,
    scene: SceneId,
    group: GroupId,
) -> Result<Arc<GroupScript>, LuaError> {
    let path = format!("Scene/{scene}/scene{scene}_group{group}.lua");
    let Some(loader) = lua
        .app_data_ref::<ChunkLoader>()
        .map(|loader| loader.clone())
    else {
        return Err(LuaError::NotLoaded(ChunkKey::Group(group)));
    };

    if let Some(script) = loader.cache.group(&path) {
        return Ok(script);
    }

    let result = run_chunk(lua, &loader, &path)
        .and_then(|env| group_script(&loader.cache, group, &path, env));
    if let Err(error) = &result {
        loader.cache.report(&path, error);
    }

    result
}

/// The cache's struct, else one extracted from `env` and cached: idle structs get evicted.
fn group_script(
    cache: &ScriptCache,
    group: GroupId,
    path: &str,
    env: Table,
) -> Result<Arc<GroupScript>, LuaError> {
    if let Some(script) = cache.group(path) {
        return Ok(script);
    }

    let script = Arc::new(extract_group(group, &TableReader::root(env, path))?);
    cache.set_group(path, script.clone());

    Ok(script)
}

fn registered_env(lua: &Lua, key: &ChunkKey) -> mlua::Result<Option<Table>> {
    lua.named_registry_value::<Table>(ENVS_REGISTRY)?
        .raw_get(format!("{key:?}"))
}

/// Runs a chunk into a fresh environment.
///
/// The caller owns the budget.
fn run_chunk(lua: &Lua, loader: &ChunkLoader, path: &str) -> Result<Table, LuaError> {
    let script = loader.cache.get(path)?;
    let env =
        sandbox::new_env(lua, &loader.env_meta).map_err(|error| loader.load_error(&error, path))?;
    script
        .load(lua, &env)
        .and_then(|chunk| chunk.call::<()>(()))
        .map_err(|error| loader.load_error(&error, path))?;

    Ok(env)
}

impl ChunkLoader {
    /// A spent budget stays `Runtime` (human): a load has no function for `Budget` to name.
    fn load_error(&self, error: &mlua::Error, path: &str) -> LuaError {
        match classify(error) {
            Failure::Budget => LuaError::Runtime {
                path: path.to_owned(),
                message: format!(
                    "instruction budget of {} exhausted",
                    self.limits.instructions_per_call
                ),
            },
            Failure::Memory => LuaError::Memory { limit: self.limits.memory_bytes },
            Failure::Syntax(message) => LuaError::Syntax {
                path: path.to_owned(),
                message: self.relocate(path, message),
            },
            Failure::Other(message) => LuaError::Runtime {
                path: path.to_owned(),
                message: self.relocate(path, message),
            },
        }
    }

    /// Points a message's chunk lines at the inlined module they came from.
    fn relocate(&self, path: &str, message: String) -> String {
        match self.cache.get(path) {
            Ok(script) => script.lines.relocate(path, &message),
            Err(_) => message,
        }
    }
}

enum Args<'a> {
    Event(&'a ScriptEvent),
    Values(&'a [CallArg]),
}

/// Lua's own float to integer conversion: `1.0` reads as 1, `1.5` and `2^63` do not convert.
fn integer_return(key: &ChunkKey, function: &str, value: Value) -> i64 {
    const LIMIT: f64 = 9_223_372_036_854_775_808.0;
    match value {
        Value::Nil => 0,
        Value::Integer(value) => value,
        Value::Number(value) if value.fract() == 0.0 && (-LIMIT..LIMIT).contains(&value) => {
            value as i64
        }
        other => {
            let count = ODD_RETURNS.fetch_add(1, Ordering::Relaxed) + 1;
            if count == 1 || count.is_power_of_two() {
                warn!(
                    "{key:?}: {function} returned a {}, read as 0 ({count} so far)",
                    other.type_name()
                );
            }

            0
        }
    }
}

#[cfg(test)]
pub(crate) fn test_vm(files: &[(&str, &str)]) -> Vm {
    test_vm_with(files, VmLimits::default())
}

#[cfg(test)]
fn test_vm_with(files: &[(&str, &str)], limits: VmLimits) -> Vm {
    use crate::vm::sandbox::ConstTable;

    let sources = files
        .iter()
        .map(|(path, source)| (path.to_string(), source.as_bytes().to_vec()));
    let cache = Arc::new(ScriptCache::compile(sources));
    let spec = SandboxSpec {
        constants: vec![
            ConstTable {
                name: "EventType",
                members: &[
                    ("EVENT_ANY_MONSTER_DIE", 1),
                    ("EVENT_ENTER_REGION", 4),
                    ("EVENT_GADGET_STATE_CHANGE", 7),
                ],
            },
            ConstTable {
                name: "GadgetState",
                members: &[("Default", 0), ("ChestLocked", 101)],
            },
            ConstTable {
                name: "RegionShape",
                members: &[("SPHERE", 1), ("CUBIC", 2), ("CYLINDER", 3), ("POLYGON", 4)],
            },
            ConstTable { name: "VisionLevelType", members: &[] },
        ],
    };

    Vm::new(cache, &spec, limits).unwrap()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use open_shen_types::Vec3;

    use super::*;

    const KEY: ChunkKey = ChunkKey::Group(GroupId(7));
    const PATH: &str = "Scene/1/scene1_group7.lua";

    fn group_vm(source: &str, limits: VmLimits) -> Vm {
        let mut vm = test_vm_with(&[(PATH, source)], limits);
        vm.load_group(SceneId(1), GroupId(7)).unwrap();

        vm
    }

    fn context() -> ContextFields {
        ContextFields { group_id: GroupId(7), ..ContextFields::default() }
    }

    fn act(vm: &mut Vm, function: &str, param1: i64) -> Result<i64, LuaError> {
        let event = ScriptEvent { param1, ..ScriptEvent::default() };
        vm.action(&KEY, function, &mut (), &context(), &event)
    }

    const BUDGET: VmLimits = VmLimits {
        memory_bytes: 64 << 20,
        instructions_per_call: 30_000,
    };

    const LOOPS: &str = "\
function action_spin(context, evt)
    if evt.param1 == 1 then
        while true do end
    end
    local total = 0
    for i = 1, 5000 do total = total + i end
    return 5
end

function action_count(context, evt)
    local total = 0
    for i = 1, 10000 do total = total + i end
    return total
end";

    #[test]
    fn a_vm_moves_into_a_world_task_and_the_cache_is_shared_between_them() {
        fn assert_send<T: Send>() {}
        fn assert_sync<T: Send + Sync>() {}
        assert_send::<Vm>();
        assert_sync::<ScriptCache>();
    }

    #[test]
    fn a_fork_shares_the_cache_and_knows_the_same_constants() {
        let source = "gadgets = { { config_id = 1, gadget_id = 2, pos = { x = 0, y = 0, z = 0 }, \
                      state = GadgetState.ChestLocked } }";
        let parent = test_vm(&[(PATH, source)]);
        parent
            .install_global("only_here", Value::Boolean(true))
            .unwrap();
        let mut fork = parent.fork().unwrap();
        let script = fork.load_group(SceneId(1), GroupId(7)).unwrap();
        assert_eq!(script.gadgets[0].state, Some(101));
        assert!(Arc::ptr_eq(&parent.cache, &fork.cache));
        assert!(matches!(
            fork.lua().globals().raw_get::<Value>("only_here"),
            Ok(Value::Nil)
        ));
    }

    #[test]
    fn a_lib_function_gets_the_context_and_its_args() {
        let mut vm = test_vm(&[]);
        let lua = vm.lua().clone();
        let lib = lua.create_table().unwrap();
        let add = lua.create_function(|_, (context, a, b): (Table, i64, i64)| {
            Ok(context.raw_get::<i64>("group_id")? + a + b)
        });
        lib.raw_set("Add", add.unwrap()).unwrap();
        vm.install_global("Lib", Value::Table(lib)).unwrap();

        let sum = vm.call_lib("Lib", "Add", &mut (), &context(), |_, add, context| {
            add.call::<i64>((context, 1, 2))
        });
        let gone = vm.call_lib("Lib", "Gone", &mut (), &context(), |_, _, _| Ok(()));

        assert_eq!(sum.unwrap(), 10);
        assert!(matches!(gone, Err(LuaError::NotFound { path }) if path == "Lib.Gone"));
    }

    #[test]
    fn a_sealed_lib_still_answers_call_lib() {
        let mut vm = test_vm(&[]);
        let lua = vm.lua().clone();
        let lib = lua.create_table().unwrap();
        let one = lua.create_function(|_, _: Table| Ok(1));
        lib.raw_set("One", one.unwrap()).unwrap();
        vm.install_global("Lib", Value::Table(lib)).unwrap();
        vm.seal_globals().unwrap();

        let called = vm.call_lib("Lib", "One", &mut (), &context(), |_, one, context| {
            one.call::<i64>(context)
        });

        assert_eq!(called.unwrap(), 1);
    }

    #[test]
    fn an_infinite_loop_stops_with_a_budget_error() {
        let mut vm = group_vm(LOOPS, BUDGET);
        let error = act(&mut vm, "action_spin", 1).err().unwrap();
        let LuaError::Budget { key, function, budget } = error else {
            panic!("{error}");
        };

        assert_eq!(
            (key, function.as_str(), budget),
            (KEY, "action_spin", 30_000)
        );
    }

    #[test]
    fn the_budget_resets_between_calls() {
        let mut vm = group_vm(LOOPS, BUDGET);
        for _ in 0..3 {
            assert_eq!(act(&mut vm, "action_count", 0).unwrap(), 50_005_000);
        }
    }

    #[test]
    fn a_function_that_ran_out_of_budget_runs_again_on_its_next_call() {
        let mut vm = group_vm(LOOPS, BUDGET);
        assert!(matches!(
            act(&mut vm, "action_spin", 1),
            Err(LuaError::Budget { .. })
        ));
        assert_eq!(act(&mut vm, "action_spin", 0).unwrap(), 5);
    }

    #[test]
    fn pcall_and_xpcall_do_not_catch_a_spent_budget() {
        let mut vm = group_vm(
            "local function spin() while true do end end\n\
             function action_pcall(context, evt)\n\
                 local n = 0\n\
                 while n < 200 do pcall(spin) n = n + 1 end\n\
                 return n\n\
             end\n\
             function action_xpcall(context, evt)\n\
                 local n = 0\n\
                 while n < 200 do xpcall(spin, function(e) return e end) n = n + 1 end\n\
                 return n\n\
             end\n\
             function action_caught(context, evt)\n\
                 local ok, message = pcall(error, 'boom', 0)\n\
                 local fine, value = pcall(function() return 5 end)\n\
                 if not ok and message == 'boom' and fine and value == 5 then return 1 end\n\
                 return 0\n\
             end",
            BUDGET,
        );
        for function in ["action_pcall", "action_xpcall"] {
            let result = act(&mut vm, function, 0);
            assert!(matches!(result, Err(LuaError::Budget { .. })), "{result:?}");
        }

        assert_eq!(act(&mut vm, "action_caught", 0).unwrap(), 1);
    }

    #[test]
    fn a_runaway_allocation_stops_with_a_memory_error() {
        let limits = VmLimits {
            memory_bytes: 4 << 20,
            instructions_per_call: 50_000_000,
        };

        let mut vm = group_vm(
            "function action_hoard(context, evt)\n\
                 hoard = {}\n\
                 for i = 1, 100000000 do hoard[i] = string.rep('x', 100) .. i end\n\
             end",
            limits,
        );
        let error = act(&mut vm, "action_hoard", 0).err().unwrap();
        assert!(
            matches!(error, LuaError::Memory { limit } if limit == 4 << 20),
            "{error}"
        );
        assert!(vm.used_memory() <= 4 << 20);
    }

    #[test]
    fn a_condition_returning_nil_is_false() {
        let mut vm = group_vm(
            "function condition_nil(context, evt) return nil end\n\
             function condition_zero(context, evt) return 0 end",
            VmLimits::default(),
        );
        let event = ScriptEvent::default();
        let nil = vm.condition(&KEY, "condition_nil", &mut (), &context(), &event);
        assert!(!nil.unwrap());
        let zero = vm.condition(&KEY, "condition_zero", &mut (), &context(), &event);
        assert!(zero.unwrap());
    }

    #[test]
    fn an_action_returning_nothing_is_zero() {
        let mut vm = group_vm(
            "function action_nothing(context, evt) end\n\
             function action_text(context, evt) return 'done' end",
            VmLimits::default(),
        );
        assert_eq!(act(&mut vm, "action_nothing", 0).unwrap(), 0);
        assert_eq!(act(&mut vm, "action_text", 0).unwrap(), 0);
    }

    #[test]
    fn an_action_returning_a_whole_float_reads_as_that_integer() {
        let mut vm = group_vm(
            "function action_one(context, evt) return 1.0 end\n\
             function action_half(context, evt) return 1.5 end\n\
             function action_huge(context, evt) return 2^63 end",
            VmLimits::default(),
        );
        assert_eq!(act(&mut vm, "action_one", 0).unwrap(), 1);
        assert_eq!(act(&mut vm, "action_half", 0).unwrap(), 0);
        assert_eq!(act(&mut vm, "action_huge", 0).unwrap(), 0);
    }

    static EIGHT_RUNS: AtomicU32 = AtomicU32::new(0);

    #[test]
    fn a_group_chunk_loaded_from_a_binding_runs_now_and_the_vm_adopts_it() {
        let mut vm = test_vm(&[
            (
                "Scene/1/scene1_group7.lua",
                "function action_call(context, evt) return LoadEight(context) end",
            ),
            (
                "Scene/1/scene1_group8.lua",
                "Ran()\nfunction Sum(a, b) return a + b end",
            ),
        ]);
        let ran = vm
            .lua()
            .create_function(|_, ()| {
                EIGHT_RUNS.fetch_add(1, Ordering::Relaxed);
                Ok(())
            })
            .unwrap();
        vm.install_global("Ran", Value::Function(ran)).unwrap();
        let load_eight = vm
            .lua()
            .create_function(|lua, _: Value| {
                load_group_chunk(lua, SceneId(1), GroupId(8)).map_err(mlua::Error::external)?;
                let env = registered_env(lua, &ChunkKey::Group(GroupId(8)))?.unwrap();
                env.get::<mlua::Function>("Sum")?.call::<i64>((1, 2))
            })
            .unwrap();
        vm.install_global("LoadEight", Value::Function(load_eight))
            .unwrap();
        vm.load_group(SceneId(1), GroupId(7)).unwrap();
        let event = ScriptEvent::default();
        let sum = vm.action(&KEY, "action_call", &mut (), &context(), &event);
        assert_eq!(sum.unwrap(), 3);

        vm.load_group(SceneId(1), GroupId(8)).unwrap();
        assert!(vm.has_function(&ChunkKey::Group(GroupId(8)), "Sum"));
        assert_eq!(EIGHT_RUNS.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn one_script_outside_the_scene_folders_loads_as_two_groups_with_their_own_state() {
        let path = "RandTask/pattern_40.lua";
        let source = "\
monsters = { { config_id = 1, monster_id = 2, pos = { x = 1, y = 2, z = 3 } } }
init_config = { suite = 1 }
suites = { { monsters = { 1 } } }
count = 0
function action_bump(context, evt) count = count + 1 return count end";
        let mut vm = test_vm(&[(path, source)]);
        let script = vm.load_group_at(GroupId(1), path).unwrap();
        vm.load_group_at(GroupId(2), path).unwrap();
        let in_call = vm
            .lua()
            .create_function(move |lua, ()| {
                load_group_chunk_at(lua, GroupId(3), path).map_err(mlua::Error::external)?;
                Ok(())
            })
            .unwrap();
        in_call.call::<()>(()).unwrap();
        vm.load_group_at(GroupId(3), path).unwrap();

        let event = ScriptEvent::default();
        let mut bump = |group| {
            let key = ChunkKey::Group(GroupId(group));
            vm.action(&key, "action_bump", &mut (), &context(), &event)
                .unwrap()
        };
        assert_eq!([bump(1), bump(1), bump(2), bump(3)], [1, 2, 1, 1]);
        assert_eq!(script.monsters[0].pos, Vec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn a_group_chunk_loaded_from_a_binding_hands_back_its_script_after_an_eviction() {
        let mut vm = test_vm(&[
            (
                "Scene/1/scene1_group7.lua",
                "function action_call(context, evt) return SuitesOfEight(context) end",
            ),
            (
                "Scene/1/scene1_group8.lua",
                "suites = { { rand_weight = 100 }, { rand_weight = 100 } }",
            ),
        ]);
        let suites_of_eight = vm
            .lua()
            .create_function(|lua, _: Value| {
                let script =
                    load_group_chunk(lua, SceneId(1), GroupId(8)).map_err(mlua::Error::external)?;
                Ok(script.suites.len())
            })
            .unwrap();
        vm.install_global("SuitesOfEight", Value::Function(suites_of_eight))
            .unwrap();
        vm.load_group(SceneId(1), GroupId(7)).unwrap();
        vm.load_group(SceneId(1), GroupId(8)).unwrap();
        vm.unload(&ChunkKey::Group(GroupId(8)));
        assert_eq!(vm.cache.evict_idle(Duration::ZERO, Instant::now()), 1);

        let event = ScriptEvent::default();
        let suites = vm.action(&KEY, "action_call", &mut (), &context(), &event);

        assert_eq!(suites.unwrap(), 2);
        assert!(vm.cache.group("Scene/1/scene1_group8.lua").is_some());
    }

    #[test]
    fn a_group_script_read_after_an_eviction_is_extracted_again_and_left_unkept() {
        let mut vm = test_vm(&[
            (
                "Scene/1/scene1_group7.lua",
                "function action_call(context, evt) return SuitesOfEight(context) end",
            ),
            (
                "Scene/1/scene1_group8.lua",
                "suites = { { rand_weight = 100 }, { rand_weight = 100 } }",
            ),
        ]);
        let suites_of_eight = vm
            .lua()
            .create_function(|lua, _: Value| {
                let script = group_script_in_call(lua, SceneId(1), GroupId(8))
                    .map_err(mlua::Error::external)?;
                assert!(registered_env(lua, &ChunkKey::Group(GroupId(8)))?.is_none());

                Ok(script.suites.len())
            })
            .unwrap();
        vm.install_global("SuitesOfEight", Value::Function(suites_of_eight))
            .unwrap();
        vm.load_group(SceneId(1), GroupId(7)).unwrap();
        let path = "Scene/1/scene1_group8.lua";
        vm.group_script(SceneId(1), GroupId(8)).unwrap();
        assert_eq!(vm.cache.evict_idle(Duration::ZERO, Instant::now()), 1);

        let outside = vm.group_script(SceneId(1), GroupId(8)).unwrap();
        assert_eq!(outside.suites.len(), 2);
        drop(outside);
        let eight = ChunkKey::Group(GroupId(8));
        assert!(!vm.chunks.contains_key(&eight));
        assert!(registered_env(vm.lua(), &eight).unwrap().is_none());
        assert_eq!(vm.cache.evict_idle(Duration::ZERO, Instant::now()), 1);

        let event = ScriptEvent::default();
        let inside = vm.action(&KEY, "action_call", &mut (), &context(), &event);

        assert_eq!(inside.unwrap(), 2);
        assert!(vm.cache.group(path).is_some());
    }

    const BUMP: &str = "count = 0\nfunction Bump(context) count = count + 1 return count end";

    #[test]
    fn reload_chunk_runs_the_chunk_again_into_a_fresh_environment() {
        let mut vm = test_vm(&[("Gadget/bump.lua", BUMP)]);
        let key = ChunkKey::Gadget("bump".into());
        for _ in 0..2 {
            vm.reload_chunk(key.clone(), "Gadget/bump.lua").unwrap();
            let bumped = vm.call_with_args(&key, "Bump", &mut (), &context(), &[]);
            assert_eq!(bumped.unwrap(), 1);
        }
    }

    #[test]
    fn a_chunk_run_from_a_binding_gets_a_fresh_environment_each_time() {
        let mut vm = test_vm(&[
            (
                PATH,
                "function action_call(context, evt) return Bumps(context) end",
            ),
            ("Gadget/bump.lua", BUMP),
        ]);
        let bumps = vm
            .lua()
            .create_function(|lua, _: Value| {
                let key = ChunkKey::Gadget("bump".into());
                let mut total = 0;
                for _ in 0..2 {
                    let env = run_chunk_in_call(lua, &key, "Gadget/bump.lua")
                        .map_err(mlua::Error::external)?;
                    total += env.get::<mlua::Function>("Bump")?.call::<i64>(())?;
                }

                assert!(registered_env(lua, &key)?.is_none());

                Ok(total)
            })
            .unwrap();
        vm.install_global("Bumps", Value::Function(bumps)).unwrap();
        vm.load_group(SceneId(1), GroupId(7)).unwrap();

        let event = ScriptEvent::default();
        let total = vm.action(&KEY, "action_call", &mut (), &context(), &event);
        assert_eq!(total.unwrap(), 2);
    }

    #[test]
    fn a_runtime_error_in_an_action_names_the_group_and_function() {
        let mut vm = group_vm(
            "function action_boom(context, evt)\n    error('boom')\nend",
            VmLimits::default(),
        );
        let error = act(&mut vm, "action_boom", 0).err().unwrap();
        assert!(matches!(error, LuaError::Call { .. }), "{error}");
        let message = error.to_string();
        assert!(
            message.starts_with("Group(GroupId(7)): action_boom: "),
            "{message}"
        );
        assert!(message.contains("scene1_group7.lua:2: boom"), "{message}");
        assert!(!message.contains('\n'), "{message}");
    }

    #[test]
    fn a_loaded_chunk_is_reachable_through_the_envs_registry_and_unload_removes_it() {
        let mut vm = test_vm(&[("Gadget/Lift.lua", "function OnTimer(context) return 3 end")]);
        let key = ChunkKey::Gadget("Lift".into());
        vm.load_chunk(key.clone(), "Gadget/Lift.lua").unwrap();
        let envs: Table = vm.lua().named_registry_value(ENVS_REGISTRY).unwrap();
        let env: Table = envs.get(format!("{key:?}")).unwrap();
        let on_timer: mlua::Function = env.get("OnTimer").unwrap();
        assert_eq!(on_timer.call::<i64>(()).unwrap(), 3);

        vm.unload(&key);
        assert!(!vm.is_loaded(&key));
        assert_eq!(envs.get::<Value>(format!("{key:?}")).unwrap(), Value::Nil);
    }

    #[test]
    fn a_call_with_args_passes_its_integers_after_the_context() {
        let mut vm = test_vm(&[(
            "Gadget/Lift.lua",
            "function OnClientExecuteReq(context, param1, param2, param3)\n\
                 return context.group_id * 1000 + param1 * 100 + param2 * 10 + param3\n\
             end\n\
             function OnTimer(context, now) return now end",
        )]);
        let key = ChunkKey::Gadget("Lift".into());
        vm.load_chunk(key.clone(), "Gadget/Lift.lua").unwrap();
        let args = [1, 2, 3].map(CallArg::Int);
        let three = vm.call_with_args(&key, "OnClientExecuteReq", &mut (), &context(), &args);
        assert_eq!(three.unwrap(), 7123);
        let one = vm.call_with_args(&key, "OnTimer", &mut (), &context(), &[CallArg::Int(42)]);
        assert_eq!(one.unwrap(), 42);
        let missing = vm.call_with_args(&key, "OnBeHurt", &mut (), &context(), &[]);
        assert!(matches!(missing, Err(LuaError::MissingFunction { .. })));
    }

    #[test]
    fn a_call_with_args_passes_a_bool_as_a_lua_boolean() {
        let mut vm = test_vm(&[(
            "Gadget/Torch.lua",
            "function OnBeHurt(context, element_type, strike_type, is_host)\n\
                 if is_host == true then return element_type end\n\
                 return -1\n\
             end",
        )]);
        let key = ChunkKey::Gadget("Torch".into());
        vm.load_chunk(key.clone(), "Gadget/Torch.lua").unwrap();
        let hurt = |vm: &mut Vm, is_host| {
            let args = [CallArg::Int(1), CallArg::Int(0), CallArg::Bool(is_host)];
            vm.call_with_args(&key, "OnBeHurt", &mut (), &context(), &args)
                .unwrap()
        };

        assert_eq!(hurt(&mut vm, true), 1);
        assert_eq!(hurt(&mut vm, false), -1);
    }

    #[test]
    fn unloading_a_group_removes_its_functions() {
        let mut vm = group_vm(
            "function action_one(context, evt) return 1 end",
            VmLimits::default(),
        );
        assert!(vm.has_function(&KEY, "action_one"));
        assert!(!vm.has_function(&KEY, "action_two"));
        vm.unload(&KEY);
        assert!(!vm.has_function(&KEY, "action_one"));
        assert!(matches!(
            act(&mut vm, "action_one", 0),
            Err(LuaError::NotLoaded(_))
        ));
    }
}
