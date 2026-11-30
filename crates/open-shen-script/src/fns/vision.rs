use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_proto::game::player_eye_point_state_notify::RegionSize;
use open_shen_proto::game::{CylinderRegionSize, PolygonRegionSize, VectorPlane};
use open_shen_types::{ConfigId, Uid, Vec3};
use open_shen_world_group::consts::RegionShape;
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::member;
use open_shen_world_group::region::{ScriptRegion, dummy_region, hold_eye_point};
use open_shen_world_scene::aoi::{
    EyePointSpec, EyeRegion, EyeStream, GroupVisionTypes, add_group_vision_types, clear_eye_point,
    del_group_vision_types, set_group_vision_types, set_region_group_vision,
};
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::InScene;
use tracing::debug;

use super::player::scene_player;
use super::region::avatar_pos;
use super::{bad, status};
use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;

/// Official `SetPlayerEyePointImpl`'s `fix_lod_level` when the script names none.
const NO_LOD: i32 = -1;

/// `TrySetPlayerEyePoint`'s `opt_type` that also sets the player's group vision types.
const SETS_VISION_TYPE: i64 = 1;

/// The Lua helper's reset set, `{1}`.
const RESET_VISION_TYPE: u32 = 1;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "SetPlayerEyePoint", set_player_eye_point)?;
    bind(
        lua,
        lib,
        "SetPlayerEyePointStream",
        set_player_eye_point_stream,
    )?;
    bind(lua, lib, "SetPlayerEyePointLOD", set_player_eye_point_lod)?;
    bind(lua, lib, "ClearPlayerEyePoint", clear_player_eye_point)?;
    bind(
        lua,
        lib,
        "SetPlayerGroupVisionType",
        set_player_group_vision_type,
    )?;
    bind(
        lua,
        lib,
        "AddPlayerGroupVisionType",
        add_player_group_vision_type,
    )?;
    bind(
        lua,
        lib,
        "DelPlayerGroupVisionType",
        del_player_group_vision_type,
    )?;
    bind(
        lua,
        lib,
        "GetPlayerGroupVisionType",
        get_player_group_vision_type,
    )?;
    bind(
        lua,
        lib,
        "ForbidPlayerRegionVision",
        forbid_player_region_vision,
    )?;
    bind(
        lua,
        lib,
        "RevertPlayerRegionVision",
        revert_player_region_vision,
    )?;
    bind(lua, lib, "TrySetPlayerEyePoint", try_set_player_eye_point)
}

fn set_player_eye_point(cx: &mut ScriptCx, (small, big): (u32, u32)) -> Result<i64, ScriptError> {
    eye_point_impl(cx, small, big, EyeStream::Stream, NO_LOD)
}

fn set_player_eye_point_stream(
    cx: &mut ScriptCx,
    (small, big, is_stream): (u32, u32, bool),
) -> Result<i64, ScriptError> {
    let stream = if is_stream {
        EyeStream::Stream
    } else {
        EyeStream::NoStream
    };
    eye_point_impl(cx, small, big, stream, NO_LOD)
}

fn set_player_eye_point_lod(
    cx: &mut ScriptCx,
    (small, big, lod): (u32, u32, i32),
) -> Result<i64, ScriptError> {
    eye_point_impl(cx, small, big, EyeStream::Stream, lod)
}

/// Official `SetPlayerEyePointImpl`: the small region of the own group, the big one its config.
fn eye_point_impl(
    cx: &mut ScriptCx,
    small: u32,
    big: u32,
    stream: EyeStream,
    fix_lod_level: i32,
) -> Result<i64, ScriptError> {
    let region = own_region(cx, small)?;
    let group = cx.group()?;
    let big_region = ConfigId(big);
    let big_shape = dummy_region(cx.world, group, big_region).ok_or_else(|| no_region(cx, big))?;
    let player = frame_player(cx)?;

    let spec = EyePointSpec {
        region: eye_region(cx, region, small)?,
        big_region,
        stream,
        fix_lod_level,
    };
    let set = hold_eye_point(cx.world, player, spec, big_shape);
    if let Err(error) = &set {
        debug!("eye point of region {small} not set: {error}");
    }

    Ok(status(set.is_ok()))
}

