use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_types::{ConfigId, PeerId, Uid};
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::member;
use open_shen_world_group::region::RegionMembers;
use open_shen_world_scene::authority::{Authority, force_authority};
use open_shen_world_scene::peer::peer_of;
use open_shen_world_scene::scene::players_in_scene;
use open_shen_world_scene::team::CurrentAvatar;
use tracing::debug;

use super::player::scene_player;
use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "ForceRefreshAuthorityByConfigId",
        force_refresh_authority_by_config_id,
    )?;
    bind(
        lua,
        lib,
        "TryReallocateEntityAuthority",
        try_reallocate_entity_authority,
    )
}

/// Official -1s: no such creature, one that cannot change, or `uid` not in this scene.
fn force_refresh_authority_by_config_id(
    cx: &mut ScriptCx,
    (config_id, uid): (u32, u32),
) -> Result<i64, ScriptError> {
    let creature = own_creature(cx, ConfigId(config_id))?;
    let peer = scene_peer(cx, Uid(uid)).ok_or(ScriptError::NoPlayer(Uid(uid)))?;
    if !force_authority(cx.world, creature, peer) {
        return Err(cannot_change(config_id));
    }

    Ok(0)
}

/// Official: 0 untouched when `uid` does not hold the creature, else -1 unless it moved.
fn try_reallocate_entity_authority(
    cx: &mut ScriptCx,
    (uid, config_id, region_config_id): (u32, u32, u32),
) -> Result<i64, ScriptError> {
    let uid = Uid(uid);
    let peer = scene_peer(cx, uid).ok_or(ScriptError::NoPlayer(uid))?;
    let creature = own_creature(cx, ConfigId(config_id))?;
    let held = cx.world.get::<Authority>(creature).map(|held| held.0);
    if held != Some(peer) {
        debug!("{uid:?} does not hold config id {config_id}, left as is");
        return Ok(0);
    }

    let group = cx.group()?;
    let region_config_id = ConfigId(region_config_id);
    let members = member(cx.world, group, MemberKind::Region, region_config_id)
        .and_then(|region| cx.world.get::<RegionMembers>(region))
        .ok_or(ScriptError::NoEntity {
            group_id: cx.frame.group_id,
            config_id: region_config_id,
        })?;
    let inside: Vec<Entity> = members.iter().collect();
    for other in players_in_scene(cx.world, cx.frame.scene) {
        if other == uid {
            continue;
        }
        let in_region =
            current_avatar(cx.world, other).is_some_and(|avatar| inside.contains(&avatar));
        let Some(other_peer) = peer_of(cx.world, other).filter(|_| in_region) else {
            continue;
        };
        if force_authority(cx.world, creature, other_peer) {
            return Ok(0);
        }
    }

    Err(ScriptError::BadArgument {
        name: "region_config_id",
        message: format!("no other player can take {config_id} in {region_config_id}"),
    })
}

/// Official `Group::findEntityByConfigId<Creature>` in the own group: a monster or a gadget.
fn own_creature(cx: &ScriptCx, config_id: ConfigId) -> Result<Entity, ScriptError> {
    let group = cx.group()?;
    [MemberKind::Monster, MemberKind::Gadget]
        .into_iter()
        .find_map(|kind| member(cx.world, group, kind, config_id))
        .ok_or(ScriptError::NoEntity {
            group_id: cx.frame.group_id,
            config_id,
        })
}

fn scene_peer(cx: &ScriptCx, uid: Uid) -> Option<PeerId> {
    scene_player(cx, uid.0)?;
    peer_of(cx.world, uid)
}

fn current_avatar(world: &World, uid: Uid) -> Option<Entity> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    let mut avatars = world.try_query_filtered::<Entity, With<CurrentAvatar>>()?;
    avatars
        .iter(world)
        .find(|avatar| owner_of(world, *avatar).is_some_and(|(owner, _)| owner == player))
}

