use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_types::{ConfigId, EntityCategory, GroupId};
use open_shen_world_group::consts::GroupKillPolicy;
use open_shen_world_group::group::{GroupMembers, MemberKind};
use open_shen_world_group::remove_by_config;
use open_shen_world_group::spawn::{RemoveMode, remove_member};

use super::bad;
use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "KillEntityByConfigId", kill_entity_by_config_id)?;
    bind(
        lua,
        lib,
        "RemoveEntityByConfigId",
        remove_entity_by_config_id,
    )?;
    bind(lua, lib, "KillGroupEntity", kill_group_entity)
}

/// `{config_id, group_id = 0, entity_type = GADGET}`; nothing to kill is official success.
fn kill_entity_by_config_id(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let read = |name: &'static str| -> Result<Option<u32>, ScriptError> {
        params.get(name).map_err(|error| ScriptError::BadArgument {
            name,
            message: error.to_string(),
        })
    };
    let config_id = read("config_id")?.unwrap_or_default();
    if config_id == 0 {
        return Err(ScriptError::BadArgument {
            name: "config_id",
            message: "missing".into(),
        });
    }
    let group = cx.group_or_own(GroupId(read("group_id")?.unwrap_or_default()))?;
    let entity_type = read("entity_type")?.unwrap_or(u32::from(EntityCategory::Gadget.code()));
    let Some(kind) = u8::try_from(entity_type).ok().and_then(member_kind) else {
        return Ok(0);
    };
    remove_by_config(cx.world, group, kind, ConfigId(config_id), RemoveMode::Kill);
    Ok(0)
}

/// `(group_id, entity_type, config_id)`; official removes monsters, gadgets and regions only.
fn remove_entity_by_config_id(
    cx: &mut ScriptCx,
    (group_id, entity_type, config_id): (u32, u8, u32),
) -> Result<i64, ScriptError> {
    let group = cx.group_or_own(GroupId(group_id))?;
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

/// Official kills only `LIFE_ALIVE` creatures; a listed HP-less gadget leaves with no death.
fn kill_group_entity(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let group_id: Option<u32> = params
        .get("group_id")
        .map_err(|error| bad("group_id", &error))?;
    let group = cx.group_or_own(GroupId(group_id.unwrap_or_default()))?;
    let policy: Option<u32> = params
        .get("kill_policy")
        .map_err(|error| bad("kill_policy", &error))?;
    if let Some(kinds) = policy_kinds(policy.unwrap_or_default()) {
        let members: Vec<(MemberKind, Entity)> = match cx.world.get::<GroupMembers>(group) {
            Some(members) => kinds
                .iter()
                .flat_map(|kind| members.of_kind(*kind).map(|(_, entity)| (*kind, entity)))
                .collect(),
            None => Vec::new(),
        };
        for (kind, member) in members {
            remove_member(cx.world, member, kill_mode(kind, RemoveMode::KillIfAlive));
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

/// `kill` for monsters and gadgets; an NPC only leaves sight.
fn kill_mode(kind: MemberKind, kill: RemoveMode) -> RemoveMode {
    if kind == MemberKind::Npc {
        RemoveMode::Silent
    } else {
        kill
    }
}

/// `None` for `GROUP_KILL_NONE` and unknown codes, which official reads as "use the lists".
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
monsters = { { config_id = 3, monster_id = 3, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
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
    fn kill_entity_by_config_id_defaults_to_a_gadget_of_the_own_group() {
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
                "remove Kill 1",
                "7 0",
                "remove Kill 3",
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
    fn kill_group_entity_kills_living_creatures_and_removes_npcs_by_policy() {
        let log = run(
            "Record(context, ScriptLib.KillGroupEntity(context, { group_id = 7, kill_policy = GroupKillPolicy.GROUP_KILL_GADGET }))\n\
             Record(context, ScriptLib.KillGroupEntity(context, { kill_policy = GroupKillPolicy.GROUP_KILL_ALL }))",
        );
        assert_eq!(
            log,
            ["7 0", "remove KillIfAlive 3", "remove Silent 4", "7 0"]
        );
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
