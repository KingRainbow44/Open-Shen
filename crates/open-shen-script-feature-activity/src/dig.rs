use open_shen_ecs::prelude::*;
use open_shen_feature_activity::dig::{DigTarget, opening_dig, set_target};
use open_shen_feature_exploration::group_link::{GroupLinkReads, bundle_of_group};
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::ConfigId;
use open_shen_world_group::group::Group;
use tracing::debug;

/// Official `setSearchingTarget`'s answer for a group, gadget or hint group it cannot find.
const TARGET_NOT_FOUND: i64 = 5;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "DigRetractAllWidget", retract_all_widgets)?;
    bind(lua, lib, "DigSetSearchingTarget", set_searching_target)
}

/// Official `setSearchingTarget`: an unchanged target answers 0 too.
fn set_searching_target(cx: &mut ScriptCx, config_id: u32) -> Result<i64, ScriptError> {
    let owner = opening(cx)?;
    let group_id = cx.frame.group_id;
    let data = cx.world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let Some(bundle_id) = bundle_of_group(tables, group_id) else {
        debug!(
            "dig target refused: group {} is in no group link bundle",
            group_id.0
        );
        return Ok(TARGET_NOT_FOUND);
    };
    let script = cx
        .frame
        .group
        .and_then(|group| cx.world.get::<Group>(group));
    let gadget = script.and_then(|group| {
        let mut gadgets = group.script.gadgets.iter();
        gadgets
            .find(|gadget| gadget.config_id == ConfigId(config_id))
            .cloned()
    });
    let Some(gadget) = gadget else {
        debug!(
            "dig target refused: group {} has no gadget {config_id}",
            group_id.0
        );
        return Ok(TARGET_NOT_FOUND);
    };
    let hint_group = tables
        .group_link_bundles
        .get(bundle_id)
        .map(|row| row.hint_group);
    let reads = cx.world.get_resource::<GroupLinkReads>().copied();
    let place = hint_group
        .zip(reads)
        .and_then(|(hint, reads)| (reads.group_place)(cx.world, hint));
    let Some((_, center)) = place else {
        debug!("dig target refused: bundle {bundle_id}'s hint group has no place");
        return Ok(TARGET_NOT_FOUND);
    };

    let target = DigTarget {
        group: group_id,
        config_id,
        pos: gadget.pos,
        center,
    };
    if !set_target(cx.world, owner, bundle_id, target) {
        debug!("dig target of bundle {bundle_id} unchanged");
    }
    Ok(0)
}

/// Official `clearSearchingGadget`: no dig scanner gadget exists to destroy, and its notify has no
/// command.
fn retract_all_widgets(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    opening(cx)?;
    debug!("dig widgets retracted, none held; `DigActivityMarkPointChangeNotify` not sent");
    Ok(0)
}

/// Official `Scene::getOwnPlayer`, then its opening dig.
fn opening(cx: &ScriptCx) -> Result<Entity, ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    let owner = owner.ok_or(ScriptError::NoPlayer(uid))?;
    match opening_dig(cx.world, owner) {
        Some(_) => Ok(owner),
        None => Err(ScriptError::BadArgument {
            name: "context",
            message: "no opening dig activity".into(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_feature_activity::dig::DigTargets;
    use open_shen_types::GroupId;

    use crate::testing::{DIG, DIG_BUNDLE, DIG_HINT_POS, Harness};

    fn set(config_id: u32) -> String {
        format!("Record(context, ScriptLib.DigSetSearchingTarget(context, {config_id}))")
    }

    #[test]
    fn a_searching_target_is_set_once_per_bundle() {
        let mut harness = Harness::new(&format!("{}\n{}", set(60), set(60)));
        harness.open(DIG);

        assert_eq!(harness.call(), ["0", "0"]);
        let owner = harness.owner();
        let targets = harness.world.get::<DigTargets>(owner).unwrap();
        let target = targets.0.get(&DIG_BUNDLE).unwrap();
        assert_eq!((target.group, target.config_id), (GroupId(7), 60));
        assert_eq!(target.center, DIG_HINT_POS);
    }

    #[test]
    fn a_searching_target_outside_a_bundle_or_script_answers_five() {
        let mut harness = Harness::new(&set(99));
        harness.open(DIG);
        assert_eq!(harness.call(), ["5"]);

        assert_eq!(harness.call_without_group(), ["5"]);
    }

    #[test]
    fn retracting_the_dig_widgets_needs_the_activity() {
        let call = format!(
            "{}\nRecord(context, ScriptLib.DigRetractAllWidget(context))",
            set(60)
        );
        let mut harness = Harness::new(&call);
        assert_eq!(harness.call(), ["-1", "-1"]);

        harness.open(DIG);
        assert_eq!(harness.call(), ["0", "0"]);
    }
}
