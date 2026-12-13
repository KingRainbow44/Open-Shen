mod inline;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::num::NonZeroUsize;
use std::panic;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use mlua::chunk::ChunkMode;
use mlua::{Function, Lua, Table};
use tracing::{error, warn};

use crate::cache::inline::{LineMap, inline_requires};
use crate::config::group::GroupScript;
use crate::error::LuaError;

pub struct CompiledScript {
    pub path: String,
    /// `Function::dump(false)`: line info kept for error messages.
    bytecode: Box<[u8]>,
    pub(crate) lines: LineMap,
}

impl CompiledScript {
    /// Binary mode is safe only because the bytes come from our own compiler.
    pub(crate) fn load(&self, lua: &Lua, env: &Table) -> mlua::Result<Function> {
        lua.load(&*self.bytecode)
            .set_name(format!("@{}", self.path))
            .set_mode(ChunkMode::Binary)
            .set_environment(env.clone())
            .into_function()
    }
}

struct GroupEntry {
    group: Arc<GroupScript>,
    last_used: Instant,
}

/// Compiled chunks by pack-relative path, one per process, shared by every world task.
pub struct ScriptCache {
    scripts: HashMap<String, Result<Arc<CompiledScript>, CompileFailure>>,
    groups: Mutex<HashMap<String, GroupEntry>>,
    reported: Mutex<HashSet<String>>,
    memory_failures: AtomicU32,
}

impl ScriptCache {
    /// Blocking: compiles every script, keyed by its path under `Scripts/`.
    ///
    /// No file I/O.
    pub fn preload(sources: impl IntoIterator<Item = (String, Vec<u8>)>) -> Arc<Self> {
        Arc::new(Self::compile(sources))
    }

    pub(crate) fn compile(sources: impl IntoIterator<Item = (String, Vec<u8>)>) -> Self {
        let sources: HashMap<String, Vec<u8>> = sources
            .into_iter()
            .map(|(path, mut source)| {
                if source.starts_with(UTF8_BOM) {
                    source.drain(..UTF8_BOM.len());
                }

                (path, source)
            })
            .collect();
        let mut scripts = HashMap::new();
        let mut reported = HashSet::new();
        for (path, entry) in compile_all(&sources) {
            if let Err(failure) = &entry {
                error!("{}", failure.error(&path));
                reported.insert(path.clone());
            }
            scripts.insert(path, entry);
        }

        Self {
            scripts,
            groups: Mutex::new(HashMap::new()),
            reported: Mutex::new(reported),
            memory_failures: AtomicU32::new(0),
        }
    }

    /// Never touches the disk: an unseen path is `NotFound`, a failed compile its cached error.
    pub fn get(&self, path: &str) -> Result<Arc<CompiledScript>, LuaError> {
        match self.scripts.get(path) {
            Some(Ok(script)) => Ok(script.clone()),
            Some(Err(failure)) => Err(failure.error(path)),
            None => Err(LuaError::NotFound { path: path.to_owned() }),
        }
    }

    /// Extracted group struct, shared by every world that loads the group.
    pub fn group(&self, path: &str) -> Option<Arc<GroupScript>> {
        self.group_at(path, Instant::now())
    }

    fn group_at(&self, path: &str, now: Instant) -> Option<Arc<GroupScript>> {
        let mut groups = self.groups.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = groups.get_mut(path)?;
        entry.last_used = now;

        Some(entry.group.clone())
    }

    pub fn set_group(&self, path: &str, group: Arc<GroupScript>) {
        let entry = GroupEntry { group, last_used: Instant::now() };
        let mut groups = self.groups.lock().unwrap_or_else(PoisonError::into_inner);
        groups.insert(path.to_owned(), entry);
    }

    /// Drops group structs no `Vm` holds and none fetched for `idle`, keeping the bytecode.
    pub fn evict_idle(&self, idle: Duration, now: Instant) -> usize {
        let mut groups = self.groups.lock().unwrap_or_else(PoisonError::into_inner);
        let before = groups.len();
        groups.retain(|_, entry| {
            Arc::strong_count(&entry.group) > 1
                || now.saturating_duration_since(entry.last_used) < idle
        });

        before - groups.len()
    }

    /// Logs a script's failure once per path.
    ///
    /// Memory failures depend on the `Vm`, so throttled.
    pub(crate) fn report(&self, path: &str, failure: &LuaError) {
        if let LuaError::Memory { .. } = failure {
            let count = self.memory_failures.fetch_add(1, Ordering::Relaxed) + 1;
            if count == 1 || count.is_power_of_two() {
                error!("{path}: {failure} ({count} memory failures so far)");
            }
            return;
        }

        let mut reported = self.reported.lock().unwrap_or_else(PoisonError::into_inner);
        if reported.insert(path.to_owned()) {
            error!("{failure}");
        }
    }
}

const UTF8_BOM: &[u8] = b"\xef\xbb\xbf";

/// Modules are inlined into their requirers and never expanded themselves.
const COMMON_DIR: &str = "Common/";

enum CompileFailure {
    Syntax(String),
    Require(String),
}

