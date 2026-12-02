use std::sync::Arc;

use open_shen_lua::{SandboxSpec, ScriptCache, Vm, VmLimits};
use open_shen_resources::{Area, PackDir, ResourcePack, ResourcesConfig};
use open_shen_types::{GadgetId, SceneId};
use open_shen_world_gadget::GadgetType;
use open_shen_world_gadget::gather::created_gadget_id;
use open_shen_world_gadget::vehicle::PhlogistonVehicles;

const BIG_WORLD: SceneId = SceneId(3);
/// Scene 3's `born_pos`, in Starfell Valley.
const STARFELL: (f32, f32) = (2747.6, -1719.0);
const STARFELL_RADIUS_M: f32 = 600.0;

#[test]
fn every_big_world_gather_point_spawns_as_a_modelled_gadget() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };
    let pack = PackDir::open(&ResourcesConfig { path: pack.into() }).unwrap();
    let data = ResourcePack::load_from(&pack, &[Area::Gadget]).unwrap();
    let sandbox = SandboxSpec {
        constants: [
            open_shen_world_group::consts::SANDBOX_TABLES,
            open_shen_world_gadget::SANDBOX_TABLES,
        ]
        .concat(),
    };
    let limits = VmLimits {
        memory_bytes: 1 << 30,
        ..VmLimits::default()
    };
    let cache = ScriptCache::preload(pack.read_scripts().unwrap());
    let mut vm = Vm::new(Arc::clone(&cache), &sandbox, limits).unwrap();

    let mut points = 0;
    let mut starfell = 0;
    let mut failures = Vec::new();
    for block in vm.load_scene(BIG_WORLD).unwrap().blocks {
        let Ok(block) = vm.load_block(BIG_WORLD, block) else {
            continue;
        };
        for entry in block.groups {
            let Ok(group) = vm.load_group(BIG_WORLD, entry.id) else {
                continue;
            };
            for gadget in group
                .gadgets
                .iter()
                .filter(|gadget| gadget.point_type.is_some())
            {
                points += 1;
                let (dx, dz) = (gadget.pos.x - STARFELL.0, gadget.pos.z - STARFELL.1);
                if dx.hypot(dz) < STARFELL_RADIUS_M {
                    starfell += 1;
                }
                let created = created_gadget_id(&data, gadget);
                let kind = data
                    .gadget()
                    .gadgets
                    .get(created)
                    .map(|row| GadgetType::from_name(&row.gadget_type));
                if kind.is_none() || kind == Some(GadgetType::GatherPoint) {
                    failures.push(format!("group {} config {}", entry.id, gadget.config_id));
                }
            }
        }
    }
    eprintln!("{points} gather points in scene 3, {starfell} around Starfell Valley");
    assert!(starfell > 0, "no gather point around Starfell Valley");
    assert!(
        failures.is_empty(),
        "{} spawn as a placeholder or unknown gadget:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn the_collaboration_drillheads_hold_their_own_phlogiston_and_the_skiff_does_not() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };
    let pack = PackDir::open(&ResourcesConfig { path: pack.into() }).unwrap();
    let data = ResourcePack::load_from(&pack, &[Area::Gadget, Area::Ability]).unwrap();

    let holders = PhlogistonVehicles::from_pack(&data);

    for drillhead in [45003012, 45003013, 45003015] {
        assert!(holders.holds(GadgetId(drillhead)), "{drillhead}");
    }
    assert!(!holders.holds(GadgetId(45001001)));
}
