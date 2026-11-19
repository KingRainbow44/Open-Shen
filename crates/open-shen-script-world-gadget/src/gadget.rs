use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, GroupId};
use open_shen_world_gadget::{
    GadgetError, Interactable, del_option, gadget_state, set_interactable, set_options, set_state,
};
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::records::GroupRecords;
use open_shen_world_group::{member, spawn_by_config};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "SetGadgetStateByConfigId",
        set_gadget_state_by_config_id,
    )?;
    bind(
        lua,
        lib,
        "SetGroupGadgetStateByConfigId",
        set_group_gadget_state_by_config_id,
    )?;
    bind(
        lua,
        lib,
        "GetGadgetStateByConfigId",
        get_gadget_state_by_config_id,
    )?;
    bind(lua, lib, "ChangeGroupGadget", change_group_gadget)?;
    bind(lua, lib, "CreateGadget", create_gadget)?;
    bind(
        lua,
        lib,
        "SetGadgetEnableInteract",
        set_gadget_enable_interact,
    )?;
    bind(
        lua,
        lib,
        "SetWorktopOptionsByGroupId",
        set_worktop_options_by_group_id,
    )?;
    bind(
        lua,
        lib,
        "DelWorktopOptionByGroupId",
        del_worktop_option_by_group_id,
    )
}

fn set_gadget_state_by_config_id(
    cx: &mut ScriptCx,
    (config_id, state): (u32, u32),
) -> Result<i64, ScriptError> {
    set_group_gadget_state_by_config_id(cx, (0, config_id, state))
}

fn set_group_gadget_state_by_config_id(
    cx: &mut ScriptCx,
    (group_id, config_id, state): (u32, u32, u32),
) -> Result<i64, ScriptError> {
    let gadget = find_gadget(cx, group_id, config_id)?;
    set_state(cx.world, gadget, state).map_err(|error| refused(cx, group_id, config_id, error))?;
    Ok(0)
}

fn get_gadget_state_by_config_id(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let gadget = find_gadget(cx, group_id, config_id)?;
    gadget_state(cx.world, gadget)
        .map(i64::from)
        .ok_or_else(|| no_entity(cx, group_id, config_id))
}

/// `{config_id, state}`; gear fields are ignored: world-gadget has no gear, no 7.1 call sets one.
fn change_group_gadget(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let config_id = required_config_id(&params)?;
    let gadget = find_gadget(cx, 0, config_id)?;
    // Official skips a `state` it cannot read instead of failing the call.
    if let Ok(Some(state)) = params.get::<Option<u32>>("state") {
        set_state(cx.world, gadget, state).map_err(|error| refused(cx, 0, config_id, error))?;
    }
    Ok(0)
}

/// `{config_id}`; a dead one-off is 0 with no spawn, a live one -1, as official `createGadget`.
fn create_gadget(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let config_id = ConfigId(required_config_id(&params)?);
    let group = cx.group()?;
    let dead = cx.world.get::<GroupRecords>(group).is_some_and(|records| {
        records
            .oneoff_dead
            .contains_key(&(MemberKind::Gadget, config_id))
    });
    if dead {
        return Ok(0);
    }
    if member(cx.world, group, MemberKind::Gadget, config_id).is_some() {
        return Err(ScriptError::BadArgument {
            name: "config_id",
            message: "already spawned".into(),
        });
    }
    spawn_by_config(cx.world, group, MemberKind::Gadget, config_id)?;
    Ok(0)
}

fn set_gadget_enable_interact(
    cx: &mut ScriptCx,
    (group_id, config_id, enable): (u32, u32, bool),
) -> Result<i64, ScriptError> {
    let gadget = find_gadget(cx, group_id, config_id)?;
    let value = Interactable::from_enabled(enable);
    set_interactable(cx.world, gadget, value)
        .map_err(|error| refused(cx, group_id, config_id, error))?;
    Ok(0)
}

