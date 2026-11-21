use std::collections::BTreeSet;
use std::sync::Arc;

use open_shen_lua::mlua::Function;
use open_shen_lua::{ChunkKey, ConstTable, LuaError, SandboxSpec, ScriptCache, Vm, VmLimits};
use open_shen_resources::{PackDir, ResourcesConfig};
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
    DummyPoints,
    VisionTypeMutex,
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
    match rest {
        "" => return Some(SceneFile::Meta),
        "_dummy_points" => return Some(SceneFile::DummyPoints),
        "_vision_type_mutex" => return Some(SceneFile::VisionTypeMutex),
        _ => {}
    }
    if let Some(block) = rest.strip_prefix("_block") {
        return block.parse().ok().map(|id| SceneFile::Block(BlockId(id)));
    }
    let group = rest.strip_prefix("_group")?;
    group.parse().ok().map(|id| SceneFile::Group(GroupId(id)))
}

fn load(vm: &mut Vm, scene: SceneId, file: SceneFile) -> Result<(), LuaError> {
    match file {
        SceneFile::Meta => vm.load_scene(scene).map(drop),
        SceneFile::DummyPoints => vm.load_dummy_points(scene).map(drop),
        SceneFile::VisionTypeMutex => vm.load_vision_type_mutex(scene).map(drop),
        SceneFile::Block(block) => vm.load_block(scene, block).map(drop),
        SceneFile::Group(group) => {
            let loaded = vm.load_group(scene, group).map(drop);
            vm.unload(&ChunkKey::Group(group));
            loaded
        }
    }
}

/// Unset `OPEN_SHEN_TEST_PACK` is `None`, and the calling test passes without running.
fn preload_pack() -> Option<(Arc<ScriptCache>, Vec<String>)> {
    let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let pack = PackDir::open(&ResourcesConfig { path: path.into() }).unwrap();
    let sources = pack.read_scripts().unwrap();
    let paths = sources.iter().map(|(path, _)| path.clone()).collect();

    Some((ScriptCache::preload(sources), paths))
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
fn every_script_in_the_pack_compiles_and_every_group_extracts() {
    let Some((cache, paths)) = preload_pack() else {
        return;
    };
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

/// Every member reads as `UNKNOWN_CONSTANT` (-1), which must not fail a group.
#[test]
fn with_no_constant_known_every_group_still_extracts() {
    let Some((cache, paths)) = preload_pack() else {
        return;
    };
    let constants = CONSTANT_TABLES
        .iter()
        .map(|name| ConstTable { name, members: &[] })
        .collect();
    let mut vm = pack_vm(&cache, &SandboxSpec { constants });

    let (loaded, failures) = load_scene_scripts(&mut vm, &paths);
    eprintln!("{loaded} scene, block and group scripts loaded");
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn the_main_world_monster_pools_extract() {
    let Some((cache, _)) = preload_pack() else {
        return;
    };
    let mut vm = pack_vm(&cache, &SandboxSpec::default());

    let pools = vm.load_monster_pools(SceneId(3)).unwrap();

    eprintln!("{} monster pools", pools.len());
    let pool = pools.iter().find(|pool| pool.pool_id == 1004).unwrap();
    assert!(pool.monsters.iter().all(|monster| monster.tag == 2));
}

#[test]
fn the_main_world_vision_type_mutex_hides_321004_behind_321003() {
    let Some((cache, _)) = preload_pack() else {
        return;
    };
    let mut vm = pack_vm(&cache, &SandboxSpec::default());

    let mutex = vm.load_vision_type_mutex(SceneId(3)).unwrap();

    assert_eq!(mutex.get(&321003), Some(&BTreeSet::from([321004])));
}
