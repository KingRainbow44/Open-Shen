use std::fs;
use std::path::Path;
use std::sync::Arc;

use open_shen_lua::mlua::Function;
use open_shen_lua::{ChunkKey, ConstTable, LuaError, SandboxSpec, ScriptCache, Vm, VmLimits};
use open_shen_types::{BlockId, GroupId, SceneId};

/// The values belong to 046 and 048, so each stand-in hands out the next unused number.
const CONSTANT_TABLES: [&str; 4] = ["EventType", "GadgetState", "RegionShape", "VisionLevelType"];

const STAND_IN_TABLE: &str = r#"
local next_value = 0
return function()
    return setmetatable({}, { __index = function(table, member)
        next_value = next_value + 1
        rawset(table, member, next_value)
        return next_value
    end })
end
"#;

fn install_stand_in_constants(vm: &Vm) {
    let stand_in: Function = vm.lua().load(STAND_IN_TABLE).eval().unwrap();
    for name in CONSTANT_TABLES {
        vm.install_global(name, stand_in.call(()).unwrap()).unwrap();
    }
}

enum SceneFile {
    Meta,
    Block(BlockId),
    Group(GroupId),
}

/// `Scene/3/scene3.lua`, `Scene/3/scene3_block3001.lua`, `Scene/3/scene3_group133001004.lua`.
fn scene_file(path: &str) -> Option<(SceneId, SceneFile)> {
    let (scene, name) = path.strip_prefix("Scene/")?.split_once('/')?;
    let scene = SceneId(scene.parse().ok()?);
    Some((scene, scene_file_kind(scene, name)?))
}

fn scene_file_kind(scene: SceneId, name: &str) -> Option<SceneFile> {
    let rest = name
        .strip_prefix(&format!("scene{scene}"))?
        .strip_suffix(".lua")?;
    if rest.is_empty() {
        return Some(SceneFile::Meta);
    }
    if let Some(block) = rest.strip_prefix("_block") {
        return block.parse().ok().map(|id| SceneFile::Block(BlockId(id)));
    }
    let group = rest.strip_prefix("_group")?;
    group.parse().ok().map(|id| SceneFile::Group(GroupId(id)))
}

/// Every `.lua` under `dir`, keyed by the `/`-separated path relative to `root`.
fn read_scripts(root: &Path, dir: &Path, sources: &mut Vec<(String, Vec<u8>)>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            read_scripts(root, &path, sources);
        } else if path.extension().is_some_and(|extension| extension == "lua") {
            let relative = path.strip_prefix(root).unwrap();
            let parts: Vec<_> = relative.iter().map(|part| part.to_str().unwrap()).collect();
            sources.push((parts.join("/"), fs::read(&path).unwrap()));
        }
    }
}

fn load(vm: &mut Vm, scene: SceneId, file: SceneFile) -> Result<(), LuaError> {
    match file {
        SceneFile::Meta => vm.load_scene(scene).map(drop),
        SceneFile::Block(block) => vm.load_block(scene, block).map(drop),
        SceneFile::Group(group) => {
            let loaded = vm.load_group(scene, group).map(drop);
            vm.unload(&ChunkKey::Group(group));
            loaded
        }
    }
}

fn preload_pack() -> (Arc<ScriptCache>, Vec<String>) {
    let pack = std::env::var_os("OPEN_SHEN_TEST_PACK").expect("OPEN_SHEN_TEST_PACK names a pack");
    let scripts = Path::new(&pack).join("Scripts");
    let mut sources = Vec::new();
    read_scripts(&scripts, &scripts, &mut sources);
    let paths = sources.iter().map(|(path, _)| path.clone()).collect();
    (ScriptCache::preload(sources), paths)
}

fn pack_vm(cache: &Arc<ScriptCache>, spec: &SandboxSpec) -> Vm {
    let limits = VmLimits {
        memory_bytes: 1 << 30,
        ..VmLimits::default()
    };
    Vm::new(cache.clone(), spec, limits).unwrap()
}

fn load_scene_scripts(vm: &mut Vm, paths: &[String]) -> (usize, Vec<String>) {
    let mut loaded = 0;
    let mut failures = Vec::new();
    for (scene, file) in paths.iter().filter_map(|path| scene_file(path)) {
        match load(vm, scene, file) {
            Ok(()) => loaded += 1,
            Err(error) => failures.push(error.to_string()),
        }
    }
    (loaded, failures)
}

#[test]
#[ignore = "needs OPEN_SHEN_TEST_PACK naming a pack"]
fn every_script_in_the_pack_compiles_and_every_group_extracts() {
    let (cache, paths) = preload_pack();
    let mut vm = pack_vm(&cache, &SandboxSpec::default());
    install_stand_in_constants(&vm);

    let mut failures = Vec::new();
    for path in &paths {
        if let Err(error) = cache.get(path) {
            failures.push(error.to_string());
        }
    }
    eprintln!("{} scripts compiled", paths.len());

    let (loaded, load_failures) = load_scene_scripts(&mut vm, &paths);
    failures.extend(load_failures);
    if let Err(error) = vm.load_replacements() {
        failures.push(error.to_string());
    }
    eprintln!("{loaded} scene, block and group scripts loaded");
    assert!(
        failures.is_empty(),
        "{} failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// `UNKNOWN_CONSTANT` (-1) still fails a `u32` `vision_level`; nothing else may fail.
#[test]
#[ignore = "needs OPEN_SHEN_TEST_PACK naming a pack"]
fn with_no_constant_known_only_vision_level_fails_a_group() {
    let (cache, paths) = preload_pack();
    let constants = CONSTANT_TABLES
        .iter()
        .map(|name| ConstTable { name, members: &[] })
        .collect();
    let mut vm = pack_vm(&cache, &SandboxSpec { constants });

    let (loaded, failures) = load_scene_scripts(&mut vm, &paths);
    let other: Vec<_> = failures
        .iter()
        .filter(|failure| !failure.contains(".vision_level: "))
        .collect();
    eprintln!(
        "{loaded} loaded, {} failed on an unknown `vision_level`",
        failures.len() - other.len()
    );
    assert!(other.is_empty(), "{other:#?}");
}
