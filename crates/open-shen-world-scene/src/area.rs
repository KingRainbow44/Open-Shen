use std::collections::{BTreeMap, BTreeSet};

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    EnterWorldAreaReq, EnterWorldAreaRsp, GetSceneAreaReq, GetSceneAreaRsp, GetScenePointReq,
    GetScenePointRsp, PlayerWorldSceneInfo, PlayerWorldSceneInfoListNotify, SceneForceLockNotify,
    SceneForceUnlockNotify,
};
use open_shen_resources::{SceneTables, Table, WorldAreaRow, WorldAreaType};
use open_shen_types::{Retcode, SceneId, SceneType, Uid, Vec3};
use tracing::debug;

use crate::config::WorldSceneConfig;
use crate::enter::ScenePresence;
use crate::events::WorldAreaEntered;
use crate::ids::AreaId;
use crate::location::PlayerLocation;
use crate::tags::active_scene_tags;
use crate::world::WorldState;

/// Official `EnterWorldAreaReq.area_type`; any other value is answered without recording.
const AREA_TYPE_LEVEL1: u32 = 1;
const AREA_TYPE_LEVEL2: u32 = 2;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CurrentArea {
    pub scene: SceneId,
    pub level1: AreaId,
    pub level2: AreaId,
}

/// Official `fillPlayerWorldSceneInfoListNotify`: every big-world scene, the main one unlocked.
pub(crate) fn world_scene_info_list(world: &World) -> PlayerWorldSceneInfoListNotify {
    let state = world.resource::<WorldState>();
    let facts = world
        .resource::<PlayerIndex>()
        .get(state.owner)
        .and_then(|owner| world.get::<SceneUnlockFacts>(owner));
    let mut scenes: Vec<SceneId> = world
        .resource::<GameData>()
        .0
        .scene()
        .scenes
        .iter()
        .filter(|row| row.scene_type == SceneType::World)
        .map(|row| row.id)
        .collect();
    scenes.sort();
    let info_list = scenes
        .into_iter()
        .map(|scene_id| {
            let unlocked = state.main_scene == Some(scene_id)
                || facts.is_some_and(|facts| facts.unlocked_scenes.contains(&scene_id));
            PlayerWorldSceneInfo {
                scene_id: scene_id.0,
                is_locked: !unlocked,
                scene_tag_id_list: active_scene_tags(world, scene_id)
                    .into_iter()
                    .map(|tag| tag.0)
                    .collect(),
                ..PlayerWorldSceneInfo::default()
            }
        })
        .collect();
    PlayerWorldSceneInfoListNotify {
        info_list,
        ..PlayerWorldSceneInfoListNotify::default()
    }
}

/// Cached fact on the owner's player entity, written only by the game from the unlock events.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SceneUnlockFacts {
    pub unlocked_scenes: BTreeSet<SceneId>,
    pub forces: BTreeMap<SceneId, BTreeSet<u32>>,
}

/// The owner's forces as of the last resend, so a change sends only what moved; runtime only.
#[derive(Component, Debug, Default)]
pub(crate) struct ShownForces(BTreeMap<SceneId, BTreeSet<u32>>);

