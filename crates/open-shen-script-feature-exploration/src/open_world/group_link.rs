use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::open_world::group_link;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::GroupId;

use crate::owner::scene_owner;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "ActivateGroupLinkBundle", activate_by_group)?;
    bind(lua, lib, "DeactivateGroupLinkBundle", deactivate_by_group)?;
    bind(lua, lib, "FinishGroupLinkBundle", finish_by_group)?;
    bind(lua, lib, "ActivateGroupLinkBundleByBundleId", activate)?;
    bind(lua, lib, "DeactivateGroupLinkBundleByBundleId", deactivate)?;
    bind(lua, lib, "FinishGroupLinkBundleByBundleId", finish)?;

    bind(
        lua,
        lib,
        "updateBundleMarkShowStateByGroupId",
        update_mark_by_group,
    )
}

/// -1 unless the group's bundle is registered with the owner.
fn activate_by_group(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    let Some(bundle_id) = registered_bundle(cx, owner, group_id) else {
        return Ok(-1);
    };

    Ok(status(group_link::activate(cx.world, owner, bundle_id)))
}

fn deactivate_by_group(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    let Some(bundle_id) = registered_bundle(cx, owner, group_id) else {
        return Ok(-1);
    };

    Ok(status(group_link::deactivate(cx.world, owner, bundle_id)))
}

fn finish_by_group(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    let Some(bundle_id) = bundle_of_group(cx, group_id) else {
        return Ok(-1);
    };

    Ok(status(group_link::finish(cx.world, owner, bundle_id)))
}

fn activate(cx: &mut ScriptCx, bundle_id: u32) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    Ok(status(group_link::activate(cx.world, owner, bundle_id)))
}

fn deactivate(cx: &mut ScriptCx, bundle_id: u32) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    Ok(status(group_link::deactivate(cx.world, owner, bundle_id)))
}

fn finish(cx: &mut ScriptCx, bundle_id: u32) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    Ok(status(group_link::finish(cx.world, owner, bundle_id)))
}

/// Reads 0 even for a bundle the owner does not hold.
///
/// -1 only for a group in no bundle.
fn update_mark_by_group(
    cx: &mut ScriptCx,
    (group_id, is_show): (u32, bool),
) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    let Some(bundle_id) = bundle_of_group(cx, group_id) else {
        return Ok(-1);
    };
    group_link::set_mark_shown(cx.world, owner, bundle_id, is_show);

    Ok(0)
}

fn bundle_of_group(cx: &ScriptCx, group_id: u32) -> Option<u32> {
    let data = &cx.world.resource::<GameData>().0;
    group_link::bundle_of_group(data.exploration(), GroupId(group_id))
}

fn registered_bundle(cx: &ScriptCx, owner: Entity, group_id: u32) -> Option<u32> {
    let bundle_id = bundle_of_group(cx, group_id)?;
    group_link::is_registered(cx.world, owner, bundle_id).then_some(bundle_id)
}

fn status(done: bool) -> i64 {
    if done { 0 } else { -1 }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_ecs::prelude::PlayerUid;
    use open_shen_feature_exploration::open_world::group_link::GroupLinks;

    use crate::testing::{Harness, LINK_BUNDLE};

    #[test]
    fn finish_group_link_bundle_finishes_the_bundle_of_the_group_and_minus_one_otherwise() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.FinishGroupLinkBundle(context, 9))
             Record(context, ScriptLib.FinishGroupLinkBundle(context, 8))
             Record(context, ScriptLib.FinishGroupLinkBundle(context, 7))",
        );
        harness.put_bundle();

        assert_eq!(harness.call(), ["-1", "0", "-1"]);
        let links = harness.links();
        assert!(links.bundles.is_empty());
        assert_eq!(links.finished[&2016].bundles, BTreeSet::from([LINK_BUNDLE]));
    }

    #[test]
    fn activate_and_deactivate_by_group_need_a_registered_bundle_in_the_other_state() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.DeactivateGroupLinkBundle(context, 7))
             Record(context, ScriptLib.ActivateGroupLinkBundle(context, 7))
             Record(context, ScriptLib.ActivateGroupLinkBundle(context, 8))
             Record(context, ScriptLib.ActivateGroupLinkBundle(context, 10))
             Record(context, ScriptLib.ActivateGroupLinkBundle(context, 9))
             Record(context, ScriptLib.DeactivateGroupLinkBundle(context, 8))",
        );
        harness.put_bundle();
        assert_eq!(harness.call(), ["-1", "0", "-1", "-1", "-1", "0"]);
        assert!(!harness.links().bundles[&LINK_BUNDLE].activated);
    }

    #[test]
    fn the_bundle_id_forms_act_on_the_bundle_itself() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.ActivateGroupLinkBundleByBundleId(context, 20160112))
             Record(context, ScriptLib.ActivateGroupLinkBundleByBundleId(context, 20160112))
             Record(context, ScriptLib.DeactivateGroupLinkBundleByBundleId(context, 20160112))
             Record(context, ScriptLib.ActivateGroupLinkBundleByBundleId(context, 20160113))
             Record(context, ScriptLib.FinishGroupLinkBundleByBundleId(context, 20160112))
             Record(context, ScriptLib.FinishGroupLinkBundleByBundleId(context, 20160112))",
        );
        harness.put_bundle();
        assert_eq!(harness.call(), ["0", "-1", "0", "-1", "0", "-1"]);
        assert!(harness.links().bundles.is_empty());
    }

    #[test]
    fn update_bundle_mark_show_state_is_minus_one_only_for_a_group_in_no_bundle() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.updateBundleMarkShowStateByGroupId(context, 9, true))
             Record(context, ScriptLib.updateBundleMarkShowStateByGroupId(context, 10, false))
             Record(context, ScriptLib.updateBundleMarkShowStateByGroupId(context, 8, false))",
        );
        harness.put_bundle();
        assert_eq!(harness.call(), ["-1", "0", "0"]);
        assert!(!harness.links().bundles[&LINK_BUNDLE].show_mark);
    }

    #[test]
    fn group_link_bindings_fail_without_the_scene_owner() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.ActivateGroupLinkBundle(context, 8))
             Record(context, ScriptLib.DeactivateGroupLinkBundle(context, 8))
             Record(context, ScriptLib.FinishGroupLinkBundle(context, 8))
             Record(context, ScriptLib.ActivateGroupLinkBundleByBundleId(context, 20160112))
             Record(context, ScriptLib.DeactivateGroupLinkBundleByBundleId(context, 20160112))
             Record(context, ScriptLib.FinishGroupLinkBundleByBundleId(context, 20160112))
             Record(context, ScriptLib.updateBundleMarkShowStateByGroupId(context, 8, false))",
        );
        harness.put_bundle();
        let owner = harness.owner();
        let before = harness.links();
        harness.world.entity_mut(owner).remove::<PlayerUid>();

        assert_eq!(harness.call(), ["-1"; 7]);
        assert_eq!(harness.world.get::<GroupLinks>(owner), Some(&before));
    }
}
