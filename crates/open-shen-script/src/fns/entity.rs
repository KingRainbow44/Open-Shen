use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, IntoLua, Lua, Table, Value};
use open_shen_types::{ConfigId, EntityCategory, EntityId, GroupId, Vec3};
use open_shen_world_group::consts::GroupKillPolicy;
use open_shen_world_group::group::origin::del_sub_entities;
use open_shen_world_group::group::{FromGroup, GroupMembers, MemberKind};
use open_shen_world_group::remove_by_config;
use open_shen_world_group::spawn::RemoveMode;
use open_shen_world_scene::entity::Transform;

use super::bad;
use crate::bind::cx::ScriptCx;
use crate::bind::{Ret, bind};
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "KillEntityByConfigId", kill_entity_by_config_id)?;
    bind(
        lua,
        lib,
        "RemoveEntityByConfigId",
        remove_entity_by_config_id,
    )?;
    bind(lua, lib, "KillGroupEntity", kill_group_entity)?;
    bind(
        lua,
        lib,
        "DelAllSubEntityByOriginOwnerConfigId",
        del_all_sub_entity_by_origin_owner_config_id,
    )?;
    bind(lua, lib, "GetEntityType", get_entity_type)?;
    bind(
        lua,
        lib,
        "GetEntityIdByConfigId",
        get_entity_id_by_config_id,
    )?;
    bind(
        lua,
        lib,
        "GetConfigIdByEntityId",
        get_config_id_by_entity_id,
    )?;
    bind(lua, lib, "GetGroupIdByEntityId", get_group_id_by_entity_id)?;
    bind(lua, lib, "GetPosByEntityId", get_pos_by_entity_id)?;
    bind(lua, lib, "GetRotationByEntityId", get_rotation_by_entity_id)
}

/// `{x, y, z}`, the shape a vector reaches Lua in.
struct LuaVector(Vec3);

impl Ret for LuaVector {
    fn failure() -> Self {
        Self(Vec3::ZERO)
    }
}

impl IntoLua for LuaVector {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        let vector = lua.create_table()?;
        vector.raw_set("x", self.0.x)?;
        vector.raw_set("y", self.0.y)?;
        vector.raw_set("z", self.0.z)?;

        Ok(Value::Table(vector))
    }
}

/// The id's category bits, no entity needed.
fn get_entity_type(_: &mut ScriptCx, entity_id: u32) -> Result<i64, ScriptError> {
    Ok((entity_id >> EntityId::NEUTRAL_SHIFT).into())
}

/// Any kind in the own group.
///
/// 0 when none.
fn get_entity_id_by_config_id(cx: &mut ScriptCx, config_id: u32) -> Result<i64, ScriptError> {
    Ok(own_member(cx, ConfigId(config_id))
        .and_then(|member| cx.entity_id(member))
        .map_or(0, |id| id.raw().into()))
}

/// A member of the own group, any kind.
pub(super) fn own_member(cx: &ScriptCx, config_id: ConfigId) -> Option<Entity> {
    let members = cx.world.get::<GroupMembers>(cx.group().ok()?)?;
    [
        MemberKind::Monster,
        MemberKind::Gadget,
        MemberKind::Npc,
        MemberKind::Region,
    ]
    .into_iter()
    .find_map(|kind| members.get(kind, config_id))
}

/// Post-3.4, recovered: any group member of the scene.
///
/// 0 when none.
fn get_config_id_by_entity_id(cx: &mut ScriptCx, entity_id: u32) -> Result<i64, ScriptError> {
    Ok(from_group(cx, entity_id).map_or(0, |from| from.config_id.0.into()))
}

fn get_group_id_by_entity_id(cx: &mut ScriptCx, entity_id: u32) -> Result<i64, ScriptError> {
    Ok(from_group(cx, entity_id).map_or(0, |from| from.group_id.0.into()))
}

fn get_pos_by_entity_id(cx: &mut ScriptCx, entity_id: u32) -> Result<LuaVector, ScriptError> {
    Ok(LuaVector(
        transform(cx, entity_id).map_or(Vec3::ZERO, |at| at.pos),
    ))
}

fn get_rotation_by_entity_id(cx: &mut ScriptCx, entity_id: u32) -> Result<LuaVector, ScriptError> {
    Ok(LuaVector(
        transform(cx, entity_id).map_or(Vec3::ZERO, |at| at.rot),
    ))
}

