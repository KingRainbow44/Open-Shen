//! Official `UIInteractComp`: a `UIInteractGadget`'s menu option, raised on its group.

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::Retcode;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::ids::InScene;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiInteract;

/// `EVENT_SELECT_UIINTERACT` with the option as `param1`; -1 off a group, as official.
pub fn select(
    world: &mut World,
    player: Entity,
    gadget: Entity,
    ui_interact_id: u32,
) -> Result<(), Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let from = world
        .get::<FromGroup>(gadget)
        .copied()
        .ok_or(Retcode::FAIL)?;
    let evt = ScriptEvent {
        param1: ui_interact_id.into(),
        source_eid: world.get::<InScene>(gadget).map(|in_scene| in_scene.id),
        uid: Some(uid),
        ..ScriptEvent::default()
    };
    let target = GroupTarget::Group(from.group);
    raise(
        world,
        GroupEvent::new(EventType::SelectUiinteract, target, evt),
    );

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::testing::{Harness, OWNER, UI_BOARD};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn source() -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {UI_BOARD}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{\n\
               {{ config_id = 11, name = \"ui\", event = EventType.EVENT_SELECT_UIINTERACT, \
                  source = \"\", action = \"action_ui\", trigger_count = 0 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"ui\" }}, rand_weight = 100 }} }}\n\
             function action_ui(context, evt)\n\
               Record(context, \"ui \" .. evt.param1 .. \" \" .. evt.uid)\n\
             end\n"
        )
    }

    #[test]
    fn a_selected_option_raises_its_id_on_the_boards_group() {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let board = harness.gadget(group, 1).unwrap();
        harness.log();
        let player = harness.player(OWNER);

        assert_eq!(harness.world.get::<UiInteract>(board), Some(&UiInteract));
        assert_eq!(select(&mut harness.world, player, board, 1), Ok(()));
        harness.settle();

        assert_eq!(harness.log(), [format!("7 ui 1 {}", OWNER.0)]);
    }
}
