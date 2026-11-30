//! The `ScriptLib` calls one gallery kind answers: handball, coin collect, instable spray.

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{Uid, Vec3};
use open_shen_world_play::gallery::coin_collect::CoinCollectSkills;
use open_shen_world_play::gallery::{self, GalleryId, handball, instable_spray};
use open_shen_world_play::{Gallery, GalleryKind};

use crate::gallery::refused;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "SetHandballGalleryBallPosAndRot",
        set_handball_ball,
    )?;
    bind(
        lua,
        lib,
        "GetCoinCollectGalleryPlayerSkillInfo",
        coin_collect_skill_info,
    )?;
    bind(lua, lib, "InstableSprayRandomBuffs", instable_spray_buffs)?;
    bind(lua, lib, "InstableSprayGetSGVByBuffId", instable_spray_sgv)
}

fn set_handball_ball(
    cx: &mut ScriptCx,
    (gallery_id, pos, rot): (u32, Table, Table),
) -> Result<i64, ScriptError> {
    let gallery = find(cx, gallery_id, GalleryKind::Handball)?;
    let (pos, rot) = (vector("pos", &pos)?, vector("rot", &rot)?);
    handball::set_ball(cx.world, gallery, pos, rot).map_err(refused)?;
    Ok(0)
}

/// `{skill_no, recharge_speed_faster, collect_range_bigger}`, the flags as 0 or 1.
fn coin_collect_skill_info(
    cx: &mut ScriptCx,
    (uid, gallery_id): (u32, u32),
) -> Result<Vec<u32>, ScriptError> {
    let gallery = find(cx, gallery_id, GalleryKind::CoinCollect)?;
    let skills = cx.world.get::<CoinCollectSkills>(gallery);
    let skill_no = skills
        .and_then(|skills| skills.0.get(&Uid(uid)).copied())
        .ok_or_else(|| ScriptError::BadArgument {
            name: "uid",
            message: format!("{uid} chose no skill"),
        })?;
    let data = cx.world.resource::<GameData>().0.clone();
    let row = data
        .activity()
        .coin_collect_skills
        .get(skill_no)
        .ok_or_else(|| ScriptError::BadArgument {
            name: "uid",
            message: format!("skill {skill_no} has no row"),
        })?;

    Ok(vec![
        skill_no,
        row.recharge_speed_faster.into(),
        row.collect_range_bigger.into(),
    ])
}

/// Official reads `stage` only into its log; a failed roll is `{}`.
fn instable_spray_buffs(cx: &mut ScriptCx, gallery_id: u32) -> Result<Vec<u32>, ScriptError> {
    let gallery = find(cx, gallery_id, GalleryKind::InstableSpray)?;
    instable_spray::do_buff_gacha(cx.world, gallery).ok_or_else(|| ScriptError::BadArgument {
        name: "gallery_id",
        message: "no buff rolled: no level, a time past the last stage or no weight".into(),
    })
}

fn instable_spray_sgv(cx: &mut ScriptCx, buff_id: u32) -> Result<String, ScriptError> {
    let data = cx.world.resource::<GameData>().0.clone();
    let row = data
        .activity()
        .instable_spray_buffs
        .get(buff_id)
        .ok_or_else(|| ScriptError::BadArgument {
            name: "buff_id",
            message: format!("{buff_id} has no row"),
        })?;

    Ok(row.sgv.clone())
}

/// Official `SceneGalleryComp::findGallery<T>` on the context's scene.
fn find(cx: &ScriptCx, gallery_id: u32, kind: GalleryKind) -> Result<Entity, ScriptError> {
    gallery::find(cx.world, cx.frame.scene, GalleryId(gallery_id))
        .filter(|gallery| {
            cx.world
                .get::<Gallery>(*gallery)
                .is_some_and(|held| held.kind == kind)
        })
        .ok_or_else(|| ScriptError::BadArgument {
            name: "gallery_id",
            message: format!("no {kind:?} gallery {gallery_id} in this scene"),
        })
}

/// `{x, y, z}` with every axis, as official `getTableValue` reads the three.
fn vector(name: &'static str, table: &Table) -> Result<Vec3, ScriptError> {
    let axis = |axis: &str| -> Result<f32, ScriptError> {
        let value: Option<f32> = table.get(axis).map_err(|error| ScriptError::BadArgument {
            name,
            message: error.to_string(),
        })?;
        value.ok_or_else(|| ScriptError::BadArgument {
            name,
            message: format!("no {axis}"),
        })
    };

    Ok(Vec3::new(axis("x")?, axis("y")?, axis("z")?))
}

#[cfg(test)]
mod tests {
    use open_shen_types::{Uid, Vec3};
    use open_shen_world_play::gallery::coin_collect::CoinCollectSkills;
    use open_shen_world_play::gallery::handball::{BallPlace, HandballBall};
    use open_shen_world_play::gallery::{self, GalleryId};

    use crate::testing::{COIN_COLLECT, HANDBALL, Harness};

