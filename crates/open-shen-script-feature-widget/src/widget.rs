use open_shen_ecs::prelude::*;
use open_shen_feature_widget::capture;
use open_shen_feature_widget::config::SlotTag;
use open_shen_feature_widget::cooldown::{self, UseOutcome};
use open_shen_feature_widget::slot::WidgetSlots;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{ItemId, MonsterId, Uid};
use open_shen_world_scene::enter::ScenePresence;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "IsWidgetEquipped", is_widget_equipped)?;
    bind(
        lua,
        lib,
        "SetWidgetClientDetectorCoolDown",
        set_detector_cool_down,
    )?;
    bind(
        lua,
        lib,
        "IsInWidgetCaptureMonsterMatchTags",
        is_in_capture_match_tags,
    )
}

/// Official `findSlotWidget(ActionPanel)`: only the quick-use slot counts.
fn is_widget_equipped(
    cx: &mut ScriptCx,
    (uid, material_id): (u32, u32),
) -> Result<bool, ScriptError> {
    let player = scene_player(cx, Uid(uid))?;
    let slotted = cx
        .world
        .get::<WidgetSlots>(player)
        .and_then(|slots| slots.get(SlotTag::QuickUse));
    Ok(slotted == Some(ItemId(material_id)))
}

/// 5 is official's `NOT_FOUND_CONFIG` for a material whose widget is no client detector.
fn set_detector_cool_down(
    cx: &mut ScriptCx,
    (material_id, is_success): (u32, bool),
) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    let outcome = match is_success {
        true => UseOutcome::Success,
        false => UseOutcome::Fail,
    };
    let result = cooldown::set_detector_result(cx.world, owner, ItemId(material_id), outcome);
    Ok(result.err().map_or(0, |retcode| retcode.0.into()))
}

fn is_in_capture_match_tags(
    cx: &mut ScriptCx,
    (material_id, monster_id, capture_tag): (u32, u32, u32),
) -> Result<bool, ScriptError> {
    scene_owner(cx)?;
    let data = &cx.world.resource::<GameData>().0;
    let tags = capture::match_tags(data, ItemId(material_id), MonsterId(monster_id));
    Ok(tags.contains(&capture_tag))
}

/// Official `Scene::findPlayer`: only a player standing in the frame's scene.
fn scene_player(cx: &ScriptCx, uid: Uid) -> Result<Entity, ScriptError> {
    cx.world
        .resource::<PlayerIndex>()
        .get(uid)
        .filter(|&player| {
            cx.world
                .get::<ScenePresence>(player)
                .is_some_and(|presence| presence.scene == cx.frame.scene)
        })
        .ok_or(ScriptError::NoPlayer(uid))
}

/// Official `Scene::getOwnPlayer`.
fn scene_owner(cx: &ScriptCx) -> Result<Entity, ScriptError> {
    let uid = cx.frame.owner_uid;
    cx.world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(ScriptError::NoPlayer(uid))
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{PlayerUid, Recipient};
    use open_shen_feature_widget::cooldown::Cooldowns;
    use open_shen_proto::game::WidgetCoolDownNotify;

    use crate::testing::{DETECTOR_GROUP, GUEST, Harness, OWNER, START};

    #[test]
    fn is_widget_equipped_reads_the_quick_use_slot_of_a_player_in_the_scene() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.IsWidgetEquipped(context, 2, 220018))
             Record(context, ScriptLib.IsWidgetEquipped(context, 2, 220020))
             Record(context, ScriptLib.IsWidgetEquipped(context, 1, 220018))",
        );
        harness.quick_use(GUEST, 220018);
        harness.attach_avatar(OWNER, 220018);
        harness.enter(OWNER);

        assert_eq!(harness.call(), ["false", "false", "false"]);
        harness.enter(GUEST);
        assert_eq!(harness.call(), ["true", "false", "false"]);
    }

    #[test]
    fn set_widget_client_detector_cool_down_starts_the_group_and_notifies_the_owner() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.SetWidgetClientDetectorCoolDown(context, 220003, true))",
        );

        assert_eq!(harness.call(), ["0"]);
        let owner = harness.player(OWNER);
        let cd = harness.world.get::<Cooldowns>(owner).unwrap();
        assert!(cd.groups.contains_key(&DETECTOR_GROUP));
        let sent = harness.sent::<WidgetCoolDownNotify>();
        let [(to, notify)] = sent.as_slice() else {
            panic!("one cooldown notify, got {sent:?}");
        };
        assert_eq!(*to, Recipient::Player(OWNER));
        let data = &notify.group_cool_down_data_list[0];
        assert_eq!(
            (data.id, data.cool_down_time),
            (DETECTOR_GROUP.0, START.0 + 30_000)
        );
        assert!(data.is_success);
    }

    #[test]
    fn set_widget_client_detector_cool_down_is_5_for_a_widget_that_is_no_detector() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.SetWidgetClientDetectorCoolDown(context, 220018, false))
             Record(context, ScriptLib.SetWidgetClientDetectorCoolDown(context, 101001, false))",
        );

        assert_eq!(harness.call(), ["5", "5"]);
        assert!(harness.sent::<WidgetCoolDownNotify>().is_empty());
    }

    #[test]
    fn owner_bindings_fail_without_the_scene_owner() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.SetWidgetClientDetectorCoolDown(context, 220003, true))
             Record(context, ScriptLib.IsInWidgetCaptureMonsterMatchTags(context, 220043, 28030301, 1001))",
        );
        let owner = harness.player(OWNER);
        harness.world.entity_mut(owner).remove::<PlayerUid>();

        assert_eq!(harness.call(), ["-1", "false"]);
        assert!(harness.sent::<WidgetCoolDownNotify>().is_empty());
    }

    #[test]
    fn is_in_widget_capture_monster_match_tags_needs_the_tag_on_the_widget_and_the_monster() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.IsInWidgetCaptureMonsterMatchTags(context, 220043, 28030301, 1001))
             Record(context, ScriptLib.IsInWidgetCaptureMonsterMatchTags(context, 220043, 28030301, 1002))
             Record(context, ScriptLib.IsInWidgetCaptureMonsterMatchTags(context, 220043, 28030301, 1003))
             Record(context, ScriptLib.IsInWidgetCaptureMonsterMatchTags(context, 220003, 28030301, 1001))",
        );

        assert_eq!(harness.call(), ["true", "false", "false", "false"]);
    }
}