/// Official `ClearPlayerEyePoint`: 0 whether or not the frame's player held that region's point.
fn clear_player_eye_point(cx: &mut ScriptCx, region: u32) -> Result<i64, ScriptError> {
    let entity = own_region(cx, region)?;
    let player = frame_player(cx)?;
    clear_eye_point(cx.world, player, entity);

    Ok(0)
}

/// The pack's `Common/TD_Lib.lua` helper of this name: set inside `small`, clear outside `big`.
fn try_set_player_eye_point(
    cx: &mut ScriptCx,
    (small, big, opt_type, vision_types): (Table, Table, Option<i64>, Option<Vec<u32>>),
) -> Result<i64, ScriptError> {
    let small: u32 = small
        .get("config_id")
        .map_err(|error| bad("small_region", &error))?;
    let big: u32 = big
        .get("config_id")
        .map_err(|error| bad("big_region", &error))?;

    let group = cx.group()?;
    let shape = |config| {
        dummy_region(cx.world, group, ConfigId(config)).ok_or_else(|| no_region(cx, config))
    };
    let (small_shape, big_shape) = (shape(small)?, shape(big)?);

    let uid = cx.frame.uid.unwrap_or(Uid(0));
    let pos = avatar_pos(cx.world, cx.frame.scene, uid).ok_or(ScriptError::NoPlayer(uid))?;

    // The twin ignores what the set and clear answer and sets the vision types regardless.
    let types = if helper_contains(&small_shape, pos) == Some(true) {
        if let Err(error) = eye_point_impl(cx, small, big, EyeStream::Stream, NO_LOD) {
            debug!("eye point of region {small} not set: {error}");
        }
        vision_types
    } else if helper_contains(&big_shape, pos) == Some(false) {
        if let Err(error) = clear_player_eye_point(cx, small) {
            debug!("eye point of region {small} not cleared: {error}");
        }
        Some(vec![RESET_VISION_TYPE])
    } else {
        return Ok(0);
    };
    if let (Some(SETS_VISION_TYPE), Some(types)) = (opt_type, types) {
        set_player_group_vision_type(cx, (vec![uid.0], types))?;
    }

    Ok(0)
}

/// The Lua helper's `Is_In_Region`: a sphere or a cube only, any other shape is neither.
fn helper_contains(region: &ScriptRegion, pos: Vec3) -> Option<bool> {
    matches!(region.shape, RegionShape::Sphere | RegionShape::Cubic).then(|| region.contains(pos))
}

fn set_player_group_vision_type(
    cx: &mut ScriptCx,
    (uids, types): (Vec<u32>, Vec<u32>),
) -> Result<i64, ScriptError> {
    for_each_player(cx, &uids, &types, |world, player, types| {
        set_group_vision_types(world, player, types.clone());
    })
}

fn add_player_group_vision_type(
    cx: &mut ScriptCx,
    (uids, types): (Vec<u32>, Vec<u32>),
) -> Result<i64, ScriptError> {
    for_each_player(cx, &uids, &types, add_group_vision_types)
}

fn del_player_group_vision_type(
    cx: &mut ScriptCx,
    (uids, types): (Vec<u32>, Vec<u32>),
) -> Result<i64, ScriptError> {
    for_each_player(cx, &uids, &types, del_group_vision_types)
}

/// Official: an empty list fails, a uid not in the scene is skipped.
fn for_each_player(
    cx: &mut ScriptCx,
    uids: &[u32],
    types: &[u32],
    apply: impl Fn(&mut World, Entity, &BTreeSet<u32>),
) -> Result<i64, ScriptError> {
    let empty = |name| ScriptError::BadArgument {
        name,
        message: "empty".into(),
    };
    if uids.is_empty() {
        return Err(empty("uid_list"));
    }
    if types.is_empty() {
        return Err(empty("type_list"));
    }

    let types: BTreeSet<u32> = types.iter().copied().collect();
    for uid in uids {
        match scene_player(cx, *uid) {
            Some(player) => apply(cx.world, player, &types),
            None => debug!("vision types for {uid}, who is not in this scene"),
        }
    }

    Ok(0)
}

