//! A Deshret obelisk, which marks the unopened chests of its argument row on the map.

use open_shen_ecs::convert::to_vector;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{DeshretObeliskChestInfo, DeshretObeliskChestInfoNotify, Retcode};
use open_shen_protobuf::Message;
use open_shen_types::{ConfigId, GroupId, Uid};
use open_shen_world_group::group::{FromGroup, Group};
use open_shen_world_group::load::{block_group_scene, group_script};
use open_shen_world_group::scripts::oneoff_gather::dead_oneoff_gadgets;
use open_shen_world_scene::events::SceneInitFinished;

use crate::interact::{InteractPlan, apply, is_guest};
use crate::proto::MarkedObeliskCompBin;

pub const MARKED_OBELISK: PersistEntry = PersistEntry {
    tag: "world-gadget/marked-obelisk",
    scope: PersistScope::WorldOwner,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<MarkedObelisk>,
    save,
    load,
};

/// The argument ids of the gadget's script.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct DeshretObelisk(pub Vec<u32>);

/// On the world owner: the obelisk whose chests the map shows, one at a time.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarkedObelisk {
    pub group_id: GroupId,
    pub config_id: ConfigId,
}

/// Only the world's owner may use one, and not the one already marked.
pub(crate) fn check(world: &World, uid: Uid, gadget: Entity) -> Result<(), Retcode> {
    if is_guest(world, uid) {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }

    if placed(world, gadget).is_some_and(|obelisk| marked(world) == Some(obelisk)) {
        return Err(Retcode::DESHRET_OBELISK_DUPLICATE_INTERACT);
    }

    Ok(())
}

/// Shows its chests to the whole world, as long as one is left to open.
pub fn reveal(world: &mut World, plan: InteractPlan) -> Result<(), Retcode> {
    let obelisk = placed(world, plan.gadget).ok_or(Retcode::FAIL)?;
    let notify = chests(world, obelisk);
    if notify.chest_info_list.is_empty() {
        return Err(Retcode::DESHRET_OBELISK_NO_AVAIL_CHEST);
    }

    let owner = owner(world).ok_or(Retcode::FAIL)?;
    world.entity_mut(owner).insert(obelisk);
    send(world, Recipient::World { except: None }, notify);
    apply(world, plan);

    Ok(())
}

/// Sent even when empty, so a guest loses the marks of its own world.
pub(crate) fn on_scene_init_finished(world: &mut World, event: &SceneInitFinished) {
    let notify = marked(world)
        .map(|obelisk| chests(world, obelisk))
        .unwrap_or_default();
    send(world, Recipient::Player(event.uid), notify);
}

fn owner(world: &World) -> Option<Entity> {
    let uid = world.resource::<WorldOwner>().uid;
    world.resource::<PlayerIndex>().get(uid)
}

fn marked(world: &World) -> Option<MarkedObelisk> {
    world.get::<MarkedObelisk>(owner(world)?).copied()
}

fn placed(world: &World, gadget: Entity) -> Option<MarkedObelisk> {
    let from = world.get::<FromGroup>(gadget)?;
    let group_id = world.get::<Group>(from.group)?.key.group;

    Some(MarkedObelisk { group_id, config_id: from.config_id })
}

/// The chests the obelisk's first argument names and nobody opened yet.
fn chests(world: &mut World, obelisk: MarkedObelisk) -> DeshretObeliskChestInfoNotify {
    let data = world.resource::<GameData>().0.clone();
    let argument = obelisk_argument(world, obelisk);
    let row = argument.and_then(|id| data.gadget().deshret_obelisks.get(id));
    let mut notify = DeshretObeliskChestInfoNotify::default();
    let Some(row) = row else {
        return notify;
    };

    for &group_id in &row.group_id_list {
        let Some(scene_id) = block_group_scene(world, group_id) else {
            continue;
        };
        let Ok(script) = group_script(world, scene_id, group_id) else {
            continue;
        };

        let opened = dead_oneoff_gadgets(world, scene_id, group_id);
        let left = script.gadgets.iter().filter(|gadget| {
            row.gadget_id_list.contains(&gadget.gadget_id) && !opened.contains(&gadget.config_id)
        });
        let infos = left.map(|chest| DeshretObeliskChestInfo {
            pos: Some(to_vector(chest.pos)),
            scene_id: scene_id.0,
            group_id: group_id.0,
            config_id: chest.config_id.0,
            ..DeshretObeliskChestInfo::default()
        });
        notify.chest_info_list.extend(infos);
    }

    notify
}

