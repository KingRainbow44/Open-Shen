use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_player_quest::event::{GadgetGivingChange, GadgetGivingChanged};
use open_shen_player_quest::giving::{activate_gadget, gadget_items};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, GroupId};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::find_group;
use open_shen_world_group::group::Group;
use open_shen_world_scene::enter::ScenePresence;

use crate::quest::scene_owner;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "ActiveGadgetItemGiving",
        active_gadget_item_giving,
    )?;
    bind(lua, lib, "GetGivingItemList", get_giving_item_list)
}

/// Official -1 without the owner or the group's gadget; here the group must be in this scene.
fn active_gadget_item_giving(
    cx: &mut ScriptCx,
    (giving_id, group_id, config_id): (u32, u32, u32),
) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    let group = find_group(cx.world, cx.frame.scene, GroupId(group_id));
    let script = group.and_then(|group| cx.world.get::<Group>(group));
    let config = ConfigId(config_id);
    let has_gadget = script.is_some_and(|held| {
        let gadgets = &held.script.gadgets;
        gadgets.iter().any(|gadget| gadget.config_id == config)
    });
    if !has_gadget {
        return Err(ScriptError::NoEntity {
            group_id: GroupId(group_id),
            config_id: config,
        });
    }

    activate_gadget(cx.world, owner, giving_id, group_id, config_id).map_err(|code| {
        ScriptError::BadArgument {
            name: "giving_id",
            message: format!("giving {giving_id} not activated: {code:?}"),
        }
    })?;
    Ok(0)
}

/// Official `{}` without the owner, the row, a gadget row or a record.
fn get_giving_item_list(cx: &mut ScriptCx, giving_id: u32) -> Result<Vec<u32>, ScriptError> {
    let owner = scene_owner(cx)?;
    let items = gadget_items(cx.world, owner, giving_id).ok_or(ScriptError::BadArgument {
        name: "giving_id",
        message: format!("no gadget giving record {giving_id}"),
    })?;

    Ok(items.into_iter().map(|item| item.0).collect())
}

/// Official `Group::handleEvent` on the group of that id in the player's current scene.
pub(crate) fn on_gadget_giving_changed(world: &mut World, change: &GadgetGivingChanged) {
    let player = world.resource::<PlayerIndex>().get(change.uid);
    let presence = player.and_then(|player| world.get::<ScenePresence>(player));
    let Some(scene) = presence.map(|presence| presence.scene) else {
        return;
    };
    let Some(group) = find_group(world, scene, GroupId(change.group_id)) else {
        return;
    };

    let (kind, uid) = match change.change {
        GadgetGivingChange::Finished => (EventType::GadgetGivingFinished, Some(change.uid)),
        GadgetGivingChange::TakenBack => (EventType::GadgetGivingTakeback, None),
    };
    let evt = ScriptEvent {
        param1: change.config_id.into(),
        param2: change.giving_id.into(),
        uid,
        ..ScriptEvent::default()
    };
    raise_now(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_player_quest::event::{GadgetGivingChange, GadgetGivingChanged};
    use open_shen_player_quest::giving::gadget_items;
    use open_shen_world_group::consts::EventType;

    use crate::testing::{GIVING, Harness, OWNER};

    const ACTIVATE: &str = "\
Record(context, ScriptLib.ActiveGadgetItemGiving(context, 9304, 7, 701))
Record(context, ScriptLib.ActiveGadgetItemGiving(context, 9304, 7, 702))
Record(context, ScriptLib.ActiveGadgetItemGiving(context, 9304, 8, 701))
Record(context, ScriptLib.ActiveGadgetItemGiving(context, 4242, 7, 701))";

    const LIST: &str = "\
local listed = ScriptLib.GetGivingItemList(context, 9304)
Record(context, type(listed) .. ' ' .. #listed)
Record(context, #ScriptLib.GetGivingItemList(context, 4242))";

    fn change(change: GadgetGivingChange) -> GadgetGivingChanged {
        GadgetGivingChanged {
            uid: OWNER,
            giving_id: GIVING,
            group_id: 7,
            config_id: 701,
            change,
        }
    }

    #[test]
    fn active_gadget_item_giving_needs_the_groups_gadget_and_answers_official_codes() {
        let mut harness = Harness::new(ACTIVATE);

        assert_eq!(harness.call(), ["0", "-1", "-1", "-1"]);
        let owner = harness.player(OWNER);
        assert_eq!(
            gadget_items(&harness.world, owner, GIVING),
            Some(Vec::new())
        );
    }

    #[test]
    fn get_giving_item_list_answers_a_table_and_an_empty_one_on_a_miss() {
        let mut harness = Harness::new(LIST);

        assert_eq!(harness.call(), ["table 0", "0"]);
    }

    #[test]
    fn a_gadget_giving_change_raises_its_event_on_the_group_in_the_players_scene() {
        let mut harness = Harness::new("");
        let elsewhere = harness.other_scene();
        harness.enter(OWNER, elsewhere);
        emit(&mut harness.world, change(GadgetGivingChange::Finished));
        assert!(harness.log().is_empty());
        let scene = harness.scene();
        harness.enter(OWNER, scene);

        emit(&mut harness.world, change(GadgetGivingChange::Finished));
        emit(&mut harness.world, change(GadgetGivingChange::TakenBack));

        let finished = EventType::GadgetGivingFinished.code();
        let taken = EventType::GadgetGivingTakeback.code();
        assert_eq!(
            harness.log(),
            [
                format!("{finished} 701 9304 1"),
                format!("{taken} 701 9304 0")
            ]
        );
    }
}
