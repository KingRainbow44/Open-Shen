use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::region_search::plays_of_region;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};

use crate::owner::scene_owner;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "AddRegionRecycleProgress", add_progress)?;
    bind(lua, lib, "AddRegionSearchProgress", add_progress)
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
    use crate::testing::{Harness, SEARCHED_REGION};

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
}