fn from_group(cx: &ScriptCx, entity_id: u32) -> Option<FromGroup> {
    let entity = cx.scene_entity(EntityId::from_raw(entity_id))?;
    cx.world.get::<FromGroup>(entity).copied()
}

fn transform(cx: &ScriptCx, entity_id: u32) -> Option<Transform> {
    let entity = cx.scene_entity(EntityId::from_raw(entity_id))?;
    cx.world.get::<Transform>(entity).copied()
}

/// Takes `{config_id, group_id = 0, entity_type = GADGET}`.
///
/// A gadget without HP dies too, none to kill is still success.
fn kill_entity_by_config_id(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let read = |name: &'static str| -> Result<Option<u32>, ScriptError> {
        params
            .get(name)
            .map_err(|error| ScriptError::BadArgument { name, message: error.to_string() })
    };

    let config_id = read("config_id")?.unwrap_or_default();
    if config_id == 0 {
        return Err(ScriptError::BadArgument { name: "config_id", message: "missing".into() });
    }

    let group = cx.load_group_or_own(GroupId(read("group_id")?.unwrap_or_default()))?;
    let entity_type = read("entity_type")?.unwrap_or(u32::from(EntityCategory::Gadget.code()));
    let Some(kind) = u8::try_from(entity_type).ok().and_then(member_kind) else {
        return Ok(0);
    };

    remove_by_config(
        cx.world,
        group,
        kind,
        ConfigId(config_id),
        RemoveMode::KillIfAlive,
    );

    Ok(0)
}

/// Takes `(group_id, entity_type, config_id)`.
///
/// Removes monsters, gadgets and regions only.
fn remove_entity_by_config_id(
    cx: &mut ScriptCx,
    (group_id, entity_type, config_id): (u32, u8, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    let config_id = ConfigId(config_id);
    let no_entity = ScriptError::NoEntity {
        group_id: if group_id == 0 {
            cx.frame.group_id
        } else {
            GroupId(group_id)
        },
        config_id,
    };

    let kind = member_kind(entity_type)
        .filter(|kind| *kind != MemberKind::Npc)
        .ok_or_else(|| ScriptError::BadArgument {
            name: "entity_type",
            message: format!("{entity_type} is not a monster, gadget or region"),
        })?;
    if !remove_by_config(cx.world, group, kind, config_id, RemoveMode::Silent) {
        return Err(no_entity);
    }

    Ok(0)
}

/// Clears the own group's sub entities of an origin owner.
///
/// 0 even if nothing goes.
fn del_all_sub_entity_by_origin_owner_config_id(
    cx: &mut ScriptCx,
    config_id: u32,
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    del_sub_entities(cx.world, group, ConfigId(config_id));

    Ok(0)
}

/// A policy kills every monster and gadget it names.
///
/// A listed gadget without HP is shown dead and leaves, with no die event.
fn kill_group_entity(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let group_id: Option<u32> = params
        .get("group_id")
        .map_err(|error| bad("group_id", &error))?;
    let group = cx.load_group_or_own(GroupId(group_id.unwrap_or_default()))?;
    let policy: Option<u32> = params
        .get("kill_policy")
        .map_err(|error| bad("kill_policy", &error))?;
    if let Some(kinds) = policy_kinds(policy.unwrap_or_default()) {
        let members: Vec<(MemberKind, ConfigId)> = match cx.world.get::<GroupMembers>(group) {
            Some(members) => kinds
                .iter()
                .flat_map(|kind| members.of_kind(*kind).map(|(config, _)| (*kind, config)))
                .collect(),
            None => Vec::new(),
        };

        for (kind, config) in members {
            let mode = kill_mode(kind, RemoveMode::KillIfAlive);
            remove_by_config(cx.world, group, kind, config, mode);
        }

        return Ok(0);
    }

    for (name, kind, mode) in [
        ("monsters", MemberKind::Monster, RemoveMode::KillIfAlive),
        ("gadgets", MemberKind::Gadget, RemoveMode::Kill),
        ("npcs", MemberKind::Npc, RemoveMode::Silent),
    ] {
        let config_ids: Option<Vec<u32>> = params.get(name).map_err(|error| bad(name, &error))?;
        for config_id in config_ids.unwrap_or_default() {
            remove_by_config(cx.world, group, kind, ConfigId(config_id), mode);
        }
    }

    Ok(0)
}

/// `kill` for monsters and gadgets.
///
/// An NPC only leaves sight.
fn kill_mode(kind: MemberKind, kill: RemoveMode) -> RemoveMode {
    if kind == MemberKind::Npc {
        RemoveMode::Silent
    } else {
        kill
    }
}

/// Maps a kill policy code to the member kinds it kills.
///
/// `GROUP_KILL_NONE` and unknown codes are `None`: the lists decide.
fn policy_kinds(code: u32) -> Option<&'static [MemberKind]> {
    const ALL: &[MemberKind] = &[MemberKind::Monster, MemberKind::Gadget, MemberKind::Npc];
    match code {
        code if code == GroupKillPolicy::All as u32 => Some(ALL),
        code if code == GroupKillPolicy::Monster as u32 => Some(&[MemberKind::Monster]),
        code if code == GroupKillPolicy::Gadget as u32 => Some(&[MemberKind::Gadget]),
        code if code == GroupKillPolicy::Npc as u32 => Some(&[MemberKind::Npc]),
        _ => None,
    }
}

