use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::region_search::plays_of_region;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_proto::game::RegionSearchNotify;
use open_shen_script::{ScriptCx, ScriptError, bind};

use crate::owner::scene_owner;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "AddRegionRecycleProgress", add_progress)?;
    bind(lua, lib, "AddRegionSearchProgress", add_search_progress)
}

/// Official `notifyToAllPlayer` after the walk: no play is open, so the list is empty.
fn add_search_progress(cx: &mut ScriptCx, args: (u32, u32)) -> Result<i64, ScriptError> {
    add_progress(cx, args)?;

    let notify = RegionSearchNotify {
        uid: cx.frame.owner_uid.0,
        ..RegionSearchNotify::default()
    };
    send(cx.world, Recipient::World { except: None }, notify);

    Ok(0)
}

/// Official walks the region's open plays, and nothing opens one in 7.2 (079), so it adds nothing.
fn add_progress(cx: &mut ScriptCx, (region_id, _add): (u32, u32)) -> Result<i64, ScriptError> {
    scene_owner(cx)?;
    let data = cx.world.resource::<GameData>().0.clone();
    if plays_of_region(data.exploration(), region_id).is_empty() {
        return Err(ScriptError::BadArgument {
            name: "region_id",
            message: format!("no region search play searches region {region_id}"),
        });
    }

    Ok(0)
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::Recipient;
    use open_shen_proto::game::RegionSearchNotify;

    use crate::testing::{Harness, OWNER, SEARCHED_REGION};

    #[test]
    fn region_progress_is_0_for_a_searched_region_and_minus_one_otherwise() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.AddRegionSearchProgress(context, {SEARCHED_REGION}, 1))
             Record(context, ScriptLib.AddRegionRecycleProgress(context, {SEARCHED_REGION}, 1))
             Record(context, ScriptLib.AddRegionSearchProgress(context, 7, 1))
             Record(context, ScriptLib.AddRegionRecycleProgress(context, 7, 1))"
        ));

        assert_eq!(harness.call(), ["0", "0", "-1", "-1"]);
    }

    #[test]
    fn a_search_add_tells_the_world_and_a_recycle_add_does_not() {
        let mut harness = Harness::new(&format!(
            "ScriptLib.AddRegionRecycleProgress(context, {SEARCHED_REGION}, 1)
             ScriptLib.AddRegionSearchProgress(context, 7, 1)"
        ));
        harness.call();
        assert!(harness.sent::<RegionSearchNotify>().is_empty());

        let mut harness = Harness::new(&format!(
            "ScriptLib.AddRegionSearchProgress(context, {SEARCHED_REGION}, 1)"
        ));
        harness.call();

        let expected = RegionSearchNotify {
            uid: OWNER.0,
            ..RegionSearchNotify::default()
        };
        let sent = harness.sent::<RegionSearchNotify>();
        assert_eq!(sent, [(Recipient::World { except: None }, expected)]);
    }
}