impl CompileFailure {
    fn error(&self, path: &str) -> LuaError {
        let path = path.to_owned();
        match self {
            Self::Syntax(message) => LuaError::Syntax { path, message: message.clone() },
            Self::Require(message) => LuaError::Runtime { path, message: message.clone() },
        }
    }
}

type Compiled = (String, Result<Arc<CompiledScript>, CompileFailure>);

/// One compiler state per thread, this one included, each taking the next unclaimed path.
fn compile_all(sources: &HashMap<String, Vec<u8>>) -> Vec<Compiled> {
    let paths: Vec<&String> = sources.keys().collect();
    let next = AtomicUsize::new(0);
    let workers = thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .min(paths.len())
        .max(1);
    let (paths, next) = (&paths, &next);
    let drain = move || {
        let lua = Lua::new();
        let mut compiled = Vec::new();
        while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
            let entry = compile_one(&lua, path, &sources[*path], sources);
            compiled.push(((*path).clone(), entry.map(Arc::new)));
        }

        compiled
    };

    thread::scope(|scope| {
        let mut handles = Vec::new();
        for _ in 1..workers {
            match thread::Builder::new().spawn_scoped(scope, drain) {
                Ok(handle) => handles.push(handle),
                Err(error) => {
                    warn!(
                        "script compile runs on {} threads: {error}",
                        handles.len() + 1
                    );
                    break;
                }
            }
        }

        let mut compiled = drain();
        for handle in handles {
            compiled.extend(
                handle
                    .join()
                    .unwrap_or_else(|panic| panic::resume_unwind(panic)),
            );
        }

        compiled
    })
}

fn compile_one(
    lua: &Lua,
    path: &str,
    source: &[u8],
    sources: &HashMap<String, Vec<u8>>,
) -> Result<CompiledScript, CompileFailure> {
    let (text, lines) = if path.starts_with(COMMON_DIR) {
        (Cow::Borrowed(source), LineMap::default())
    } else {
        inline_requires(path, source, |module| {
            sources.get(module).map(Vec::as_slice)
        })
        .map_err(CompileFailure::Require)?
    };
    let function = lua
        .load(&*text)
        .set_name(format!("@{path}"))
        .set_mode(ChunkMode::Text)
        .into_function()
        .map_err(|error| match error {
            mlua::Error::SyntaxError { message, .. } => {
                CompileFailure::Syntax(lines.relocate(path, &message))
            }
            other => CompileFailure::Syntax(other.to_string()),
        })?;

    Ok(CompiledScript {
        path: path.to_owned(),
        bytecode: function.dump(false).into_boxed_slice(),
        lines,
    })
}

#[cfg(test)]
mod tests {
    use open_shen_types::{BlockId, GroupId, SceneId};

    use super::*;
    use crate::vm::{ChunkKey, Vm, VmLimits, run_chunk_in_call};
    use crate::{GroupScript, InitConfig, SandboxSpec};

    fn cache(sources: &[(&str, &str)]) -> Arc<ScriptCache> {
        let sources = sources
            .iter()
            .map(|(path, source)| (path.to_string(), source.as_bytes().to_vec()));
        Arc::new(ScriptCache::compile(sources))
    }

    fn vm(cache: &Arc<ScriptCache>) -> Vm {
        Vm::new(cache.clone(), &SandboxSpec::default(), VmLimits::default()).unwrap()
    }

    fn empty_group(id: u32) -> Arc<GroupScript> {
        Arc::new(GroupScript {
            id: GroupId(id),
            monsters: Vec::new(),
            npcs: Vec::new(),
            gadgets: Vec::new(),
            regions: Vec::new(),
            points: Vec::new(),
            triggers: Vec::new(),
            variables: Vec::new(),
            suites: Vec::new(),
            suite_disk: Default::default(),
            init_config: InitConfig::default(),
            garbage_gadgets: Vec::new(),
            monster_pools: Vec::new(),
            pos_follow: Default::default(),
        })
    }

    const GROUP_PATH: &str = "Scene/3/scene3_group133001004.lua";
    const GROUP_SOURCE: &str = "gadgets = { { config_id = 4001, gadget_id = 70710006, \
                                pos = { x = 1, y = 2, z = 3 } } }\n\
                                init_config = { suite = 1 }";

    #[test]
    fn a_bom_prefixed_script_compiles() {
        let cache = cache(&[("Gadget/bom.lua", "\u{feff}answer = 42")]);
        let mut vm = vm(&cache);
        let reader = vm
            .load_chunk(ChunkKey::Gadget("bom".into()), "Gadget/bom.lua")
            .unwrap();
        assert_eq!(reader.req::<i64>("answer").unwrap(), 42);
    }

    #[test]
    fn the_cache_compiles_a_path_once_and_shares_it_between_vms() {
        let cache = cache(&[(GROUP_PATH, GROUP_SOURCE)]);
        assert!(Arc::ptr_eq(
            &cache.get(GROUP_PATH).unwrap(),
            &cache.get(GROUP_PATH).unwrap()
        ));
        let first = vm(&cache)
            .load_group(SceneId(3), GroupId(133001004))
            .unwrap();
        let second = vm(&cache)
            .load_group(SceneId(3), GroupId(133001004))
            .unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(first.gadgets.len(), 1);
    }

