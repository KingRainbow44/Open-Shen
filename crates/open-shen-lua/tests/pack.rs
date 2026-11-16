use std::fs;
use std::path::Path;

use open_shen_lua::{ChunkKey, ConstTable, LuaError, SandboxSpec, ScriptCache, Vm, VmLimits};
use open_shen_types::{BlockId, GroupId, SceneId};

/// Stand-ins until 046 and 048 supply these; every member reads as `UNKNOWN_CONSTANT`.
const CONSTANT_TABLES: [&str; 4] = ["EventType", "GadgetState", "RegionShape", "VisionLevelType"];

enum SceneFile {
    Meta,
    Block(BlockId),
    Group(GroupId),
}

/// `scene3.lua`, `scene3_block3001.lua`, `scene3_group133001004.lua`.
fn scene_file(scene: SceneId, name: &str) -> Option<SceneFile> {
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

#[test]
#[ignore = "needs OPEN_SHEN_TEST_PACK naming a pack"]
fn every_script_in_the_pack_compiles_and_every_group_extracts() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("not run: OPEN_SHEN_TEST_PACK is unset");
        return;
    };
    let scripts = Path::new(&pack).join("Scripts");
    let cache = ScriptCache::preload(&scripts).unwrap();
    let constants = CONSTANT_TABLES
        .iter()
        .map(|name| ConstTable { name, members: &[] })
        .collect();
    let limits = VmLimits {
        memory_bytes: 1 << 30,
        ..VmLimits::default()
    };
    let mut vm = Vm::new(cache, &SandboxSpec { constants }, limits).unwrap();

    let mut failures = Vec::new();
    let mut loaded = 0;
    for scene_dir in fs::read_dir(scripts.join("Scene")).unwrap() {
        let scene_dir = scene_dir.unwrap().path();
        let Some(scene) = scene_dir
            .file_name()
            .and_then(|name| name.to_str()?.parse().ok())
        else {
            continue;
        };
        let scene = SceneId(scene);
        for file in fs::read_dir(&scene_dir).unwrap() {
            let name = file.unwrap().file_name();
            let Some(file) = name.to_str().and_then(|name| scene_file(scene, name)) else {
                continue;
            };
            match load(&mut vm, scene, file) {
                Ok(()) => loaded += 1,
                Err(error) => failures.push(error.to_string()),
            }
        }
    }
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
