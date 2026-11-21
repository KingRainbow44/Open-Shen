//! The dungeon entry crossing: `DungeonEntryInfoReq`, official `onDungeonEntryInfoReq`.

use open_shen_ecs::prelude::*;
use open_shen_player_core::dungeon_records::{self, WeeklyBossRules};
use open_shen_proto::game::{DungeonEntryInfo, DungeonEntryInfoReq, DungeonEntryInfoRsp};
use open_shen_types::{DungeonId, PointId, Retcode, SceneId, UnixMillis};
use open_shen_world_dungeon::entry::{dungeons_at, recommend};
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::WorldState;
use tracing::debug;

/// Official `last_get_dungeon_entry_info_req_time_ms_` and its count; not saved.
#[derive(Component, Debug, Default)]
struct RequestWindow {
    start: UnixMillis,
    count: u32,
}

const WINDOW_MS: u64 = 1000;
const REQUESTS_PER_WINDOW: u32 = 2;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(dungeon_entry_info);
}

/// Counts the request; true past the second one within a second of the window's first.
fn too_frequent(window: &mut RequestWindow, now: UnixMillis) -> bool {
    if now.0 >= window.start.0 + WINDOW_MS {
        *window = RequestWindow {
            start: now,
            count: 1,
        };
        return false;
    }

    window.count += 1;
    window.count > REQUESTS_PER_WINDOW
}

fn dungeon_entry_info(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonEntryInfoReq,
) -> DungeonEntryInfoRsp {
    let now = world.resource::<WallClock>().now();
    let mut player = world.entity_mut(ctx.player);
    let mut window = player.entry::<RequestWindow>().or_default().into_mut();
    if too_frequent(&mut window, now) {
        return refused(&req, Retcode::FREQUENT);
    }

    // Official then lists `scene_point_id_list`, which 7.2 cannot send.
    if req.point_id == 0 {
        return DungeonEntryInfoRsp::default();
    }

    match point_info(world, SceneId(req.scene_id), PointId(req.point_id)) {
        Ok(point) => DungeonEntryInfoRsp {
            point_id: req.point_id,
            dungeon_entry_list: point.entries,
            recommend_dungeon_id: point.recommend.map_or(0, |dungeon| dungeon.0),
            ..DungeonEntryInfoRsp::default()
        },
        Err(retcode) => {
            debug!(
                "{} gets no dungeon entry info at scene {} point {}: {retcode:?}",
                ctx.uid, req.scene_id, req.point_id
            );
            refused(&req, retcode)
        }
    }
}

fn refused(req: &DungeonEntryInfoReq, retcode: Retcode) -> DungeonEntryInfoRsp {
    DungeonEntryInfoRsp {
        point_id: req.point_id,
        retcode: retcode.0,
        ..DungeonEntryInfoRsp::default()
    }
}

struct PointInfo {
    entries: Vec<DungeonEntryInfo>,
    recommend: Option<DungeonId>,
}

/// Filled from the world owner's records and level, as official reads the scene's owner.
fn point_info(world: &World, scene_id: SceneId, point_id: PointId) -> Result<PointInfo, Retcode> {
    let state = world.resource::<WorldState>();
    let scene_id = match scene_id {
        SceneId(0) => state.main_scene.ok_or(Retcode::FAIL)?,
        scene_id => scene_id,
    };
    scene_entity(world, scene_id).ok_or(Retcode::FAIL)?;
    let owner = world
        .resource::<PlayerIndex>()
        .get(state.owner)
        .ok_or(Retcode::FAIL)?;

    let data = &world.resource::<GameData>().0;
    let dungeons = dungeons_at(data, scene_id, point_id).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let level = world.get::<PlayerLevel>(owner).map_or(0, |level| level.0);
    let rules = WeeklyBossRules::from_pack(data);

    Ok(PointInfo {
        entries: dungeon_records::entry_info(world, owner, &rules, &dungeons),
        recommend: recommend(data, &dungeons, level),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: UnixMillis = UnixMillis(1_795_003_200_000);

    fn at(offset_ms: u64) -> UnixMillis {
        UnixMillis(START.0 + offset_ms)
    }

    #[test]
    fn a_third_request_within_a_second_is_too_frequent() {
        let mut window = RequestWindow::default();

        let verdicts = [0, 400, 999].map(|offset| too_frequent(&mut window, at(offset)));

        assert_eq!(verdicts, [false, false, true]);
    }

    #[test]
    fn a_second_after_the_window_opened_the_count_starts_over() {
        let mut window = RequestWindow::default();
        for offset in [0, 1, 2] {
            too_frequent(&mut window, at(offset));
        }

        let verdicts = [1000, 1500, 1999].map(|offset| too_frequent(&mut window, at(offset)));

        assert_eq!(verdicts, [false, false, true]);
    }
}