/// Options are read here, so a bad entry is -1 as official, not a Lua error.
fn set_worktop_options_by_group_id(
    cx: &mut ScriptCx,
    (group_id, config_id, options): (u32, u32, Table),
) -> Result<i64, ScriptError> {
    let gadget = find_gadget(cx, group_id, config_id)?;
    let options: Vec<u32> = options
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .map_err(|error| bad("option_table", &error))?;
    set_options(cx.world, gadget, &options)
        .map_err(|error| refused(cx, group_id, config_id, error))?;
    Ok(0)
}

fn del_worktop_option_by_group_id(
    cx: &mut ScriptCx,
    (group_id, config_id, option): (u32, u32, u32),
) -> Result<i64, ScriptError> {
    let gadget = find_gadget(cx, group_id, config_id)?;
    del_option(cx.world, gadget, option)
        .map_err(|error| refused(cx, group_id, config_id, error))?;
    Ok(0)
}

fn find_gadget(cx: &ScriptCx, group_id: u32, config_id: u32) -> Result<Entity, ScriptError> {
    let group = cx.group_or_own(GroupId(group_id))?;
    member(cx.world, group, MemberKind::Gadget, ConfigId(config_id))
        .ok_or_else(|| no_entity(cx, group_id, config_id))
}

fn no_entity(cx: &ScriptCx, group_id: u32, config_id: u32) -> ScriptError {
    let group_id = if group_id == 0 {
        cx.frame.group_id
    } else {
        GroupId(group_id)
    };
    ScriptError::NoEntity {
        group_id,
        config_id: ConfigId(config_id),
    }
}

fn refused(cx: &ScriptCx, group_id: u32, config_id: u32, error: GadgetError) -> ScriptError {
    match error {
        GadgetError::NotAGadget(_) => no_entity(cx, group_id, config_id),
        GadgetError::NotAWorktop(_)
        | GadgetError::NotAPlatform(_)
        | GadgetError::UnknownRoute(_)
        | GadgetError::FixedRoute(_) => ScriptError::BadArgument {
            name: "config_id",
            message: error.to_string(),
        },
    }
}

fn required_config_id(params: &Table) -> Result<u32, ScriptError> {
    let config_id: Option<u32> = params
        .get("config_id")
        .map_err(|error| bad("config_id", &error))?;
    config_id.ok_or(ScriptError::BadArgument {
        name: "config_id",
        message: "missing".into(),
    })
}