/// Read from the script: at a login the obelisk itself may be out of range.
fn obelisk_argument(world: &mut World, obelisk: MarkedObelisk) -> Option<u32> {
    let scene_id = block_group_scene(world, obelisk.group_id)?;
    let script = group_script(world, scene_id, obelisk.group_id).ok()?;
    let gadget = script
        .gadgets
        .iter()
        .find(|gadget| gadget.config_id == obelisk.config_id)?;

    gadget.arguments.first().copied()
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let obelisk = cx.root().get::<MarkedObelisk>();
    let bin = obelisk.map_or_else(MarkedObeliskCompBin::default, |obelisk| {
        MarkedObeliskCompBin {
            group_id: obelisk.group_id.0,
            config_id: obelisk.config_id.0,
            ..MarkedObeliskCompBin::default()
        }
    });
    bin.encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = MarkedObeliskCompBin::decode(bytes)?;
    if bin.group_id == 0 {
        return Ok(());
    }

    let obelisk = MarkedObelisk {
        group_id: GroupId(bin.group_id),
        config_id: ConfigId(bin.config_id),
    };
    let root = cx.root();
    cx.world().entity_mut(root).insert(obelisk);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::InteractType;
    use open_shen_proto::game::scene_entity_info;
    use open_shen_proto::game::scene_gadget_info::Content;
    use open_shen_types::Vec3;
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::scene::SceneRoot;

    use super::*;
    use crate::interact::{InteractOp, plan};
    use crate::testing::{CHEST, GUEST, Harness, OBELISK, OBELISK_ARGUMENT, OWNER, PLAIN};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const GROUP: GroupId = GroupId(7);

    /// Chests 2 and 3 are the obelisk's, gadget 4 is no chest.
    fn harness() -> (Harness, Entity, Entity) {
        let at = "pos = { x = 150, y = 0, z = 150 }, level = 1";
        let source = format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {OBELISK}, {at}, arguments = {{ {OBELISK_ARGUMENT} }} }},\n\
               {{ config_id = 2, gadget_id = {CHEST}, {at}, isOneoff = true }},\n\
               {{ config_id = 3, gadget_id = {CHEST}, {at}, isOneoff = true }},\n\
               {{ config_id = 4, gadget_id = {PLAIN}, {at} }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2, 3, 4 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(GROUP.0, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness
            .group(scene, GROUP.0)
            .expect("loaded around the anchor");
        let obelisk = harness.gadget(group, 1).unwrap();

        (harness, group, obelisk)
    }

    fn open_chest(harness: &mut Harness, group: Entity, config: u32) {
        let chest = harness.gadget(group, config).unwrap();
        let id = harness.entity_id(chest);
        let player = harness.player(OWNER);
        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();
        apply(&mut harness.world, planned);
        harness.settle();
    }

    fn touch(harness: &mut Harness, obelisk: Entity) -> Result<(), Retcode> {
        let id = harness.entity_id(obelisk);
        let player = harness.player(OWNER);
        let planned = plan(&harness.world, player, id, InteractOp::Finish)?;
        assert_eq!(planned.kind.code(), InteractType::DESHRET_OBELISK);
        reveal(&mut harness.world, planned)?;
        harness.settle();

        Ok(())
    }

    fn marks(harness: &mut Harness) -> Vec<(Recipient, Vec<u32>)> {
        let sent = harness.sent::<DeshretObeliskChestInfoNotify>();
        sent.into_iter()
            .map(|(to, notify)| {
                let chests = notify.chest_info_list.iter();
                (to, chests.map(|chest| chest.config_id).collect())
            })
            .collect()
    }

    #[test]
    fn an_obelisk_marks_its_unopened_chests_for_the_world_and_only_once() {
        let (mut harness, group, obelisk) = harness();
        open_chest(&mut harness, group, 2);
        harness.sent::<DeshretObeliskChestInfoNotify>();

        assert_eq!(touch(&mut harness, obelisk), Ok(()));

        let everyone = Recipient::World { except: None };
        assert_eq!(marks(&mut harness), [(everyone, vec![3])]);
        let again = touch(&mut harness, obelisk);
        assert_eq!(again, Err(Retcode::DESHRET_OBELISK_DUPLICATE_INTERACT));
    }

    #[test]
    fn an_obelisk_with_every_chest_opened_is_refused_and_not_marked() {
        let (mut harness, group, obelisk) = harness();
        open_chest(&mut harness, group, 2);
        open_chest(&mut harness, group, 3);

        let touched = touch(&mut harness, obelisk);

        assert_eq!(touched, Err(Retcode::DESHRET_OBELISK_NO_AVAIL_CHEST));
        assert_eq!(marked(&harness.world), None);
    }

    #[test]
    fn a_guest_cannot_touch_an_obelisk_but_sees_the_owners_marks_on_entry() {
        let (mut harness, _, obelisk) = harness();
        let scene = harness.world.get::<InScene>(obelisk).unwrap().scene;
        let scene_id = harness.world.get::<SceneRoot>(scene).unwrap().id;
        touch(&mut harness, obelisk).unwrap();
        harness.add_guest();
        harness.enter(GUEST, scene, AT);
        let id = harness.entity_id(obelisk);
        let guest = plan(
            &harness.world,
            harness.player(GUEST),
            id,
            InteractOp::Finish,
        );
        harness.sent::<DeshretObeliskChestInfoNotify>();

        emit(
            &mut harness.world,
            SceneInitFinished { uid: GUEST, scene_id },
        );
        harness.settle();

        assert_eq!(guest.err(), Some(Retcode::NOT_IN_SELF_SCENE));
        assert_eq!(
            marks(&mut harness),
            [(Recipient::Player(GUEST), vec![2, 3])]
        );
    }

    #[test]
    fn the_marked_obelisk_is_saved_with_its_owner() {
        let (mut harness, _, obelisk) = harness();
        touch(&mut harness, obelisk).unwrap();
        let held = marked(&harness.world);

        let envelope = harness.log_out_saved(OWNER);
        let mut relogged = Harness::new(&[]);
        relogged.restore_owner(&envelope);

        assert!(held.is_some());
        assert_eq!(marked(&relogged.world), held);
    }

    #[test]
    fn an_obelisk_shows_its_arguments() {
        let (harness, _, obelisk) = harness();
        let mut info = open_shen_proto::game::SceneEntityInfo::default();
        crate::gadget::scene_gadget_info(&harness.world, obelisk, &mut info);
        let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity else {
            panic!("a gadget's info");
        };

        let Some(Content::DeshretObeliskGadgetInfo(shown)) = gadget.content else {
            panic!("an obelisk's info");
        };
        assert_eq!(shown.argument_list, [OBELISK_ARGUMENT]);
    }
}
