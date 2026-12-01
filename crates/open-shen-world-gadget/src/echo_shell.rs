//! Official `EchoShellComp`: a shell picked up, or played, for the echo shell activity.

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::Retcode;
use open_shen_types::Uid;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::ids::InScene;

use crate::gadget::{leave_dead, report_death};
use crate::interact::is_guest;

/// The shell's row id, official `voice_id`: the script's first argument, else 0.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct EchoShell {
    pub voice_id: u32,
}

/// What the activity made of a finished interact, as the gadget acts on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellAct {
    /// A plain echo: the gadget dies out of its group.
    Picked,
    /// `EVENT_ECHO_SHELL_INTERACT` on its group; the gadget stays.
    Played { shell_type: u32, reminder: u32 },
}

/// Official `interactCheck`'s first half: only the scene's owner (else -1); the seam asks 860.
pub(crate) fn check(world: &World, uid: Uid) -> Result<(), Retcode> {
    if is_guest(world, uid) {
        return Err(Retcode::FAIL);
    }
    Ok(())
}

/// Official `interact` past its activity checks, which the seam has already run.
pub(crate) fn act(world: &mut World, gadget: Entity, uid: Uid, act: ShellAct) {
    let Some(from) = world.get::<FromGroup>(gadget).copied() else {
        return;
    };
    let source_eid = world.get::<InScene>(gadget).map(|in_scene| in_scene.id);

    match act {
        ShellAct::Picked => {
            report_death(world, gadget, from, source_eid, None);
            leave_dead(world, gadget);
        }
        ShellAct::Played {
            shell_type,
            reminder,
        } => {
            let evt = ScriptEvent {
                param1: from.config_id.0.into(),
                param2: shell_type.into(),
                param3: reminder.into(),
                source_eid,
                uid: Some(uid),
                ..ScriptEvent::default()
            };
            let target = GroupTarget::Group(from.group);
            raise(
                world,
                GroupEvent::new(EventType::EchoShellInteract, target, evt),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::scene_gadget_info::Content;
    use open_shen_proto::game::{InteractType, SceneEntityInfo, scene_entity_info};
    use open_shen_types::Vec3;

    use super::*;
    use crate::gadget::scene_gadget_info;
    use crate::interact::{InteractEffect, InteractKind, InteractOp, apply, plan};
    use crate::testing::{ECHO_CONCH, GUEST, Harness, OWNER};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const VOICE: u32 = 40;

    fn source() -> String {
        format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {ECHO_CONCH}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, arguments = {{ {VOICE} }} }},\n\
               {{ config_id = 2, gadget_id = {ECHO_CONCH}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1 }},\n\
             }}\n\
             triggers = {{\n\
               {{ config_id = 11, name = \"died\", event = EventType.EVENT_ANY_GADGET_DIE, \
                  source = \"\", action = \"action_died\", trigger_count = 0 }},\n\
               {{ config_id = 12, name = \"played\", event = EventType.EVENT_ECHO_SHELL_INTERACT, \
                  source = \"\", action = \"action_played\", trigger_count = 0 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2 }}, triggers = {{ \"died\", \"played\" }}, \
                rand_weight = 100 }} }}\n\
             function action_died(context, evt) Record(context, \"died \" .. evt.param1) end\n\
             function action_played(context, evt)\n\
               Record(context, \"played \" .. evt.param1 .. \" \" .. evt.param2 .. \" \" \
                 .. evt.param3 .. \" \" .. evt.uid)\n\
             end\n"
        )
    }

    fn harness() -> (Harness, Entity, Entity) {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let shell = harness.gadget(group, 1).unwrap();
        harness.log();

        (harness, group, shell)
    }

    fn finish(harness: &mut Harness, shell: Entity, shell_act: ShellAct) {
        let player = harness.player(OWNER);
        let id = harness.entity_id(shell);
        let mut planned = plan(&harness.world, player, id, InteractOp::Finish).unwrap();
        planned.effect = InteractEffect::EchoShell(shell_act);
        apply(&mut harness.world, planned);
        harness.settle();
    }

    #[test]
    fn an_echo_shell_takes_its_first_argument_and_shows_it_as_its_shell() {
        let (harness, group, shell) = harness();
        let bare = harness.gadget(group, 2).unwrap();
        let mut info = SceneEntityInfo::default();
        scene_gadget_info(&harness.world, shell, &mut info);
        let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity else {
            panic!("a gadget's info");
        };

        assert_eq!(
            harness.world.get::<EchoShell>(shell),
            Some(&EchoShell { voice_id: VOICE })
        );
        assert_eq!(
            harness.world.get::<EchoShell>(bare),
            Some(&EchoShell { voice_id: 0 })
        );
        let Some(Content::ShellInfo(shell_info)) = gadget.content else {
            panic!("an echo shell's info");
        };
        assert_eq!(shell_info.shell_id, VOICE);
    }

    #[test]
    fn the_owner_plans_an_echo_shell_interact_and_a_guest_fails() {
        let (mut harness, _, shell) = harness();
        harness.add_guest();
        let scene = harness
            .world
            .get::<open_shen_world_scene::ids::InScene>(shell)
            .unwrap()
            .scene;
        harness.enter(GUEST, scene, AT);
        let id = harness.entity_id(shell);

        let owner = plan(&harness.world, harness.player(OWNER), id, InteractOp::Start).unwrap();
        let guest = plan(&harness.world, harness.player(GUEST), id, InteractOp::Start);

        assert_eq!(owner.kind, InteractKind::EchoShell);
        assert_eq!(owner.kind.code(), InteractType::ECHO_SHELL);
        assert_eq!(owner.effect, InteractEffect::None);
        assert_eq!(guest.err(), Some(Retcode::FAIL));
    }

    #[test]
    fn a_picked_echo_shell_dies_out_of_its_group() {
        let (mut harness, group, shell) = harness();
        let id = harness.entity_id(shell);

        finish(&mut harness, shell, ShellAct::Picked);

        assert_eq!(harness.log(), ["7 died 1"]);
        harness.assert_died_then_left(id);
        assert!(harness.gadget(group, 1).is_none());
    }

    #[test]
    fn a_played_echo_shell_raises_its_interact_event_and_stays() {
        let (mut harness, group, shell) = harness();
        let played = ShellAct::Played {
            shell_type: 3,
            reminder: 1111271,
        };

        finish(&mut harness, shell, played);

        assert_eq!(harness.log(), [format!("7 played 1 3 1111271 {}", OWNER.0)]);
        assert_eq!(harness.gadget(group, 1), Some(shell));
    }
}