fn cannot_change(config_id: u32) -> ScriptError {
    ScriptError::BadArgument {
        name: "config_id",
        message: format!("{config_id} cannot change authority here"),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_types::{ConfigId, PeerId, Uid, Vec3};
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_group::member;
    use open_shen_world_scene::authority::{Authority, AuthorityRule, force_authority};

    use crate::testing::Harness;

    const GUEST: Uid = Uid(20);

    /// Monster 1, gadget 2 and region 3 around (150, 0, 150); `EVENT_LUA_NOTIFY` runs `body`.
    fn group(body: &str) -> String {
        format!(
            r#"
monsters = {{ {{ config_id = 1, monster_id = 1, pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}
gadgets = {{ {{ config_id = 2, gadget_id = 2, pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}
regions = {{ {{ config_id = 3, shape = RegionShape.SPHERE, radius = 10, pos = {{ x = 150, y = 0, z = 150 }} }} }}
triggers = {{ {{ config_id = 100, name = "call", event = EventType.EVENT_LUA_NOTIFY, source = "",
    action = "action_call", trigger_count = 0 }} }}
init_config = {{ suite = 1 }}
suites = {{ {{ monsters = {{ 1 }}, gadgets = {{ 2 }}, regions = {{ 3 }}, triggers = {{ "call" }},
    rand_weight = 100 }} }}
function action_call(context, evt)
{body}
end
"#
        )
    }

    /// Group 7 loaded with the owner and a guest in the scene; the monster is a `Viewer`.
    fn harness(body: &str) -> (Harness, Entity, Entity) {
        let mut harness = Harness::new(&[(7, &group(body))]);
        let group = harness.load(7);
        harness.enter_owner();
        harness.enter_guest(GUEST);
        let monster = member(&harness.world, group, MemberKind::Monster, ConfigId(1)).unwrap();
        harness
            .world
            .entity_mut(monster)
            .insert(AuthorityRule::Viewer);

        (harness, group, monster)
    }

    /// The owner's peer takes the monster; after the last tick, so no refresh moves it again.
    fn owner_holds(harness: &mut Harness, monster: Entity) {
        assert!(force_authority(&mut harness.world, monster, PeerId(1)));
        harness.log();
    }

    fn holder(harness: &Harness, entity: Entity) -> Option<PeerId> {
        harness.world.get::<Authority>(entity).map(|held| held.0)
    }

    #[test]
    fn force_refresh_moves_a_viewer_creature_of_the_own_group_to_a_scene_player() {
        let (mut harness, group, monster) = harness(
            "Record(context, ScriptLib.ForceRefreshAuthorityByConfigId(context, 9, 20))\n\
             Record(context, ScriptLib.ForceRefreshAuthorityByConfigId(context, 2, 20))\n\
             Record(context, ScriptLib.ForceRefreshAuthorityByConfigId(context, 1, 99))\n\
             Record(context, ScriptLib.ForceRefreshAuthorityByConfigId(context, 1, 20))",
        );
        let gadget = member(&harness.world, group, MemberKind::Gadget, ConfigId(2)).unwrap();
        let gadget_holder = holder(&harness, gadget);

        harness.notify(group);
        assert_eq!(harness.log(), ["7 -1", "7 -1", "7 -1", "7 0"]);
        assert_eq!(holder(&harness, monster), Some(PeerId(2)));
        assert_eq!(holder(&harness, gadget), gadget_holder);
    }

    #[test]
    fn reallocate_gives_the_creature_to_another_player_standing_in_the_region() {
        let (mut harness, group, monster) =
            harness("Record(context, ScriptLib.TryReallocateEntityAuthority(context, 1, 1, 3))");
        harness.avatar(Vec3::new(600.0, 0.0, 600.0));
        let guest = harness.avatar_of(GUEST, Vec3::new(600.0, 0.0, 600.0));
        harness.tick();
        harness.walk(guest, Vec3::new(152.0, 0.0, 150.0));
        owner_holds(&mut harness, monster);

        harness.notify(group);
        assert_eq!(harness.log(), ["7 0"]);
        assert_eq!(holder(&harness, monster), Some(PeerId(2)));
    }

    #[test]
    fn reallocate_is_0_unchanged_for_a_player_without_the_authority() {
        let (mut harness, group, monster) =
            harness("Record(context, ScriptLib.TryReallocateEntityAuthority(context, 20, 1, 3))");
        let guest = harness.avatar_of(GUEST, Vec3::new(600.0, 0.0, 600.0));
        harness.tick();
        harness.walk(guest, Vec3::new(152.0, 0.0, 150.0));
        owner_holds(&mut harness, monster);

        harness.notify(group);
        assert_eq!(harness.log(), ["7 0"]);
        assert_eq!(holder(&harness, monster), Some(PeerId(1)));
    }

    #[test]
    fn reallocate_is_minus_one_on_a_miss_or_with_nobody_else_in_the_region() {
        let (mut harness, group, monster) = harness(
            "Record(context, ScriptLib.TryReallocateEntityAuthority(context, 99, 1, 3))\n\
             Record(context, ScriptLib.TryReallocateEntityAuthority(context, 1, 9, 3))\n\
             Record(context, ScriptLib.TryReallocateEntityAuthority(context, 1, 1, 9))\n\
             Record(context, ScriptLib.TryReallocateEntityAuthority(context, 1, 1, 3))",
        );
        let owner = harness.avatar(Vec3::new(600.0, 0.0, 600.0));
        harness.avatar_of(GUEST, Vec3::new(600.0, 0.0, 600.0));
        harness.tick();
        harness.walk(owner, Vec3::new(152.0, 0.0, 150.0));
        owner_holds(&mut harness, monster);

        harness.notify(group);
        assert_eq!(harness.log(), ["7 -1", "7 -1", "7 -1", "7 -1"]);
        assert_eq!(holder(&harness, monster), Some(PeerId(1)));
    }

    #[test]
    fn reallocate_is_minus_one_for_a_creature_that_cannot_change() {
        let (mut harness, group, monster) =
            harness("Record(context, ScriptLib.TryReallocateEntityAuthority(context, 1, 1, 3))");
        let guest = harness.avatar_of(GUEST, Vec3::new(600.0, 0.0, 600.0));
        harness.tick();
        harness.walk(guest, Vec3::new(152.0, 0.0, 150.0));
        owner_holds(&mut harness, monster);
        harness
            .world
            .entity_mut(monster)
            .insert(AuthorityRule::Host);

        harness.notify(group);
        assert_eq!(harness.log(), ["7 -1"]);
        assert_eq!(holder(&harness, monster), Some(PeerId(1)));
    }
}