    #[test]
    fn a_failed_compile_is_cached_and_not_retried() {
        let cache = cache(&[("Gadget/broken.lua", "x = = 1")]);
        for _ in 0..2 {
            let error = cache.get("Gadget/broken.lua").err().unwrap();
            let LuaError::Syntax { path, message } = &error else {
                panic!("{error}");
            };

            assert_eq!(path, "Gadget/broken.lua");
            assert!(message.contains(":1:"), "{message}");
        }

        assert!(matches!(
            cache.get("Gadget/absent.lua"),
            Err(LuaError::NotFound { .. })
        ));
        let loaded = vm(&cache).load_chunk(ChunkKey::Gadget("broken".into()), "Gadget/broken.lua");
        assert!(matches!(loaded, Err(LuaError::Syntax { .. })));
        let reported = cache.reported.lock().unwrap();
        assert!(reported.contains("Gadget/broken.lua"));
    }

    #[test]
    fn a_missing_block_is_not_reported_and_a_broken_one_is() {
        let cache = cache(&[("Scene/3/scene3_block3002.lua", "groups = {")]);
        let mut vm = vm(&cache);

        let missing = vm.load_block(SceneId(3), BlockId(3001));
        let broken = vm.load_block(SceneId(3), BlockId(3002));
        assert!(matches!(missing, Err(LuaError::NotFound { .. })));
        assert!(matches!(broken, Err(LuaError::Syntax { .. })));

        let reported = cache.reported.lock().unwrap();
        assert!(!reported.contains("Scene/3/scene3_block3001.lua"));
        assert!(reported.contains("Scene/3/scene3_block3002.lua"));
    }

    #[test]
    fn a_missing_controller_is_not_reported_and_a_broken_one_is() {
        let cache = cache(&[("Gadget/broken.lua", "x = = 1")]);
        let mut vm = vm(&cache);
        let gone = ChunkKey::Gadget("gone".into());

        let missing = vm.reload_chunk(gone.clone(), "Gadget/gone.lua");
        let missing_in_call = run_chunk_in_call(vm.lua(), &gone, "Gadget/gone.lua");
        let broken = vm.reload_chunk(ChunkKey::Gadget("broken".into()), "Gadget/broken.lua");
        assert!(matches!(missing, Err(LuaError::NotFound { .. })));
        assert!(matches!(missing_in_call, Err(LuaError::NotFound { .. })));
        assert!(matches!(broken, Err(LuaError::Syntax { .. })));

        let reported = cache.reported.lock().unwrap();
        assert!(!reported.contains("Gadget/gone.lua"));
        assert!(reported.contains("Gadget/broken.lua"));
    }

    #[test]
    fn a_memory_failure_never_uses_up_its_path_s_one_report() {
        let cache = cache(&[]);
        let memory = LuaError::Memory { limit: 1 };
        for _ in 0..3 {
            cache.report("Gadget/full.lua", &memory);
        }

        assert!(!cache.reported.lock().unwrap().contains("Gadget/full.lua"));
        assert_eq!(cache.memory_failures.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn a_binary_chunk_in_the_pack_is_refused() {
        let bytecode = Lua::new()
            .load("answer = 99")
            .into_function()
            .unwrap()
            .dump(true);
        let cache = ScriptCache::compile([("Gadget/bin.lua".to_owned(), bytecode)]);
        let error = cache.get("Gadget/bin.lua").err().unwrap();
        assert!(matches!(error, LuaError::Syntax { .. }), "{error}");
    }

    #[test]
    fn evict_idle_drops_only_entries_unused_for_the_idle_time() {
        let cache = cache(&[(GROUP_PATH, GROUP_SOURCE)]);
        let other = "Scene/1/scene1_group2.lua";
        let idle = Duration::from_secs(600);
        cache.set_group(GROUP_PATH, empty_group(1));
        cache.set_group(other, empty_group(2));
        let later = Instant::now() + idle;
        assert!(cache.group_at(other, later).is_some());
        assert_eq!(cache.evict_idle(idle, later), 1);
        assert!(cache.group(GROUP_PATH).is_none());
        assert!(cache.group(other).is_some());
        assert!(cache.get(GROUP_PATH).is_ok());
    }

    #[test]
    fn evict_idle_keeps_a_group_a_live_vm_still_holds() {
        let cache = cache(&[(GROUP_PATH, GROUP_SOURCE)]);
        let mut vm = vm(&cache);
        vm.load_group(SceneId(3), GroupId(133001004)).unwrap();
        let idle = Duration::from_secs(600);
        let later = Instant::now() + idle;
        assert_eq!(cache.evict_idle(idle, later), 0);
        vm.unload(&ChunkKey::Group(GroupId(133001004)));
        assert_eq!(cache.evict_idle(idle, later), 1);
    }
}
