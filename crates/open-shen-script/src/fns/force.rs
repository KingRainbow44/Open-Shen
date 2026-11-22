use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_player_core::scene_progress::{ForceState, scene_points, set_forces};
use open_shen_world_scene::area::{lock_instance_force, unlock_instance_force};
use open_shen_world_scene::scene::SceneRoot;

use super::{owner_player, status};
use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "UnlockForce", unlock_force)?;
    bind(lua, lib, "LockForce", lock_force)
}

fn unlock_force(cx: &mut ScriptCx, force_id: u32) -> Result<i64, ScriptError> {
    set_force(cx, force_id, ForceState::Unlocked)
}

fn lock_force(cx: &mut ScriptCx, force_id: u32) -> Result<i64, ScriptError> {
    set_force(cx, force_id, ForceState::Locked)
}

/// Official `Scene::unlockForce` or `lockForce`, -1 when the set does not change.
fn set_force(cx: &mut ScriptCx, force_id: u32, state: ForceState) -> Result<i64, ScriptError> {
    let scene = cx.frame.scene;
    let root = cx
        .world
        .get::<SceneRoot>(scene)
        .copied()
        .ok_or(ScriptError::BadArgument {
            name: "context",
            message: "no scene".to_owned(),
        })?;
    if !root.kind.is_player_scene() {
        let changed = match state {
            ForceState::Unlocked => unlock_instance_force(cx.world, scene, force_id),
            ForceState::Locked => lock_instance_force(cx.world, scene, force_id),
        };
        return Ok(status(changed));
    }

    let owner = owner_player(cx)?;
    let unlocked = scene_points(cx.world, owner, root.id)
        .is_some_and(|points| points.forces.contains(&force_id));
    if unlocked == (state == ForceState::Unlocked) {
        return Ok(status(false));
    }

    set_forces(cx.world, owner, root.id, &[force_id], state);

    Ok(status(true))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_ecs::prelude::*;
    use open_shen_player_core::scene_progress::scene_points;
    use open_shen_proto::Packet;
    use open_shen_proto::game::{SceneForceLockNotify, SceneForceUnlockNotify};
    use open_shen_types::SceneId;
    use open_shen_world_scene::area::scene_forces;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::scene::SceneRoot;

    use crate::testing::{Harness, OWNER, group_script};

    const CALLS: &str = "Record(context, ScriptLib.UnlockForce(context, 8))\n\
         Record(context, ScriptLib.UnlockForce(context, 8))\n\
         Record(context, ScriptLib.LockForce(context, 8))\n\
         Record(context, ScriptLib.LockForce(context, 8))\n\
         Record(context, ScriptLib.UnlockForce(context, 9))";

    /// Runs `CALLS` once from group 7 of a scene of `kind`; the harness, log and what went out.
    fn run(kind: SceneKind) -> (Harness, Vec<String>, Vec<(Recipient, Packet)>) {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{CALLS}\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness
            .world
            .get_mut::<SceneRoot>(harness.scene)
            .unwrap()
            .kind = kind;
        harness.world.resource_mut::<Outbox>().take();

        harness.notify(group);

        let sent = harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| (outbound.to, outbound.packet))
            .collect();
        let log = harness.log();

        (harness, log, sent)
    }

    #[test]
    fn force_calls_move_the_owners_forces_in_a_player_scene() {
        let (harness, log, _) = run(SceneKind::BigWorld);

        assert_eq!(log, ["7 0", "7 -1", "7 0", "7 -1", "7 0"]);
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        let points = scene_points(&harness.world, owner, SceneId(3)).unwrap();
        assert_eq!(points.forces, BTreeSet::from([9]));
    }

    #[test]
    fn force_calls_move_the_instance_forces_in_a_dungeon() {
        let (harness, log, sent) = run(SceneKind::Dungeon);

        assert_eq!(log, ["7 0", "7 -1", "7 0", "7 -1", "7 0"]);
        assert_eq!(
            scene_forces(&harness.world, harness.scene),
            BTreeSet::from([9])
        );
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        assert!(scene_points(&harness.world, owner, SceneId(3)).is_none());
        let to = Recipient::Scene {
            scene: harness.scene,
            except: None,
        };
        let unlock = |force| -> Packet {
            SceneForceUnlockNotify {
                force_id_list: vec![force],
                is_add: true,
                ..SceneForceUnlockNotify::default()
            }
            .into()
        };
        let lock = SceneForceLockNotify {
            force_id_list: vec![8],
            ..SceneForceLockNotify::default()
        };
        assert_eq!(
            sent,
            [
                (to.clone(), unlock(8)),
                (to.clone(), lock.into()),
                (to, unlock(9))
            ]
        );
    }
}