/// Official `PlayerSceneComp::enterArea`, minus its city check (no city rows in the pack yet).
pub(crate) fn on_enter_world_area(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EnterWorldAreaReq,
) -> EnterWorldAreaRsp {
    let refuse = |retcode: Retcode| EnterWorldAreaRsp {
        retcode: retcode.0,
        ..EnterWorldAreaRsp::default()
    };
    let Some(presence) = world.get::<ScenePresence>(ctx.player).copied() else {
        return refuse(Retcode::FAIL);
    };
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.scene().world_areas;
    let unknown = || {
        debug!(
            "{} entered unknown area {} of type {}",
            ctx.uid, req.area_id, req.area_type
        );
        refuse(Retcode::FAIL)
    };
    let Ok(levels) = area_levels(rows, req.area_type, req.area_id) else {
        return unknown();
    };
    let Some((level1, level2)) = levels else {
        return echo(&req);
    };
    // Official clears the area before the level 1 lookup, so a failed lookup leaves none.
    world.entity_mut(ctx.player).remove::<CurrentArea>();
    let Some(row) = find_area(rows, WorldAreaType::Level1, level1) else {
        return unknown();
    };
    let area = CurrentArea {
        scene: row.scene_id,
        level1: AreaId(level1),
        level2: AreaId(level2),
    };
    if world.resource::<WorldSceneConfig>().area_polygon_check {
        let pos = world
            .get::<PlayerLocation>(ctx.player)
            .map(|location| location.pos);
        if !stands_in(data.scene(), presence.scene_id, &area, pos) {
            debug!(
                "{} entered area {} of scene {} from outside it",
                ctx.uid, level1, area.scene
            );
            return refuse(Retcode::AREA_NOT_IN_SCENE);
        }
    }
    world.entity_mut(ctx.player).insert(area);
    let entered = WorldAreaEntered {
        uid: ctx.uid,
        scene_id: area.scene,
        area_type: req.area_type,
        area_id: AreaId(req.area_id),
    };
    emit(world, entered);
    echo(&req)
}

/// The player's scene, then the polygon; a missing one fails, as in `checkPointInLevel1Area`.
fn stands_in(tables: &SceneTables, scene: SceneId, area: &CurrentArea, pos: Option<Vec3>) -> bool {
    let polygon = tables
        .world_area_shapes
        .get(&area.scene)
        .and_then(|shapes| shapes.level1.get(&area.level1.0));
    area.scene == scene
        && polygon
            .zip(pos)
            .is_some_and(|(polygon, pos)| polygon.contains(pos))
}

fn echo(req: &EnterWorldAreaReq) -> EnterWorldAreaRsp {
    EnterWorldAreaRsp {
        retcode: Retcode::SUCC.0,
        area_type: req.area_type,
        area_id: req.area_id,
        ..EnterWorldAreaRsp::default()
    }
}

/// `None` for an area type official ignores, `Err` for a level 2 id with no row.
fn area_levels(
    rows: &Table<WorldAreaRow>,
    area_type: u32,
    area_id: u32,
) -> Result<Option<(u32, u32)>, ()> {
    match area_type {
        AREA_TYPE_LEVEL1 => Ok(Some((area_id, 0))),
        AREA_TYPE_LEVEL2 => {
            let row = find_area(rows, WorldAreaType::Level2, area_id).ok_or(())?;
            Ok(Some((row.area_id1, area_id)))
        }
        _ => Ok(None),
    }
}

/// Level 1 rows are keyed by `areaID1`, level 2 rows by `areaID2` (official config maps).
fn find_area(
    rows: &Table<WorldAreaRow>,
    area_type: WorldAreaType,
    area_id: u32,
) -> Option<&WorldAreaRow> {
    rows.iter().find(|row| {
        let key = match area_type {
            WorldAreaType::Level1 => row.area_id1,
            _ => row.area_id2,
        };
        row.area_type == area_type && key == area_id
    })
}

/// Lists nothing until the player's scene progress records exist (057).
pub(crate) fn on_get_scene_point(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetScenePointReq,
) -> GetScenePointRsp {
    if !in_this_world(world, ctx.uid, Uid(req.belong_uid)) {
        return GetScenePointRsp {
            retcode: Retcode::FAIL.0,
            ..GetScenePointRsp::default()
        };
    }
    GetScenePointRsp {
        scene_id: req.scene_id,
        ..GetScenePointRsp::default()
    }
}

/// Lists nothing until the player's scene progress records exist (057).
pub(crate) fn on_get_scene_area(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetSceneAreaReq,
) -> GetSceneAreaRsp {
    // Official reads 0 as the sender here, but not in `GetScenePointReq`.
    let belong = match req.belong_uid {
        0 => ctx.uid,
        uid => Uid(uid),
    };
    if !in_this_world(world, ctx.uid, belong) {
        return GetSceneAreaRsp {
            retcode: Retcode::FAIL.0,
            ..GetSceneAreaRsp::default()
        };
    }
    GetSceneAreaRsp {
        scene_id: req.scene_id,
        ..GetSceneAreaRsp::default()
    }
}