fn bad(name: &'static str, error: &mlua::Error) -> ScriptError {
    ScriptError::BadArgument {
        name,
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_types::ConfigId;
    use open_shen_world_gadget::worktop::Worktop;
    use open_shen_world_gadget::{Interactable, gadget_state};
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_group::records::GroupRecords;

    use crate::testing::{Harness, PLAIN, WORKTOP};

    fn own_group(body: &str) -> String {
        format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {PLAIN}, pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 2, gadget_id = {WORKTOP}, pos = {{ x = 151, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 3, gadget_id = {PLAIN}, pos = {{ x = 152, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 4, gadget_id = {PLAIN}, pos = {{ x = 153, y = 0, z = 150 }}, level = 1, \
                  isOneoff = true }},\n\
             }}\n\
             triggers = {{ {{ config_id = 100, name = \"call\", event = EventType.EVENT_LUA_NOTIFY, \
               source = \"\", action = \"action_call\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2 }}, triggers = {{ \"call\" }}, rand_weight = 100 }} }}\n\
             function action_call(context, evt)\n{body}\nend\n"
        )
    }

    fn other_group() -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        )
    }

    fn harness(body: &str) -> Harness {
        let own = own_group(body);
        let other = other_group();
        Harness::new(&[(7, own.as_str()), (8, other.as_str())])
    }

    #[test]
    fn state_bindings_find_the_gadget_in_the_own_or_the_named_group() {
        let mut harness = harness(
            "Record(context, ScriptLib.SetGadgetStateByConfigId(context, 1, 201))\n\
             Record(context, ScriptLib.GetGadgetStateByConfigId(context, 0, 1))\n\
             Record(context, ScriptLib.SetGroupGadgetStateByConfigId(context, 8, 1, 202))\n\
             Record(context, ScriptLib.GetGadgetStateByConfigId(context, 8, 1))\n\
             Record(context, ScriptLib.SetGadgetEnableInteract(context, 7, 1, false))\n\
             Record(context, ScriptLib.GetGadgetStateByConfigId(context, 7, 3))\n\
             Record(context, ScriptLib.SetGadgetStateByConfigId(context, 3, 201))\n\
             Record(context, ScriptLib.SetGroupGadgetStateByConfigId(context, 9, 1, 201))",
        );
        let own = harness.load(7);
        let other = harness.load(8);
        harness.notify(own);
        assert_eq!(
            harness.log(),
            ["0", "201", "0", "202", "0", "-1", "-1", "-1"]
        );
        let gadget = harness.gadget(own, 1).unwrap();
        assert_eq!(gadget_state(&harness.world, gadget), Some(201));
        assert_eq!(
            harness.world.get::<Interactable>(gadget),
            Some(&Interactable::Disabled)
        );
        let gadget = harness.gadget(other, 1).unwrap();
        assert_eq!(gadget_state(&harness.world, gadget), Some(202));
    }

    #[test]
    fn change_group_gadget_sets_the_state_only_when_given() {
        let mut harness = harness(
            "Record(context, ScriptLib.ChangeGroupGadget(context, { config_id = 1, state = 201 }))\n\
             Record(context, ScriptLib.ChangeGroupGadget(context, { config_id = 1 }))\n\
             Record(context, ScriptLib.GetGadgetStateByConfigId(context, 0, 1))\n\
             Record(context, ScriptLib.ChangeGroupGadget(context, { state = 202 }))\n\
             Record(context, ScriptLib.ChangeGroupGadget(context, { config_id = 3, state = 202 }))",
        );
        let own = harness.load(7);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "0", "201", "-1", "-1"]);
    }

    #[test]
    fn create_gadget_refuses_a_live_gadget_and_skips_a_dead_one_off() {
        let mut harness = harness(
            "Record(context, ScriptLib.CreateGadget(context, { config_id = 3 }))\n\
             Record(context, ScriptLib.CreateGadget(context, { config_id = 3 }))\n\
             Record(context, ScriptLib.CreateGadget(context, { config_id = 4 }))\n\
             Record(context, ScriptLib.CreateGadget(context, { config_id = 99 }))\n\
             Record(context, ScriptLib.CreateGadget(context, {}))",
        );
        let own = harness.load(7);
        let mut records = harness.world.get_mut::<GroupRecords>(own).unwrap();
        records
            .oneoff_dead
            .insert((MemberKind::Gadget, ConfigId(4)), 0);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "-1", "0", "-1", "-1"]);
        assert!(harness.gadget(own, 3).is_some());
        assert!(harness.gadget(own, 4).is_none());
    }

    #[test]
    fn worktop_bindings_refuse_a_gadget_without_a_worktop_and_a_bad_option() {
        let mut harness = harness(
            "Record(context, ScriptLib.SetWorktopOptionsByGroupId(context, 0, 2, { 7, 8 }))\n\
             Record(context, ScriptLib.DelWorktopOptionByGroupId(context, 7, 2, 7))\n\
             Record(context, ScriptLib.SetWorktopOptionsByGroupId(context, 0, 1, { 7 }))\n\
             Record(context, ScriptLib.DelWorktopOptionByGroupId(context, 0, 1, 7))\n\
             Record(context, ScriptLib.SetWorktopOptionsByGroupId(context, 0, 2, { 9, 'x' }))",
        );
        let own = harness.load(7);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "0", "-1", "-1", "-1"]);
        let worktop = harness.gadget(own, 2).unwrap();
        let options = &harness.world.get::<Worktop>(worktop).unwrap().options;
        assert_eq!(options, &BTreeSet::from([8]));
    }
}
