use open_shen_feature_exploration::region_search;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};

use crate::owner::scene_owner;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "AddRegionRecycleProgress", add_recycle_progress)?;
    bind(lua, lib, "AddRegionSearchProgress", add_search_progress)
}

/// Official `addSearchProgress` on the scene owner, then `notifyToAllPlayer`.
fn add_search_progress(
    cx: &mut ScriptCx,
    (region_id, add): (u32, u32),
) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    let code = region_search::add_search_progress(cx.world, owner, region_id, add);
    answer(code, region_id)
}

fn add_recycle_progress(
    cx: &mut ScriptCx,
    (region_id, add): (u32, u32),
) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    let code = region_search::add_recycle_progress(cx.world, owner, region_id, add);
    answer(code, region_id)
}

fn answer(code: i32, region_id: u32) -> Result<i64, ScriptError> {
    if code < 0 {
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
