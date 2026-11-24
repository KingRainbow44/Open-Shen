//! Official `GadgetViewComp`: a viewpoint, viewed once to unlock its archive entry.

use open_shen_ecs::prelude::*;
use open_shen_types::{ConfigId, GroupId, SceneId, Uid};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::SceneRoot;

use crate::gadget::{leave_dead, report_death};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct View;

/// Official `ViewSceneryEvent`, to the viewing player; ids are 0 outside any group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneryViewed {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
}

impl Event for SceneryViewed {}

/// Official order: the event, the group death (`ANY_GADGET_DIE`), then dead and `VISION_DIE`.
pub(crate) fn view(world: &mut World, gadget: Entity, uid: Uid) {
    let in_scene = world.get::<InScene>(gadget).copied();
    let scene_id = in_scene
        .and_then(|in_scene| world.get::<SceneRoot>(in_scene.scene))
        .map_or(SceneId(0), |root| root.id);
    let from = world.get::<FromGroup>(gadget).copied();

    let viewed = SceneryViewed {
        uid,
        scene_id,
        group_id: from.map_or(GroupId(0), |from| from.group_id),
        config_id: from.map_or(ConfigId(0), |from| from.config_id),
    };
    emit(world, viewed);

    if let Some(from) = from {
        report_death(
            world,
            gadget,
            from,
            in_scene.map(|in_scene| in_scene.id),
            None,
        );
    }
    leave_dead(world, gadget);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{InteractType, Retcode, SceneEntityInfo, scene_entity_info};
    use open_shen_resources::{SceneTables, ViewpointOneoffRow, ViewpointOneoffs};
    use open_shen_types::Vec3;
    use open_shen_world_group::group::{Group, MemberKind};
    use open_shen_world_group::load::{UnloadReason, unload_group};
    use open_shen_world_group::records::GroupRecords;
    use open_shen_world_group::suite::{ChestRecords, set_suite};

    use super::*;
    use crate::gadget::scene_gadget_info;
    use crate::interact::{InteractEffect, InteractKind, InteractOp, InteractReward, apply, plan};
    use crate::testing::{GUEST, Harness, OWNER, VIEWPOINT, pack, scene_tables};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn source() -> String {
        source_with(", isOneoff = true")
    }

    fn source_with(oneoff: &str) -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {VIEWPOINT}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1{oneoff} }} }}\n\
             triggers = {{\n\
               {{ config_id = 11, name = \"died\", event = EventType.EVENT_ANY_GADGET_DIE, \
                  source = \"\", action = \"action_died\", trigger_count = 0 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"died\" }}, rand_weight = 100 }} }}\n\
             function action_died(context, evt) Record(context, \"died \" .. evt.param1) end\n"
        )
    }

    fn harness() -> (Harness, Entity, Entity) {
        let source = source();
        entered(Harness::new(&[(7, AT, source.as_str())]))
    }

    /// A viewpoint without `isOneoff`, which `oneoffs` may list.
    fn plain_harness(oneoffs: Vec<ViewpointOneoffRow>) -> (Harness, Entity, Entity) {
        let source = source_with("");
        let mut data = pack();
        data.set_scene(SceneTables {
            viewpoint_oneoffs: ViewpointOneoffs::from_rows("Server/ViewpointOneoff.json", oneoffs)
                .unwrap(),
            ..scene_tables()
        });

        entered(Harness::with_data(&[(7, AT, source.as_str())], data))
    }

    fn entered(mut harness: Harness) -> (Harness, Entity, Entity) {
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let viewpoint = harness.gadget(group, 1).unwrap();
        harness.log();

        (harness, group, viewpoint)
    }

    fn view_as(harness: &mut Harness, uid: Uid, viewpoint: Entity) -> Result<(), Retcode> {
        let player = harness.player(uid);
        let id = harness.entity_id(viewpoint);
        let planned = plan(&harness.world, player, id, InteractOp::Finish)?;
        apply(&mut harness.world, planned);
        harness.settle();

        Ok(())
    }

    #[test]
    fn a_viewpoint_plans_a_view_with_no_cost_or_reward() {
        let (harness, _, viewpoint) = harness();
        let player = harness.player(OWNER);
        let id = harness.entity_id(viewpoint);
        let planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();

        assert_eq!(planned.kind, InteractKind::View);
        assert_eq!(planned.kind.code(), InteractType::VIEW);
        assert_eq!(planned.effect, InteractEffect::View);
        assert_eq!(planned.cost, None);
        assert_eq!(planned.reward, InteractReward::None);
    }

    #[test]
    fn a_start_op_leaves_the_viewpoint_standing() {
        let (mut harness, group, viewpoint) = harness();
        let player = harness.player(OWNER);
        let id = harness.entity_id(viewpoint);
        let started = plan(&harness.world, player, id, InteractOp::Start).unwrap();
        assert_eq!(started.kind, InteractKind::View);
        assert_eq!(started.effect, InteractEffect::None);

        apply(&mut harness.world, started);
        harness.settle();

        assert_eq!(harness.gadget(group, 1), Some(viewpoint));
        assert!(harness.events::<SceneryViewed>().is_empty());
    }

    #[test]
    fn viewing_reports_the_scene_group_and_config_to_the_viewer() {
        let (mut harness, _, viewpoint) = harness();
        view_as(&mut harness, OWNER, viewpoint).unwrap();
        let viewed = SceneryViewed {
            uid: OWNER,
            scene_id: SceneId(3),
            group_id: GroupId(7),
            config_id: ConfigId(1),
        };
        assert_eq!(harness.events::<SceneryViewed>(), [viewed]);
    }

    #[test]
    fn a_guest_may_view_the_owners_viewpoint() {
        let (mut harness, _, viewpoint) = harness();
        harness.add_guest();
        let scene = harness.world.get::<InScene>(viewpoint).unwrap().scene;
        harness.enter(GUEST, scene, AT);

        view_as(&mut harness, GUEST, viewpoint).unwrap();
        let viewed = harness.events::<SceneryViewed>();
        assert_eq!(viewed.len(), 1);
        assert_eq!(viewed[0].uid, GUEST);
    }

    #[test]
    fn a_viewed_viewpoint_dies_then_leaves() {
        let (mut harness, _, viewpoint) = harness();
        let id = harness.entity_id(viewpoint);
        view_as(&mut harness, OWNER, viewpoint).unwrap();
        harness.assert_died_then_left(id);
        assert!(harness.world.get_entity(viewpoint).is_err());
    }

    #[test]
    fn viewing_raises_any_gadget_die() {
        let (mut harness, _, viewpoint) = harness();
        view_as(&mut harness, OWNER, viewpoint).unwrap();
        assert_eq!(harness.log(), ["7 died 1"]);
    }

    #[test]
    fn a_viewed_one_off_viewpoint_stays_gone_after_its_group_reloads() {
        let (mut harness, group, viewpoint) = harness();
        view_as(&mut harness, OWNER, viewpoint).unwrap();
        let key = (MemberKind::Gadget, ConfigId(1));
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.oneoff_dead.contains_key(&key));

        let scene = harness.world.get::<Group>(group).unwrap().key.scene;
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        let group = harness.load(scene, 7);
        assert!(harness.gadget(group, 1).is_none());
    }

    fn reload(harness: &mut Harness, group: Entity) -> Entity {
        let scene = harness.world.get::<Group>(group).unwrap().key.scene;
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();

        harness.load(scene, 7)
    }

    #[test]
    fn a_viewpoint_without_one_off_stays_gone_after_a_reload_but_not_a_suite_refresh() {
        let (mut harness, group, viewpoint) = plain_harness(Vec::new());
        view_as(&mut harness, OWNER, viewpoint).unwrap();
        let group = reload(&mut harness, group);
        assert!(harness.gadget(group, 1).is_none());

        set_suite(&mut harness.world, group, 1, ChestRecords::Keep).unwrap();
        harness.settle();
        assert!(harness.gadget(group, 1).is_some());
    }

    #[test]
    fn a_viewpoint_the_overlay_lists_stays_gone_after_a_suite_refresh_and_a_reload() {
        let listed = ViewpointOneoffRow {
            group_id: GroupId(7),
            config_id: ConfigId(1),
        };
        let (mut harness, group, viewpoint) = plain_harness(vec![listed]);
        view_as(&mut harness, OWNER, viewpoint).unwrap();
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(
            records
                .oneoff_dead
                .contains_key(&(MemberKind::Gadget, ConfigId(1)))
        );

        set_suite(&mut harness.world, group, 1, ChestRecords::Keep).unwrap();
        harness.settle();
        assert!(harness.gadget(group, 1).is_none());
        let group = reload(&mut harness, group);
        assert!(harness.gadget(group, 1).is_none());
    }

    #[test]
    fn a_viewpoint_shows_its_gadget_id_as_its_interact_id() {
        let (harness, _, viewpoint) = harness();
        let mut info = SceneEntityInfo::default();
        scene_gadget_info(&harness.world, viewpoint, &mut info);
        let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity else {
            panic!("no gadget member");
        };

        assert_eq!(gadget.interact_id, VIEWPOINT.0);
    }
}