    #[test]
    fn set_handball_gallery_ball_pos_and_rot_places_the_ball_of_a_running_handball_gallery() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.SetHandballGalleryBallPosAndRot(context, 9001, {x = 1, y = 2, z = 3}, {x = 0, y = 90, z = 0}))
             ScriptLib.StartGallery(context, 9001)
             Record(context, ScriptLib.SetHandballGalleryBallPosAndRot(context, 9001, {x = 1, y = 2.5, z = 3}, {x = 0, y = 90, z = 0}))",
        );

        assert_eq!(harness.call(), ["-1", "0"]);
        let gallery = gallery::find(&harness.world, harness.scene(), GalleryId(HANDBALL));
        let ball = harness.world.get::<HandballBall>(gallery.unwrap()).unwrap();
        let place = BallPlace {
            pos: Vec3::new(1.0, 2.5, 3.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
        };
        assert_eq!(ball.0, Some(place));
    }

    #[test]
    fn set_handball_gallery_ball_pos_and_rot_refuses_another_kind_or_a_missing_axis() {
        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 1001)
             Record(context, ScriptLib.SetHandballGalleryBallPosAndRot(context, 1001, {x = 1, y = 2, z = 3}, {x = 0, y = 0, z = 0}))
             ScriptLib.StopGallery(context, 1001, false)
             ScriptLib.StartGallery(context, 9001)
             Record(context, ScriptLib.SetHandballGalleryBallPosAndRot(context, 9001, {x = 1, y = 2}, {x = 0, y = 0, z = 0}))
             Record(context, ScriptLib.SetHandballGalleryBallPosAndRot(context, 9001, {x = 1, y = 2, z = 3}, {y = 0, z = 0}))
             Record(context, ScriptLib.SetHandballGalleryBallPosAndRot(context, 9001, {x = 1, y = 2, z = 3}))",
        );

        assert_eq!(harness.call(), ["-1", "-1", "-1", "-1", "stop 1001 0 3"]);
        let gallery = gallery::find(&harness.world, harness.scene(), GalleryId(HANDBALL));
        let ball = harness.world.get::<HandballBall>(gallery.unwrap()).unwrap();
        assert_eq!(ball.0, None);
    }

    #[test]
    fn get_coin_collect_gallery_player_skill_info_reads_the_choice_and_its_skill_row() {
        let mut harness = Harness::new(
            "Record(context, #ScriptLib.GetCoinCollectGalleryPlayerSkillInfo(context, 1, 33001))
             Record(context, table.concat(ScriptLib.GetCoinCollectGalleryPlayerSkillInfo(context, 1, 33001), ','))
             Record(context, table.concat(ScriptLib.GetCoinCollectGalleryPlayerSkillInfo(context, 2, 33001), ','))
             Record(context, #ScriptLib.GetCoinCollectGalleryPlayerSkillInfo(context, 3, 33001))
             Record(context, #ScriptLib.GetCoinCollectGalleryPlayerSkillInfo(context, 4, 33001))
             ScriptLib.StopGallery(context, 33001, false)
             ScriptLib.StartGallery(context, 1001)
             Record(context, #ScriptLib.GetCoinCollectGalleryPlayerSkillInfo(context, 1, 1001))",
        );
        let scene = harness.scene();
        let gallery = gallery::start(&mut harness.world, scene, GalleryId(COIN_COLLECT)).unwrap();
        let mut skills = harness.world.get_mut::<CoinCollectSkills>(gallery).unwrap();
        skills.0.extend([(Uid(1), 3), (Uid(2), 4), (Uid(3), 9)]);

        let lines = harness.call();

        assert_eq!(
            lines,
            ["3", "3,1,1", "4,0,1", "0", "0", "0", "stop 33001 0 3"]
        );
    }

    #[test]
    fn instable_spray_random_buffs_rolls_distinct_level_buffs_of_a_running_gallery() {
        let mut harness = Harness::new(
            "Record(context, #ScriptLib.InstableSprayRandomBuffs(context, 46001, 1))
             ScriptLib.StartGallery(context, 46001)
             local level = { [22] = true, [23] = true, [40] = true, [33] = true }
             local distinct = {}
             for _, buff in ipairs(ScriptLib.InstableSprayRandomBuffs(context, 46001, 1)) do
                 if level[buff] then distinct[buff] = true end
             end
             local count = 0
             for _ in pairs(distinct) do count = count + 1 end
             Record(context, count)",
        );

        assert_eq!(harness.call(), ["0", "3"]);
    }

    #[test]
    fn instable_spray_get_sgv_by_buff_id_reads_the_buff_row() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.InstableSprayGetSGVByBuffId(context, 22))
             Record(context, '[' .. ScriptLib.InstableSprayGetSGVByBuffId(context, 99) .. ']')
             Record(context, '[' .. ScriptLib.InstableSprayGetSGVByBuffId(context, 0) .. ']')",
        );

        assert_eq!(harness.call(), ["SGV_ELEC_BUFF", "[]", "[]"]);
    }
}
