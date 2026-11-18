use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::ConfigId;
use open_shen_world_group::group::{FromGroup, Group, GroupMembers, MemberKind};

use crate::chest::Chest;
use crate::gadget::{GadgetStateComp, Interactable};
use crate::proto::{GadgetPartBin, GroupGadgetsCompBin, WorktopPartBin};
use crate::worktop::Worktop;

pub const GADGET_PARTS: PersistEntry = PersistEntry {
    tag: "world-gadget/gadgets",
    scope: PersistScope::Group,
    schema: SchemaVersion(1),
    steps: &[],
    changed: parts_changed,
    save: save_parts,
    load: load_parts,
};

/// On the group root: the last part of each saved member, spawned or not.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedGadgets(pub BTreeMap<ConfigId, GadgetPart>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GadgetPart {
    pub state: u32,
    pub interact: Interactable,
    pub worktop: Option<BTreeSet<u32>>,
}

/// Official `GroupGadgetBin`: script `persistent` gadgets and chests.
pub(crate) fn keep_part(world: &World, gadget: Entity) -> Option<(ConfigId, GadgetPart)> {
    let from = world.get::<FromGroup>(gadget)?;
    let script = &world.get::<Group>(from.group)?.script;
    let persistent = script
        .gadgets
        .iter()
        .any(|entry| entry.config_id == from.config_id && entry.persistent);
    if !persistent && world.get::<Chest>(gadget).is_none() {
        return None;
    }
    let part = GadgetPart {
        state: world.get::<GadgetStateComp>(gadget)?.0,
        interact: *world.get::<Interactable>(gadget)?,
        worktop: world
            .get::<Worktop>(gadget)
            .map(|worktop| worktop.options.clone()),
    };
    Some((from.config_id, part))
}

fn member_gadgets(root: EntityRef) -> Vec<Entity> {
    root.get::<GroupMembers>()
        .map(|members| {
            members
                .of_kind(MemberKind::Gadget)
                .map(|(_, gadget)| gadget)
                .collect()
        })
        .unwrap_or_default()
}

/// Every component is asked on every call, so 021 records each list for the next one.
fn parts_changed(cx: &DirtyCx) -> bool {
    let members = member_gadgets(cx.save_cx().root());
    let saved = changed_on_root::<SavedGadgets>(cx);
    let state = changed_on_entities::<GadgetStateComp>(cx, &members);
    let interact = changed_on_entities::<Interactable>(cx, &members);
    let worktop = changed_on_entities::<Worktop>(cx, &members);
    saved | state | interact | worktop
}

/// The parts restored at load, overlaid by every saved member spawned now.
fn save_parts(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let mut parts = root.get::<SavedGadgets>().cloned().unwrap_or_default().0;
    for gadget in member_gadgets(root) {
        if let Some((config, part)) = keep_part(cx.world(), gadget) {
            parts.insert(config, part);
        }
    }
    let bin = GroupGadgetsCompBin {
        gadgets: parts
            .into_iter()
            .map(|(config, part)| (config.0, part_bin(part)))
            .collect(),
        ..GroupGadgetsCompBin::default()
    };
    bin.encode(out);
    Ok(())
}

fn load_parts(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = GroupGadgetsCompBin::decode(bytes)?;
    let parts = bin
        .gadgets
        .into_iter()
        .map(|(config, part)| (ConfigId(config), from_bin(part)))
        .collect();
    let root = cx.root();
    cx.world().entity_mut(root).insert(SavedGadgets(parts));
    Ok(())
}

fn part_bin(part: GadgetPart) -> GadgetPartBin {
    GadgetPartBin {
        state: part.state,
        interact_disabled: !part.interact.is_enabled(),
        worktop: part.worktop.map(|options| WorktopPartBin {
            options: options.into_iter().collect(),
            ..WorktopPartBin::default()
        }),
        ..GadgetPartBin::default()
    }
}

fn from_bin(bin: GadgetPartBin) -> GadgetPart {
    GadgetPart {
        state: bin.state,
        interact: Interactable::from_enabled(!bin.interact_disabled),
        worktop: bin
            .worktop
            .map(|worktop| worktop.options.into_iter().collect()),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use open_shen_types::Vec3;
    use open_shen_world_group::load::{UnloadReason, unload_group};

    use super::*;
    use crate::consts::GadgetState;
    use crate::state::{set_interactable, set_state};
    use crate::testing::{GEAR, Harness, PLAIN, WORKTOP};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, crate::proto::SCHEMA_LOCK);
    }

    fn source() -> String {
        format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {GEAR}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, persistent = true }},\n\
               {{ config_id = 2, gadget_id = {WORKTOP}, pos = {{ x = 151, y = 0, z = 150 }}, \
                  level = 1, persistent = true }},\n\
               {{ config_id = 3, gadget_id = {PLAIN}, pos = {{ x = 152, y = 0, z = 150 }}, \
                  level = 1 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2, 3 }}, rand_weight = 100 }} }}\n"
        )
    }

    fn reload(harness: &mut Harness, scene: Entity, group: Entity) -> Entity {
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        harness.load(scene, 7)
    }

    #[test]
    fn persistent_gadget_parts_round_trip() {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gear = harness.gadget(group, 1).unwrap();
        let worktop = harness.gadget(group, 2).unwrap();
        set_state(&mut harness.world, gear, GadgetState::GEAR_START).unwrap();
        set_interactable(&mut harness.world, gear, Interactable::Disabled).unwrap();
        crate::worktop::set_options(&mut harness.world, worktop, &[7, 3]).unwrap();
        let group = reload(&mut harness, scene, group);
        let gear = harness.gadget(group, 1).unwrap();
        let worktop = harness.gadget(group, 2).unwrap();
        assert_eq!(
            harness.world.get::<GadgetStateComp>(gear).unwrap().0,
            GadgetState::GEAR_START
        );
        assert_eq!(
            harness.world.get::<Interactable>(gear),
            Some(&Interactable::Disabled)
        );
        let options = &harness.world.get::<Worktop>(worktop).unwrap().options;
        assert_eq!(options.iter().copied().collect::<Vec<_>>(), [3, 7]);
    }

    #[test]
    fn a_non_persistent_gadget_is_not_saved() {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let plain = harness.gadget(group, 3).unwrap();
        set_state(&mut harness.world, plain, GadgetState::GEAR_START).unwrap();
        let group = reload(&mut harness, scene, group);
        let plain = harness.gadget(group, 3).unwrap();
        assert_eq!(
            harness.world.get::<GadgetStateComp>(plain).unwrap().0,
            GadgetState::DEFAULT
        );
        let saved = harness.world.get::<SavedGadgets>(group).unwrap();
        assert_eq!(
            saved.0.keys().copied().collect::<Vec<_>>(),
            [ConfigId(1), ConfigId(2)]
        );
    }
}