/// Official `getGroupVisionTypeSet` reads the final set, region types included.
fn get_player_group_vision_type(cx: &mut ScriptCx, uid: u32) -> Result<Vec<u32>, ScriptError> {
    let player = scene_player(cx, uid).ok_or(ScriptError::NoPlayer(Uid(uid)))?;
    let types = match cx.world.get::<GroupVisionTypes>(player) {
        Some(types) => types.final_set().iter().copied().collect(),
        None => GroupVisionTypes::default()
            .final_set()
            .iter()
            .copied()
            .collect(),
    };

    Ok(types)
}

fn forbid_player_region_vision(cx: &mut ScriptCx, uid: u32) -> Result<i64, ScriptError> {
    region_vision(cx, uid, false)
}

fn revert_player_region_vision(cx: &mut ScriptCx, uid: u32) -> Result<i64, ScriptError> {
    region_vision(cx, uid, true)
}

/// Official `setRegionGroupVisionActive` on `uid`'s view in the frame's scene.
fn region_vision(cx: &mut ScriptCx, uid: u32, active: bool) -> Result<i64, ScriptError> {
    let player = scene_player(cx, uid).ok_or(ScriptError::NoPlayer(Uid(uid)))?;
    set_region_group_vision(cx.world, player, active);

    Ok(0)
}

/// Official `findPlayerViewMgr(context.uid)`.
fn frame_player(cx: &ScriptCx) -> Result<Entity, ScriptError> {
    let uid = cx.frame.uid.unwrap_or(Uid(0));
    scene_player(cx, uid.0).ok_or(ScriptError::NoPlayer(uid))
}

fn own_region(cx: &ScriptCx, config: u32) -> Result<Entity, ScriptError> {
    let group = cx.group()?;
    member(cx.world, group, MemberKind::Region, ConfigId(config))
        .ok_or_else(|| no_region(cx, config))
}

fn no_region(cx: &ScriptCx, config: u32) -> ScriptError {
    ScriptError::NoEntity {
        group_id: cx.frame.group_id,
        config_id: ConfigId(config),
    }
}

fn eye_region(cx: &ScriptCx, region: Entity, config: u32) -> Result<EyeRegion, ScriptError> {
    let world: &World = cx.world;
    let (Some(in_scene), Some(transform), Some(shape)) = (
        world.get::<InScene>(region),
        world.get::<Transform>(region),
        world.get::<ScriptRegion>(region),
    ) else {
        return Err(no_region(cx, config));
    };

    Ok(EyeRegion {
        entity: region,
        id: in_scene.id,
        config_id: ConfigId(config),
        group_id: cx.frame.group_id,
        pos: transform.pos,
        shape: shape.shape as u32,
        size: region_size(shape),
    })
}

