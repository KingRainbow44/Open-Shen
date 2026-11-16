use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use mlua::chunk::ChunkMode;
use mlua::{Function, Lua, Table};
use tracing::error;

use crate::config::group::GroupScript;
use crate::error::LuaError;

pub struct CompiledScript {
    pub path: String,
    /// `Function::dump(false)`: line info kept for error messages.
    bytecode: Box<[u8]>,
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
    /// A failed compile keeps its syntax message.
    scripts: HashMap<String, Result<Arc<CompiledScript>, String>>,
    groups: Mutex<HashMap<String, GroupEntry>>,
    reported: Mutex<HashSet<String>>,
}

impl ScriptCache {
    /// Blocking: reads and compiles every script under the root; run it in `spawn_blocking`.
    pub fn preload(scripts_root: &Path) -> Result<Arc<Self>, LuaError> {
        let mut sources = Vec::new();
        read_scripts(scripts_root, scripts_root, &mut sources)?;
        Ok(Arc::new(Self::compile(sources)))
    }

    pub(crate) fn compile(sources: impl IntoIterator<Item = (String, Vec<u8>)>) -> Self {
        let lua = Lua::new();
        let mut scripts = HashMap::new();
        let mut reported = HashSet::new();
        for (path, source) in sources {
            let source = source.strip_prefix(UTF8_BOM).unwrap_or(&source);
            let compiled = lua
                .load(source)
                .set_name(format!("@{path}"))
                .set_mode(ChunkMode::Text)
                .into_function();
            let entry = match compiled {
                Ok(function) => Ok(Arc::new(CompiledScript {
                    path: path.clone(),
                    bytecode: function.dump(false).into_boxed_slice(),
                })),
                Err(mlua::Error::SyntaxError { message, .. }) => Err(message),
                Err(other) => Err(other.to_string()),
            };
            if let Err(message) = &entry {
                error!("{path}: syntax: {message}");
                reported.insert(path.clone());
            }
            scripts.insert(path, entry);
        }
        Self {
            scripts,
            groups: Mutex::new(HashMap::new()),
            reported: Mutex::new(reported),
        }
    }

    /// Never touches the disk: an unseen path is `NotFound`, a failed compile its cached error.
    pub fn get(&self, path: &str) -> Result<Arc<CompiledScript>, LuaError> {
        match self.scripts.get(path) {
            Some(Ok(script)) => Ok(script.clone()),
            Some(Err(message)) => Err(LuaError::Syntax {
                path: path.to_owned(),
                message: message.clone(),
            }),
            None => Err(LuaError::NotFound {
                path: path.to_owned(),
            }),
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
        let entry = GroupEntry {
            group,
            last_used: Instant::now(),
        };
        let mut groups = self.groups.lock().unwrap_or_else(PoisonError::into_inner);
        groups.insert(path.to_owned(), entry);
    }

    /// Drops group structs no `Vm` holds and none fetched for `idle`; bytecode stays.
    pub fn evict_idle(&self, idle: Duration, now: Instant) -> usize {
        let mut groups = self.groups.lock().unwrap_or_else(PoisonError::into_inner);
        let before = groups.len();
        groups.retain(|_, entry| {
            Arc::strong_count(&entry.group) > 1
                || now.saturating_duration_since(entry.last_used) < idle
        });
        before - groups.len()
    }

    /// Logs a script's failure at `error!` the first time that path fails in this process.
    pub(crate) fn report(&self, path: &str, failure: &LuaError) {
        let mut reported = self.reported.lock().unwrap_or_else(PoisonError::into_inner);
        if !reported.insert(path.to_owned()) {
            return;
        }
        match failure {
            LuaError::Memory { .. } => error!("{path}: {failure}"),
            _ => error!("{failure}"),
        }
    }
}

const UTF8_BOM: &[u8] = b"\xef\xbb\xbf";

/// Every `.lua` file under `dir`, keyed by its `/`-separated path relative to `root`.
fn read_scripts(
    root: &Path,
    dir: &Path,
    sources: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), LuaError> {
    let io_error = |path: &Path, source| LuaError::Io {
        path: relative_display(root, path),
        source,
    };
    let entries = fs::read_dir(dir).map_err(|source| io_error(dir, source))?;
    for entry in entries {
        let path = entry.map_err(|source| io_error(dir, source))?.path();
        if path.is_dir() {
            read_scripts(root, &path, sources)?;
            continue;
        }
        if path.extension().is_none_or(|extension| extension != "lua") {
            continue;
        }
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let Some(parts) = relative
            .components()
            .map(|component| component.as_os_str().to_str())
            .collect::<Option<Vec<_>>>()
        else {
            return Err(io_error(&path, ErrorKind::InvalidFilename.into()));
        };
        let source = fs::read(&path).map_err(|source| io_error(&path, source))?;
        sources.push((parts.join("/"), source));
    }
    Ok(())
}

fn relative_display(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    if relative.as_os_str().is_empty() {
        return ".".to_owned();
    }
    relative.display().to_string()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use open_shen_types::{GroupId, SceneId};

    use super::*;
    use crate::vm::{ChunkKey, Vm, VmLimits};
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
            init_config: InitConfig::default(),
            garbage_gadgets: Vec::new(),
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

    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(unix)]
    #[test]
    fn preload_errors_name_paths_relative_to_the_scripts_root() {
        use std::os::unix::ffi::OsStrExt;

        let root = TempDir(
            std::env::temp_dir().join(format!("open-shen-lua-names-{}", std::process::id())),
        );
        let missing = ScriptCache::preload(&root.0).err().unwrap();
        assert!(
            matches!(&missing, LuaError::Io { path, .. } if path == "."),
            "{missing}"
        );

        fs::create_dir_all(root.0.join("Gadget")).unwrap();
        let name = std::ffi::OsStr::from_bytes(b"bad\xff.lua");
        fs::write(root.0.join("Gadget").join(name), "x = 1").unwrap();
        let error = ScriptCache::preload(&root.0).err().unwrap();
        let LuaError::Io { path, source } = &error else {
            panic!("{error}");
        };
        assert!(path.starts_with("Gadget/bad"), "{path}");
        assert_eq!(source.kind(), std::io::ErrorKind::InvalidFilename);
    }

    #[test]
    fn load_group_after_preload_reads_no_files() {
        let root = TempDir(
            std::env::temp_dir().join(format!("open-shen-lua-preload-{}", std::process::id())),
        );
        let group = root.0.join(GROUP_PATH);
        fs::create_dir_all(group.parent().unwrap()).unwrap();
        fs::write(&group, GROUP_SOURCE).unwrap();
        fs::create_dir_all(root.0.join("Common")).unwrap();
        fs::write(root.0.join("Common/Helper.lua"), "helper = 1").unwrap();

        let cache = ScriptCache::preload(&root.0).unwrap();
        fs::remove_dir_all(&root.0).unwrap();

        assert!(cache.get("Common/Helper.lua").is_ok());
        let script = vm(&cache)
            .load_group(SceneId(3), GroupId(133001004))
            .unwrap();
        assert_eq!(script.gadgets[0].config_id.0, 4001);
    }
}