/// Official accepts any online player; a world task only knows its own.
fn in_this_world(world: &World, sender: Uid, belong: Uid) -> bool {
    belong == sender || world.resource::<PlayerIndex>().get(belong).is_some()
}

/// React: the owner's unlock facts changed while in a scene; before that the burst sends them.
pub(crate) fn resend_unlock_facts(
    world: &mut World,
    facts: &mut QueryState<FactsQuery, FactsFilter>,
) {
    let owner = world.resource::<WorldState>().owner;
    let Some((player, forces)) = facts
        .iter(world)
        .find(|(_, uid, _)| uid.0 == owner)
        .map(|(player, _, facts)| (player, facts.forces.clone()))
    else {
        return;
    };
    let shown = world
        .entity_mut(player)
        .take::<ShownForces>()
        .unwrap_or_default();
    world.entity_mut(player).insert(ShownForces(forces.clone()));
    if world.get::<ScenePresence>(player).is_none() {
        return;
    }
    if world.resource::<WorldOwner>().kind == WorldKind::Big {
        let list = world_scene_info_list(world);
        send(world, Recipient::World { except: None }, list);
    }
    // Official quest locks and unlocks notify the owner per scene, whichever scene it is in.
    let me = Recipient::Player(owner);
    let none = BTreeSet::new();
    let scenes: BTreeSet<SceneId> = forces.keys().chain(shown.0.keys()).copied().collect();
    for scene_id in scenes {
        let now = forces.get(&scene_id).unwrap_or(&none);
        let before = shown.0.get(&scene_id).unwrap_or(&none);
        let added: Vec<u32> = now.difference(before).copied().collect();
        if !added.is_empty() {
            let notify = SceneForceUnlockNotify {
                force_id_list: added,
                is_add: true,
                ..SceneForceUnlockNotify::default()
            };
            send(world, me.clone(), notify);
        }
        let removed: Vec<u32> = before.difference(now).copied().collect();
        if !removed.is_empty() {
            let notify = SceneForceLockNotify {
                force_id_list: removed,
                ..SceneForceLockNotify::default()
            };
            send(world, me.clone(), notify);
        }
    }
}