/// Official `notifyEyePointState`'s size, by shape.
fn region_size(region: &ScriptRegion) -> Option<RegionSize> {
    match region.shape {
        RegionShape::None => None,
        RegionShape::Sphere => Some(RegionSize::SphereRadius(region.radius)),
        RegionShape::Cubic => Some(RegionSize::CubicSize(to_vector(region.size))),
        RegionShape::Cylinder => Some(RegionSize::CylinderSize(CylinderRegionSize {
            radius: region.radius,
            height: region.height,
            ..CylinderRegionSize::default()
        })),
        RegionShape::Polygon => Some(RegionSize::PolygonSize(PolygonRegionSize {
            point_list: region
                .points
                .iter()
                .map(|point| VectorPlane {
                    x: point.x,
                    y: point.y,
                    ..VectorPlane::default()
                })
                .collect(),
            height: region.height,
            ..PolygonRegionSize::default()
        })),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_proto::game::PlayerEyePointStateNotify;
    use open_shen_types::{ConfigId, Vec3};
    use open_shen_world_scene::aoi::eye_point;

    use crate::testing::{Harness, OWNER};

    const EYE: &str = r#"
regions = {
    { config_id = 1, shape = RegionShape.SPHERE, radius = 10, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 2, shape = RegionShape.CYLINDER, radius = 5, height = 4, pos = { x = 300, y = 0, z = 300 } },
    { config_id = 3, shape = RegionShape.SPHERE, radius = 400, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 4, shape = RegionShape.SPHERE, radius = 5, pos = { x = 1000, y = 0, z = 1000 } },
    { config_id = 5, shape = RegionShape.SPHERE, radius = 8, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 6, shape = RegionShape.CYLINDER, radius = 8, height = 8, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 7, shape = RegionShape.SPHERE, radius = 5, pos = { x = 900, y = 0, z = 900 } },
}
triggers = {
    { config_id = 100, name = "enter", event = EventType.EVENT_ENTER_REGION, source = "", action = "action_enter", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { regions = { 1, 2, 4 }, triggers = { "enter" }, rand_weight = 100 } }
"#;

    /// The owner's avatar walks into region 1; `body` runs in its enter action.
    fn entered(body: &str) -> Harness {
        let script = format!("{EYE}\nfunction action_enter(context, evt)\n{body}\nend");
        let mut harness = Harness::new(&[(7, &script)]);
        harness.load(7);
        harness.enter_owner();
        let avatar = harness.avatar(Vec3::new(600.0, 0.0, 600.0));
        harness.tick();
        harness.log();
        harness.walk(avatar, Vec3::new(152.0, 0.0, 150.0));
        harness
    }

    fn owner(harness: &Harness) -> Entity {
        harness.world.resource::<PlayerIndex>().get(OWNER).unwrap()
    }

    fn eye_notifies(harness: &mut Harness) -> Vec<PlayerEyePointStateNotify> {
        harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .filter_map(|sent| PlayerEyePointStateNotify::try_from(sent.packet).ok())
            .collect()
    }

    #[test]
    fn the_three_eye_point_calls_pick_stream_and_lod_as_official() {
        let mut harness = entered(
            "Record(context, ScriptLib.SetPlayerEyePoint(context, 2, 3))\n\
             Record(context, ScriptLib.SetPlayerEyePointStream(context, 1, 3, false))\n\
             Record(context, ScriptLib.SetPlayerEyePointLOD(context, 2, 3, 4))",
        );
        assert_eq!(harness.log(), ["7 0", "7 0", "7 0"]);
        let sent = eye_notifies(&mut harness);
        let picked: Vec<(u32, bool, i32)> = sent
            .iter()
            .map(|notify| {
                (
                    notify.region_config_id,
                    notify.is_filter_stream_pos,
                    notify.fix_lod_level,
                )
            })
            .collect();
        assert_eq!(picked, [(2, true, -1), (1, false, -1), (2, true, 4)]);
        let cylinder = sent[0].region_size.clone().unwrap();
        assert_eq!(
            cylinder,
            super::RegionSize::CylinderSize(super::CylinderRegionSize {
                radius: 5.0,
                height: 4.0,
                ..Default::default()
            })
        );
    }

    #[test]
    fn a_missing_small_or_big_region_fails_and_sets_nothing() {
        let mut harness = entered(
            "Record(context, ScriptLib.SetPlayerEyePoint(context, 9, 3))\n\
             Record(context, ScriptLib.SetPlayerEyePoint(context, 1, 9))",
        );
        assert_eq!(harness.log(), ["7 -1", "7 -1"]);
        let player = owner(&harness);
        assert!(eye_point(&harness.world, player).is_none());
    }

    #[test]
    fn clearing_answers_0_and_drops_only_that_regions_point() {
        let mut harness = entered(
            "Record(context, ScriptLib.SetPlayerEyePoint(context, 1, 3))\n\
             Record(context, ScriptLib.ClearPlayerEyePoint(context, 2))\n\
             Record(context, ScriptLib.ClearPlayerEyePoint(context, 1))\n\
             Record(context, ScriptLib.ClearPlayerEyePoint(context, 9))",
        );
        assert_eq!(harness.log(), ["7 0", "7 0", "7 0", "7 -1"]);
        let player = owner(&harness);
        assert!(eye_point(&harness.world, player).is_none());
        let used: Vec<bool> = eye_notifies(&mut harness)
            .iter()
            .map(|notify| notify.is_use_eye_point)
            .collect();
        assert_eq!(used, [true, false]);
    }

    #[test]
    fn try_set_inside_the_small_region_sets_its_point_and_on_opt_1_the_vision_types() {
        let mut harness = entered(&format!(
            "Record(context, ScriptLib.TrySetPlayerEyePoint(context, regions[1], regions[3], 1, {{4}}))\n\
             Record(context, table.concat(ScriptLib.GetPlayerGroupVisionType(context, {owner}), \",\"))",
            owner = OWNER.0
        ));
        assert_eq!(harness.log(), ["7 0", "7 4"]);
        let player = owner(&harness);
        let held = eye_point(&harness.world, player).unwrap();
        assert_eq!(
            (held.spec.region.config_id, held.spec.big_region),
            (ConfigId(1), ConfigId(3))
        );
    }

    #[test]
    fn try_set_outside_the_big_region_clears_and_on_opt_1_resets_the_vision_types() {
        let mut harness = entered(&format!(
            "Record(context, ScriptLib.SetPlayerEyePoint(context, 4, 4))\n\
             Record(context, ScriptLib.SetPlayerGroupVisionType(context, {{{owner}}}, {{4}}))\n\
             Record(context, ScriptLib.TrySetPlayerEyePoint(context, regions[4], regions[4], 1, {{4}}))\n\
             Record(context, table.concat(ScriptLib.GetPlayerGroupVisionType(context, {owner}), \",\"))",
            owner = OWNER.0
        ));
        assert_eq!(harness.log(), ["7 0", "7 0", "7 0", "7 1"]);
        let player = owner(&harness);
        assert!(eye_point(&harness.world, player).is_none());
    }

    #[test]
    fn try_set_between_the_regions_keeps_the_point_and_the_vision_types() {
        let mut harness = entered(&format!(
            "Record(context, ScriptLib.SetPlayerEyePoint(context, 4, 3))\n\
             Record(context, ScriptLib.TrySetPlayerEyePoint(context, regions[4], regions[3], 1, {{4}}))\n\
             Record(context, table.concat(ScriptLib.GetPlayerGroupVisionType(context, {owner}), \",\"))",
            owner = OWNER.0
        ));
        assert_eq!(harness.log(), ["7 0", "7 0", "7 1"]);
        let player = owner(&harness);
        let held = eye_point(&harness.world, player).unwrap();
        assert_eq!(held.spec.region.config_id, ConfigId(4));
    }

    #[test]
    fn try_set_on_opt_0_sets_the_point_and_leaves_the_vision_types() {
        let mut harness = entered(&format!(
            "Record(context, ScriptLib.TrySetPlayerEyePoint(context, regions[1], regions[3], 0, {{4}}))\n\
             Record(context, table.concat(ScriptLib.GetPlayerGroupVisionType(context, {owner}), \",\"))",
            owner = OWNER.0
        ));
        assert_eq!(harness.log(), ["7 0", "7 1"]);
        let player = owner(&harness);
        let held = eye_point(&harness.world, player).unwrap();
        assert_eq!(held.spec.region.config_id, ConfigId(1));
    }

    #[test]
    fn try_set_applies_the_vision_types_even_when_the_set_or_clear_fails() {
        let mut harness = entered(&format!(
            "Record(context, ScriptLib.TrySetPlayerEyePoint(context, regions[5], regions[3], 1, {{4}}))\n\
             Record(context, table.concat(ScriptLib.GetPlayerGroupVisionType(context, {owner}), \",\"))\n\
             Record(context, ScriptLib.TrySetPlayerEyePoint(context, regions[7], regions[7], 1, {{4}}))\n\
             Record(context, table.concat(ScriptLib.GetPlayerGroupVisionType(context, {owner}), \",\"))",
            owner = OWNER.0
        ));
        assert_eq!(harness.log(), ["7 0", "7 4", "7 0", "7 1"]);
        let player = owner(&harness);
        assert!(eye_point(&harness.world, player).is_none());
    }

    #[test]
    fn try_set_takes_a_nil_opt_type_or_vision_list_as_no_vision_change() {
        let mut harness = entered(&format!(
            "Record(context, ScriptLib.TrySetPlayerEyePoint(context, regions[1], regions[3]))\n\
             Record(context, ScriptLib.TrySetPlayerEyePoint(context, regions[1], regions[3], 1))\n\
             Record(context, table.concat(ScriptLib.GetPlayerGroupVisionType(context, {owner}), \",\"))",
            owner = OWNER.0
        ));
        assert_eq!(harness.log(), ["7 0", "7 0", "7 1"]);
        let player = owner(&harness);
        let held = eye_point(&harness.world, player).unwrap();
        assert_eq!(held.spec.region.config_id, ConfigId(1));
    }

    #[test]
    fn try_set_neither_sets_nor_clears_on_a_region_shape_the_helper_cannot_test() {
        let mut harness = entered(&format!(
            "Record(context, ScriptLib.SetPlayerGroupVisionType(context, {{{owner}}}, {{5}}))\n\
             Record(context, ScriptLib.TrySetPlayerEyePoint(context, regions[6], regions[3], 1, {{4}}))\n\
             Record(context, ScriptLib.TrySetPlayerEyePoint(context, regions[2], regions[2], 1, {{4}}))\n\
             Record(context, table.concat(ScriptLib.GetPlayerGroupVisionType(context, {owner}), \",\"))",
            owner = OWNER.0
        ));
        assert_eq!(harness.log(), ["7 0", "7 0", "7 0", "7 5"]);
        let player = owner(&harness);
        assert!(eye_point(&harness.world, player).is_none());
    }

    #[test]
    fn region_vision_switches_by_uid_and_fail_for_one_not_in_the_scene() {
        let script = EYE.replace("radius = 10,", "radius = 10, vision_type_list = { 5 },");
        let body = format!(
            "local function final() return table.concat(ScriptLib.GetPlayerGroupVisionType(context, {owner}), \",\") end\n\
             Record(context, ScriptLib.ForbidPlayerRegionVision(context, {owner}))\n\
             Record(context, final())\n\
             Record(context, ScriptLib.RevertPlayerRegionVision(context, {owner}))\n\
             Record(context, final())\n\
             Record(context, ScriptLib.ForbidPlayerRegionVision(context, 99))\n\
             Record(context, ScriptLib.RevertPlayerRegionVision(context, 99))",
            owner = OWNER.0
        );
        let mut harness = Harness::new(&[(
            7,
            &format!("{script}\nfunction action_enter(context, evt)\n{body}\nend"),
        )]);
        harness.load(7);
        harness.enter_owner();
        let avatar = harness.avatar(Vec3::new(600.0, 0.0, 600.0));
        harness.tick();
        harness.log();
        harness.walk(avatar, Vec3::new(152.0, 0.0, 150.0));

        assert_eq!(
            harness.log(),
            ["7 0", "7 1", "7 0", "7 1,5", "7 -1", "7 -1"]
        );
    }

    #[test]
    fn vision_type_calls_take_uid_lists_and_the_getter_reads_the_final_set() {
        let mut harness = entered(&format!(
            "Record(context, ScriptLib.SetPlayerGroupVisionType(context, {{{owner}, 99}}, {{4, 5}}))\n\
             Record(context, ScriptLib.AddPlayerGroupVisionType(context, {{{owner}}}, {{6}}))\n\
             Record(context, ScriptLib.DelPlayerGroupVisionType(context, {{{owner}}}, {{4}}))\n\
             Record(context, ScriptLib.SetPlayerGroupVisionType(context, {{}}, {{4}}))\n\
             Record(context, table.concat(ScriptLib.GetPlayerGroupVisionType(context, {owner}), \",\"))\n\
             Record(context, #ScriptLib.GetPlayerGroupVisionType(context, 99))",
            owner = OWNER.0
        ));
        assert_eq!(harness.log(), ["7 0", "7 0", "7 0", "7 -1", "7 5,6", "7 0"]);
    }
}
