use std::collections::{BTreeSet, HashSet};

use open_shen_resources::{Area, PackDir, ResourcePack, ResourcesConfig};
use open_shen_types::GadgetId;

/// Every elemental monument by the controller its element needs.
const MONUMENTS: &[(&str, &[u32])] = &[
    (
        "FireController",
        &[
            70900007, 70900055, 70900061, 70360035, 70330332, 70310301, 70330441,
        ],
    ),
    (
        "ElectricController",
        &[70900008, 70900056, 70330400, 70360036, 70900402],
    ),
    (
        "IceController",
        &[
            70900009, 70900057, 70900060, 70900064, 70330401, 70360037, 70800006,
        ],
    ),
    ("IceControllerActive", &[70900065]),
    (
        "WindController",
        &[70900039, 70900058, 70900062, 70330402, 70360038, 70310300],
    ),
    (
        "WaterController",
        &[70900049, 70900052, 70330403, 70360032, 70900101],
    ),
    ("GrassController", &[70900050, 70900053, 70330404, 70360033]),
    (
        "RockController",
        &[70900051, 70900054, 70900059, 70330405, 70360034],
    ),
    ("RockController_CYJY", &[70900102]),
    ("AllElemController", &[70900063]),
];

#[test]
fn every_elemental_monument_is_bound_to_an_element_controller_with_on_be_hurt() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let pack = PackDir::open(&ResourcesConfig { path: pack.into() }).unwrap();
    let data = ResourcePack::load_from(&pack, &[Area::Gadget]).unwrap();
    let controllers = &data.gadget().controllers;
    let scripts = pack.read_scripts().unwrap();

    for (name, gadgets) in MONUMENTS {
        for gadget in *gadgets {
            let bound = controllers
                .get(GadgetId(*gadget))
                .and_then(|row| row.controller());
            assert_eq!(bound, Some(*name), "gadget {gadget}");
        }

        let path = format!("Gadget/{name}.lua");
        let script = scripts.iter().find(|(held, _)| *held == path);
        let script = String::from_utf8_lossy(&script.unwrap().1);
        assert!(script.contains("function OnBeHurt("), "{name}");
    }
}

#[test]
fn every_controller_the_pack_binds_has_a_script() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let pack = PackDir::open(&ResourcesConfig { path: pack.into() }).unwrap();
    let data = ResourcePack::load_from(&pack, &[Area::Gadget]).unwrap();
    let scripts = pack.read_scripts().unwrap();
    let paths: HashSet<&str> = scripts.iter().map(|(path, _)| path.as_str()).collect();

    let mut missing = BTreeSet::new();
    for row in data.gadget().controllers.iter() {
        if let Some(name) = row.controller()
            && !paths.contains(format!("Gadget/{name}.lua").as_str())
        {
            missing.insert(name);
        }
    }

    assert!(missing.is_empty(), "{missing:?}");
}