fn member_kind(entity_type: u8) -> Option<MemberKind> {
    match EntityCategory::from_code(entity_type)? {
        EntityCategory::Monster => Some(MemberKind::Monster),
        EntityCategory::Npc => Some(MemberKind::Npc),
        EntityCategory::Gadget => Some(MemberKind::Gadget),
        EntityCategory::Region => Some(MemberKind::Region),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{Harness, group_script};

    const MEMBERS: &str = "\
gadgets = {
    { config_id = 1, gadget_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 2, gadget_id = 2, pos = { x = 150, y = 0, z = 150 }, level = 1 },
}
monsters = { { config_id = 3, monster_id = 3, pos = { x = 151.5, y = 0, z = 150 }, level = 1 } }
npcs = { { config_id = 4, npc_id = 4, pos = { x = 150, y = 0, z = 150 } } }
";

    fn run(call: &str) -> Vec<String> {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("{MEMBERS}function action_call(context, evt)\n{call}\nend"),
        )
        .replace(
            "{ triggers = {",
            "{ gadgets = { 1, 2 }, monsters = { 3 }, npcs = { 4 }, triggers = {",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);

        harness.log()
    }

    #[test]
    fn deleting_sub_entities_takes_only_that_origins_and_answers_0() {
        use open_shen_proto::game::VisionType;
        use open_shen_types::{ConfigId, EntityCategory};
        use open_shen_world_group::group::Group;
        use open_shen_world_group::group::origin::OriginOwner;
        use open_shen_world_scene::aoi::{Visibility, VisionLevel};
        use open_shen_world_scene::authority::AuthorityRule;
        use open_shen_world_scene::entity::{
            SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities,
        };

        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            "function action_call(context, evt)\n\
             Record(context, ScriptLib.DelAllSubEntityByOriginOwnerConfigId(context, 3))\n\
             Record(context, ScriptLib.DelAllSubEntityByOriginOwnerConfigId(context, 9))\nend",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        let mut held = harness.world.get_mut::<Group>(group).unwrap();
        held.entry.force_clean_sub_entity = true;
        let spec = SpawnSpec {
            scene: harness.scene,
            category: EntityCategory::Gadget,
            transform: Transform::default(),
            visibility: Visibility::Range(VisionLevel::Normal),
            authority: AuthorityRule::Host,
            id: SpawnId::Allocate,
        };

        let born = VisionContext { kind: VisionType::BORN, param: 0 };
        let specs = vec![(None, spec), (None, spec)];
        let [taken, kept] = spawn_entities(&mut harness.world, specs, born).unwrap()[..] else {
            unreachable!()
        };

        for (sub, config) in [(taken, 3), (kept, 1)] {
            let origin = OriginOwner { group, config_id: ConfigId(config) };
            harness.world.entity_mut(sub).insert(origin);
        }

        harness.notify(group);

        assert_eq!(harness.log(), ["7 0", "7 0"]);
        assert!(harness.world.get_entity(taken).is_err());
        assert!(harness.world.get_entity(kept).is_ok());
    }

    #[test]
    fn kill_entity_by_config_id_kills_the_member_of_the_named_kind_in_the_own_group() {
        let log = run(
            "Record(context, ScriptLib.KillEntityByConfigId(context, { config_id = 1 }))\n\
             Record(context, ScriptLib.KillEntityByConfigId(context, { config_id = 3, entity_type = EntityType.MONSTER }))\n\
             Record(context, ScriptLib.KillEntityByConfigId(context, { config_id = 3 }))\n\
             Record(context, ScriptLib.KillEntityByConfigId(context, { group_id = 9, config_id = 2 }))\n\
             Record(context, ScriptLib.KillEntityByConfigId(context, {}))",
        );
        assert_eq!(
            log,
            [
                "remove KillIfAlive 1",
                "7 0",
                "remove KillIfAlive 3",
                "7 0",
                "7 0",
                "7 -1",
                "7 -1"
            ]
        );
    }

    #[test]
    fn remove_entity_by_config_id_refuses_a_missing_member() {
        let log = run(
            "Record(context, ScriptLib.RemoveEntityByConfigId(context, 0, EntityType.GADGET, 2))\n\
             Record(context, ScriptLib.RemoveEntityByConfigId(context, 0, EntityType.GADGET, 2))\n\
             Record(context, ScriptLib.RemoveEntityByConfigId(context, 7, EntityType.NPC, 1))",
        );
        assert_eq!(log, ["remove Silent 2", "7 0", "7 -1", "7 -1"]);
    }

    #[test]
    fn kill_group_entity_kills_monsters_and_gadgets_and_removes_npcs_by_policy() {
        let log = run(
            "Record(context, ScriptLib.KillGroupEntity(context, { group_id = 7, kill_policy = GroupKillPolicy.GROUP_KILL_GADGET }))\n\
             Record(context, ScriptLib.KillGroupEntity(context, { kill_policy = GroupKillPolicy.GROUP_KILL_ALL }))",
        );
        assert_eq!(
            log,
            [
                "remove KillIfAlive 1",
                "remove KillIfAlive 2",
                "7 0",
                "remove KillIfAlive 3",
                "remove Silent 4",
                "7 0"
            ]
        );
    }

    #[test]
    fn entity_getters_read_the_member_behind_an_id() {
        let log = run("local eid = ScriptLib.GetEntityIdByConfigId(context, 3)\n\
             Record(context, ScriptLib.GetEntityType(context, eid))\n\
             Record(context, ScriptLib.GetConfigIdByEntityId(context, eid))\n\
             Record(context, ScriptLib.GetGroupIdByEntityId(context, eid))\n\
             local pos = ScriptLib.GetPosByEntityId(context, eid)\n\
             Record(context, pos.x .. ' ' .. pos.y .. ' ' .. pos.z)\n\
             local rot = ScriptLib.GetRotationByEntityId(context, eid)\n\
             Record(context, rot.x .. ' ' .. rot.y .. ' ' .. rot.z)\n\
             Record(context, ScriptLib.GetEntityType(context, ScriptLib.GetEntityIdByConfigId(context, 4)))");
        assert_eq!(
            log,
            [
                "7 2",
                "7 3",
                "7 7",
                "7 151.5 0.0 150.0",
                "7 0.0 0.0 0.0",
                "7 3"
            ]
        );
    }

    #[test]
    fn entity_getters_answer_zero_for_a_missing_entity() {
        let log = run(
            "Record(context, ScriptLib.GetEntityIdByConfigId(context, 99))\n\
             Record(context, ScriptLib.GetConfigIdByEntityId(context, 12345))\n\
             Record(context, ScriptLib.GetGroupIdByEntityId(context, 12345))\n\
             local pos = ScriptLib.GetPosByEntityId(context, 12345)\n\
             Record(context, pos.x .. ' ' .. pos.y .. ' ' .. pos.z)\n\
             Record(context, ScriptLib.GetEntityType(context, (4 << 27) | 9))",
        );
        assert_eq!(log, ["7 0", "7 0", "7 0", "7 0.0 0.0 0.0", "7 4"]);
    }

    #[test]
    fn kill_group_entity_without_a_policy_kills_the_listed_config_ids() {
        let log = run(
            "Record(context, ScriptLib.KillGroupEntity(context, { group_id = 0, monsters = { 3 }, gadgets = { 1 }, npcs = { 4, 5 } }))\n\
             Record(context, ScriptLib.KillGroupEntity(context, { group_id = 9, kill_policy = GroupKillPolicy.GROUP_KILL_ALL }))",
        );
        assert_eq!(
            log,
            [
                "remove KillIfAlive 3",
                "remove Kill 1",
                "remove Silent 4",
                "7 0",
                "7 -1"
            ]
        );
    }
}
