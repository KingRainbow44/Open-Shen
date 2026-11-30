use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_types::{ConfigId, EntityId, Uid, Vec3};
use open_shen_world_group::group::{FromGroup, MemberKind};
use open_shen_world_group::member;
use open_shen_world_group::region::{RegionMembers, ScriptRegion};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{EntityKind, Transform};
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::team::CurrentAvatar;

use super::bad;
use crate::bind::{OrZero, bind};
use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "GetRegionEntityCount", region_entity_count)?;
    bind(lua, lib, "GetRegionConfigId", region_config_id)?;
    bind(lua, lib, "IsInRegion", is_in_region)
}

/// `{region_eid, entity_type}`; official counts the own group's region members of that type.
fn region_entity_count(cx: &mut ScriptCx, params: Table) -> Result<OrZero, ScriptError> {
    let region_eid: i64 = params
        .get("region_eid")
        .map_err(|error| bad("region_eid", &error))?;
    let entity_type: u8 = params
        .get("entity_type")
        .map_err(|error| bad("entity_type", &error))?;

    let region = own_member(cx, region_eid)?;
    let members = cx
        .world
        .get::<RegionMembers>(region)
        .ok_or_else(|| not_a_region(region_eid))?;
    let count = members
        .iter()
        .filter(|member| {
            cx.world
                .get::<EntityKind>(*member)
                .is_some_and(|kind| kind.0.code() == entity_type)
        })
        .count();

    Ok(OrZero(i64::try_from(count).unwrap_or(i64::MAX)))
}

/// `{region_eid}`; official `getConfigIdByEntityId` takes any member of the own group.
fn region_config_id(cx: &mut ScriptCx, params: Table) -> Result<OrZero, ScriptError> {
    let region_eid: i64 = params
        .get("region_eid")
        .map_err(|error| bad("region_eid", &error))?;
    let member = own_member(cx, region_eid)?;
    let from = cx
        .world
        .get::<FromGroup>(member)
        .ok_or_else(|| not_a_region(region_eid))?;

    Ok(OrZero(from.config_id.0.into()))
}

/// Official tests the player's current avatar against the own group's region shape.
fn is_in_region(
    cx: &mut ScriptCx,
    (uid, region_config_id): (u32, u32),
) -> Result<bool, ScriptError> {
    let group = cx.group()?;
    let pos =
        avatar_pos(cx.world, cx.frame.scene, Uid(uid)).ok_or_else(|| ScriptError::BadArgument {
            name: "uid",
            message: format!("{uid} has no current avatar in this scene"),
        })?;

    let config_id = ConfigId(region_config_id);
    let no_region = || ScriptError::NoEntity {
        group_id: cx.frame.group_id,
        config_id,
    };
    let region = member(cx.world, group, MemberKind::Region, config_id).ok_or_else(no_region)?;
    let shape = cx.world.get::<ScriptRegion>(region).ok_or_else(no_region)?;

    Ok(shape.contains(pos))
}

/// An entity of the frame's scene that the own group spawned.
fn own_member(cx: &ScriptCx, eid: i64) -> Result<Entity, ScriptError> {
    let group = cx.group()?;
    EntityId::try_from(eid)
        .ok()
        .and_then(|id| entity_by_id(cx.world, cx.frame.scene, id))
        .filter(|entity| {
            cx.world
                .get::<FromGroup>(*entity)
                .is_some_and(|from| from.group == group)
        })
        .ok_or_else(|| not_a_region(eid))
}

fn not_a_region(eid: i64) -> ScriptError {
    ScriptError::BadArgument {
        name: "region_eid",
        message: format!("{eid} is no region of this group"),
    }
}

pub(super) fn avatar_pos(world: &World, scene: Entity, uid: Uid) -> Option<Vec3> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    let present = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.scene == scene);
    if !present {
        return None;
    }

    let mut avatars = world.try_query_filtered::<(Entity, &Transform), With<CurrentAvatar>>()?;
    avatars
        .iter(world)
        .find(|(avatar, _)| owner_of(world, *avatar).is_some_and(|(owner, _)| owner == player))
        .map(|(_, transform)| transform.pos)
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use crate::testing::{Harness, OWNER};

    const REGIONS: &str = r#"
regions = {
    { config_id = 1, shape = RegionShape.SPHERE, radius = 10, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 2, shape = RegionShape.SPHERE, radius = 10, pos = { x = 300, y = 0, z = 300 } },
}
triggers = {
    { config_id = 100, name = "enter", event = EventType.EVENT_ENTER_REGION, source = "", action = "action_enter", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { regions = { 1, 2 }, triggers = { "enter" }, rand_weight = 100 } }
"#;

    /// The owner's avatar walks from far away into region 1; `body` runs in its enter action.
    fn entered(body: &str) -> Vec<String> {
        let script = format!("{REGIONS}\nfunction action_enter(context, evt)\n{body}\nend");
        let mut harness = Harness::new(&[(7, &script)]);
        harness.load(7);
        harness.enter_owner();
        let avatar = harness.avatar(Vec3::new(600.0, 0.0, 600.0));
        harness.tick();
        harness.log();
        harness.walk(avatar, Vec3::new(152.0, 0.0, 150.0));
        harness.log()
    }

    #[test]
    fn region_entity_count_counts_one_entity_type_and_reads_zero_on_failure() {
        let log = entered(
            "Record(context, ScriptLib.GetRegionEntityCount(context, { region_eid = evt.source_eid, entity_type = EntityType.AVATAR }))\n\
             Record(context, ScriptLib.GetRegionEntityCount(context, { region_eid = evt.source_eid, entity_type = EntityType.MONSTER }))\n\
             Record(context, ScriptLib.GetRegionEntityCount(context, { region_eid = evt.source_eid }))\n\
             Record(context, ScriptLib.GetRegionEntityCount(context, { region_eid = evt.target_eid, entity_type = EntityType.AVATAR }))",
        );
        assert_eq!(log, ["7 1", "7 0", "7 0", "7 0"]);
    }

    #[test]
    fn region_config_id_reads_a_member_of_the_own_group_or_zero() {
        let log = entered(
            "Record(context, ScriptLib.GetRegionConfigId(context, { region_eid = evt.source_eid }))\n\
             Record(context, ScriptLib.GetRegionConfigId(context, { region_eid = evt.target_eid }))\n\
             Record(context, ScriptLib.GetRegionConfigId(context, {}))",
        );
        assert_eq!(log, ["7 1", "7 0", "7 0"]);
    }

    #[test]
    fn is_in_region_tests_the_current_avatar_against_the_region_shape() {
        let log = entered(&format!(
            "Record(context, ScriptLib.IsInRegion(context, {owner}, 1))\n\
             Record(context, ScriptLib.IsInRegion(context, {owner}, 2))\n\
             Record(context, ScriptLib.IsInRegion(context, {owner}, 9))\n\
             Record(context, ScriptLib.IsInRegion(context, 99, 1))",
            owner = OWNER.0
        ));
        assert_eq!(log, ["7 true", "7 false", "7 false", "7 false"]);
    }
}
