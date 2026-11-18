use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_types::{ConfigId, EntityCategory, GroupId};
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::remove_by_config;
use open_shen_world_group::spawn::RemoveMode;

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
    )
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
";

    fn run(call: &str) -> Vec<String> {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("{MEMBERS}function action_call(context, evt)\n{call}\nend"),
        )
        .replace(
            "{ triggers = {",
            "{ gadgets = { 1, 2 }, monsters = { 3 }, triggers = {",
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
}
