use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_proto::game::DungeonShowReminderNotify;
use open_shen_types::{Uid, Vec3};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::team::CurrentAvatar;

use super::bad;
use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "ShowReminder", show_reminder)?;
    bind(lua, lib, "ShowReminderRadius", show_reminder_radius)
}

/// Official `Scene::notifyAllPlayer`; the id wraps like official's `unsigned int` cast.
fn show_reminder(cx: &mut ScriptCx, reminder_id: i64) -> Result<i64, ScriptError> {
    let notify = DungeonShowReminderNotify {
        reminder_id: reminder_id as u32,
        ..DungeonShowReminderNotify::default()
    };
    let to = Recipient::Scene {
        scene: cx.frame.scene,
        except: None,
    };
    send(cx.world, to, notify);
    Ok(0)
}

/// `(reminder_id, {x, y, z}, radius)`: players whose current avatar is closer than `radius`.
fn show_reminder_radius(
    cx: &mut ScriptCx,
    (reminder_id, center, radius): (i64, Table, u32),
) -> Result<i64, ScriptError> {
    if radius == 0 {
        return Err(ScriptError::BadArgument {
            name: "radius",
            message: "0".into(),
        });
    }
    let axis = |name: &'static str| -> Result<f32, ScriptError> {
        let value: Option<f32> = center.get(name).map_err(|error| bad("center", &error))?;
        value.ok_or_else(|| ScriptError::BadArgument {
            name: "center",
            message: format!("no {name}"),
        })
    };
    let center = Vec3::new(axis("x")?, axis("y")?, axis("z")?);
    let uids = players_within(cx.world, cx.frame.scene, center, radius as f32);
    if !uids.is_empty() {
        let notify = DungeonShowReminderNotify {
            reminder_id: reminder_id as u32,
            ..DungeonShowReminderNotify::default()
        };
        send(cx.world, Recipient::Players(uids), notify);
    }
    Ok(0)
}

fn players_within(world: &World, scene: Entity, center: Vec3, radius: f32) -> Vec<Uid> {
    let Some(mut avatars) = world.try_query_filtered::<(Entity, &Transform), With<CurrentAvatar>>()
    else {
        return Vec::new();
    };
    let mut uids: Vec<Uid> = avatars
        .iter(world)
        .filter(|(_, transform)| transform.pos.distance(center) < radius)
        .filter_map(|(avatar, _)| owner_of(world, avatar))
        .filter(|(player, _)| {
            world
                .get::<ScenePresence>(*player)
                .is_some_and(|presence| presence.scene == scene)
        })
        .map(|(_, uid)| uid)
        .collect();
    uids.sort();
    uids
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_proto::game::DungeonShowReminderNotify;
    use open_shen_types::{Uid, Vec3};
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::entity::Transform;
    use open_shen_world_scene::team::CurrentAvatar;

    use crate::testing::{Harness, OWNER, group_script};

    const AVATAR: Vec3 = Vec3::new(100.0, 0.0, 100.0);

    /// Owner, a sceneless player and an other-scene player at `AVATAR`; log and who got the id.
    fn reminders(call: &str, reminder_id: u32) -> (Vec<String>, Vec<Recipient>) {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{call}\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.enter_owner();
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        let elsewhere = harness.world.spawn_empty().id();
        let mut presence = *harness.world.get::<ScenePresence>(owner).unwrap();
        presence.scene = elsewhere;
        let away = harness.world.spawn((PlayerUid(Uid(2)), presence)).id();
        let outside = harness.world.spawn(PlayerUid(Uid(3))).id();
        let transform = Transform {
            pos: AVATAR,
            rot: Vec3::ZERO,
        };
        for player in [owner, away, outside] {
            harness
                .world
                .spawn((CurrentAvatar, transform, ChildOf(player)));
        }
        harness.world.resource_mut::<Outbox>().take();
        harness.notify(group);
        let reminder = DungeonShowReminderNotify {
            reminder_id,
            ..DungeonShowReminderNotify::default()
        };
        let packet = reminder.into();
        let sent = harness.world.resource_mut::<Outbox>().take();
        let to = sent
            .into_iter()
            .filter(|outbound| outbound.packet == packet)
            .map(|outbound| outbound.to)
            .collect();
        (harness.log(), to)
    }

    #[test]
    fn show_reminder_radius_reaches_only_players_whose_avatar_is_inside() {
        let (log, to) = reminders(
            "Record(context, ScriptLib.ShowReminderRadius(context, 5, { x = 100, y = 0, z = 110 }, 20))\n\
             Record(context, ScriptLib.ShowReminderRadius(context, 5, { x = 100, y = 0, z = 130 }, 20))",
            5,
        );
        assert_eq!(log, ["7 0", "7 0"]);
        assert_eq!(to, [Recipient::Players(vec![OWNER])]);
    }

    #[test]
    fn show_reminder_radius_needs_a_radius_and_a_full_center() {
        let (log, to) = reminders(
            "Record(context, ScriptLib.ShowReminderRadius(context, 5, { x = 100, y = 0, z = 100 }, 0))\n\
             Record(context, ScriptLib.ShowReminderRadius(context, 5, { x = 100, z = 100 }, 20))",
            5,
        );
        assert_eq!(log, ["7 -1", "7 -1"]);
        assert!(to.is_empty(), "{to:?}");
    }

    #[test]
    fn a_negative_reminder_id_wraps_to_u32_as_official_casts_it() {
        let (log, to) = reminders(
            "Record(context, ScriptLib.ShowReminderRadius(context, -1074246794, { x = 100, y = 0, z = 100 }, 20))\n\
             Record(context, ScriptLib.ShowReminder(context, -1074246794))",
            3_220_720_502,
        );
        assert_eq!(log, ["7 0", "7 0"]);
        assert_eq!(to.len(), 2, "{to:?}");
        assert_eq!(to[0], Recipient::Players(vec![OWNER]));
        assert!(
            matches!(to[1], Recipient::Scene { except: None, .. }),
            "{to:?}"
        );
    }
}