type FactsQuery = (Entity, &'static PlayerUid, &'static SceneUnlockFacts);
type FactsFilter = Changed<SceneUnlockFacts>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn enter(harness: &mut testing::Harness, area_type: u32, area_id: u32) -> EnterWorldAreaRsp {
        let ctx = harness.ctx(harness.owner);
        let req = EnterWorldAreaReq {
            area_type,
            area_id,
            ..EnterWorldAreaReq::default()
        };
        on_enter_world_area(&mut harness.world, &ctx, req)
    }

    #[test]
    fn a_level_two_area_records_its_level_one_parent() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();

        let rsp = enter(&mut harness, AREA_TYPE_LEVEL2, testing::SUB_AREA);

        assert_eq!(
            (rsp.retcode, rsp.area_type, rsp.area_id),
            (0, AREA_TYPE_LEVEL2, testing::SUB_AREA)
        );
        let area = CurrentArea {
            scene: SceneId(3),
            level1: AreaId(testing::AREA),
            level2: AreaId(testing::SUB_AREA),
        };
        assert_eq!(harness.world.get::<CurrentArea>(owner), Some(&area));
        harness.settle();
        assert_eq!(
            harness.events::<WorldAreaEntered>(),
            [WorldAreaEntered {
                uid: harness.owner,
                scene_id: SceneId(3),
                area_type: AREA_TYPE_LEVEL2,
                area_id: AreaId(testing::SUB_AREA),
            }]
        );

        enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA);
        let area = CurrentArea {
            level2: AreaId(0),
            ..area
        };
        assert_eq!(harness.world.get::<CurrentArea>(owner), Some(&area));
    }

    #[test]
    fn unknown_areas_fail_and_other_area_types_are_echoed() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();

        for (area_type, area_id) in [
            (AREA_TYPE_LEVEL1, testing::SUB_AREA),
            (AREA_TYPE_LEVEL2, testing::AREA),
        ] {
            let rsp = enter(&mut harness, area_type, area_id);
            assert_eq!((rsp.retcode, rsp.area_id), (Retcode::FAIL.0, 0));
        }
        let rsp = enter(&mut harness, 3, 77);
        assert_eq!((rsp.retcode, rsp.area_type, rsp.area_id), (0, 3, 77));
        assert!(harness.world.get::<CurrentArea>(owner).is_none());
        harness.settle();
        assert!(harness.events::<WorldAreaEntered>().is_empty());
    }

    #[test]
    fn an_unknown_level_one_area_clears_the_current_area() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA);

        let rsp = enter(&mut harness, AREA_TYPE_LEVEL2, testing::AREA);
        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert!(harness.world.get::<CurrentArea>(owner).is_some());

        let rsp = enter(&mut harness, AREA_TYPE_LEVEL1, testing::SUB_AREA);
        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert!(harness.world.get::<CurrentArea>(owner).is_none());
    }

    #[test]
    fn an_area_of_another_scene_is_refused_only_with_the_check_on() {
        let mut harness = testing::harness();
        harness.entered_owner();

        let rsp = enter(&mut harness, AREA_TYPE_LEVEL1, testing::LOCKED_WORLD_AREA);
        assert_eq!(rsp.retcode, 0);

        harness
            .world
            .resource_mut::<WorldSceneConfig>()
            .area_polygon_check = true;
        let rsp = enter(&mut harness, AREA_TYPE_LEVEL1, testing::LOCKED_WORLD_AREA);
        assert_eq!(rsp.retcode, Retcode::AREA_NOT_IN_SCENE.0);
        assert_eq!(
            enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA).retcode,
            0
        );
    }

    #[test]
    fn an_avatar_outside_the_area_polygon_is_refused_only_with_the_check_on() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.world.get_mut::<PlayerLocation>(owner).unwrap().pos = Vec3::new(50.0, 2.0, 3.0);

        assert_eq!(
            enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA).retcode,
            0
        );

        harness
            .world
            .resource_mut::<WorldSceneConfig>()
            .area_polygon_check = true;
        let rsp = enter(&mut harness, AREA_TYPE_LEVEL2, testing::SUB_AREA);
        assert_eq!(rsp.retcode, Retcode::AREA_NOT_IN_SCENE.0);
        assert!(harness.world.get::<CurrentArea>(owner).is_none());

        harness.world.get_mut::<PlayerLocation>(owner).unwrap().pos = Vec3::new(9.0, 500.0, -9.0);
        assert_eq!(
            enter(&mut harness, AREA_TYPE_LEVEL2, testing::SUB_AREA).retcode,
            0
        );
    }

    #[test]
    fn an_area_without_a_polygon_is_refused_with_the_check_on() {
        let mut harness = testing::harness();
        harness.entered_owner();

        assert_eq!(
            enter(&mut harness, AREA_TYPE_LEVEL1, testing::UNSHAPED_AREA).retcode,
            0
        );

        harness
            .world
            .resource_mut::<WorldSceneConfig>()
            .area_polygon_check = true;
        let rsp = enter(&mut harness, AREA_TYPE_LEVEL1, testing::UNSHAPED_AREA);
        assert_eq!(rsp.retcode, Retcode::AREA_NOT_IN_SCENE.0);
    }

    #[test]
    fn an_area_outside_a_scene_fails() {
        let mut harness = testing::harness();
        let rsp = enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA);
        assert_eq!(rsp.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn scene_info_list_reads_is_locked_from_the_unlock_facts() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let list = |world: &World| -> Vec<(u32, bool, Vec<u32>)> {
            world_scene_info_list(world)
                .info_list
                .into_iter()
                .map(|info| (info.scene_id, info.is_locked, info.scene_tag_id_list))
                .collect()
        };
        let locked_world_tags = vec![testing::LOCKED_WORLD_TAG.0];
        assert_eq!(
            list(&harness.world),
            [
                (3, false, vec![101, 102]),
                (5, true, locked_world_tags.clone())
            ]
        );

        let mut facts = SceneUnlockFacts::default();
        facts.unlocked_scenes.insert(testing::LOCKED_WORLD);
        harness.world.entity_mut(owner).insert(facts);

        assert_eq!(
            list(&harness.world),
            [(3, false, vec![101, 102]), (5, false, locked_world_tags)]
        );
    }

    #[test]
    fn an_unlock_fact_change_resends_the_scene_list_and_the_force_changes() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let mut facts = SceneUnlockFacts::default();
        facts.forces.insert(SceneId(3), [4, 5].into());
        harness.world.entity_mut(owner).insert(facts);
        harness.settle();
        harness.clear_sent();

        let mut facts = harness.world.get_mut::<SceneUnlockFacts>(owner).unwrap();
        facts.unlocked_scenes.insert(testing::LOCKED_WORLD);
        facts.forces.insert(SceneId(3), [5, 6].into());
        facts.forces.insert(testing::LOCKED_WORLD, [7].into());
        harness.settle();

        let lists = harness.sent::<PlayerWorldSceneInfoListNotify>();
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].0, Recipient::World { except: None });
        assert!(lists[0].1.info_list.iter().all(|info| !info.is_locked));
        let unlocks: Vec<(Recipient, Vec<u32>, bool)> = harness
            .sent::<SceneForceUnlockNotify>()
            .into_iter()
            .map(|(to, notify)| (to, notify.force_id_list, notify.is_add))
            .collect();
        let me = Recipient::Player(harness.owner);
        assert_eq!(
            unlocks,
            [(me.clone(), vec![6], true), (me.clone(), vec![7], true)]
        );
        let locks: Vec<(Recipient, Vec<u32>)> = harness
            .sent::<SceneForceLockNotify>()
            .into_iter()
            .map(|(to, notify)| (to, notify.force_id_list))
            .collect();
        assert_eq!(locks, [(me, vec![4])]);
    }

    #[test]
    fn unlock_facts_before_the_scene_entry_send_nothing() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        let mut facts = SceneUnlockFacts::default();
        facts.forces.insert(SceneId(3), [4].into());
        harness.world.entity_mut(owner).insert(facts);
        harness.settle();

        assert!(harness.sent::<PlayerWorldSceneInfoListNotify>().is_empty());
        assert!(harness.sent::<SceneForceUnlockNotify>().is_empty());
    }

    #[test]
    fn scene_point_and_area_answers_echo_the_scene_and_list_nothing() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let ctx = harness.ctx(harness.owner);

        let req = GetScenePointReq {
            scene_id: 3,
            belong_uid: harness.owner.0,
            is_relogin: true,
            ..GetScenePointReq::default()
        };
        let points = on_get_scene_point(&mut harness.world, &ctx, req);
        assert_eq!(
            points,
            GetScenePointRsp {
                scene_id: 3,
                ..GetScenePointRsp::default()
            }
        );
        let req = GetSceneAreaReq {
            scene_id: 3,
            belong_uid: 0,
            ..GetSceneAreaReq::default()
        };
        let areas = on_get_scene_area(&mut harness.world, &ctx, req);
        assert_eq!(
            areas,
            GetSceneAreaRsp {
                scene_id: 3,
                ..GetSceneAreaRsp::default()
            }
        );
    }

    #[test]
    fn a_belong_uid_outside_the_world_fails() {
        let mut harness = testing::harness();
        harness.entered_owner();
        harness.add_player(Uid(20));
        let ctx = harness.ctx(harness.owner);
        let point = |world: &mut World, belong_uid| {
            let req = GetScenePointReq {
                scene_id: 3,
                belong_uid,
                ..GetScenePointReq::default()
            };
            on_get_scene_point(world, &ctx, req).retcode
        };
        assert_eq!(point(&mut harness.world, 20), 0);
        assert_eq!(point(&mut harness.world, 30), Retcode::FAIL.0);
        assert_eq!(point(&mut harness.world, 0), Retcode::FAIL.0);
        let req = GetSceneAreaReq {
            scene_id: 3,
            belong_uid: 30,
            ..GetSceneAreaReq::default()
        };
        let rsp = on_get_scene_area(&mut harness.world, &ctx, req);
        assert_eq!((rsp.retcode, rsp.scene_id), (Retcode::FAIL.0, 0));
    }
}
