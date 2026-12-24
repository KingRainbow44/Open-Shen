//! Custom map pins.

pub(super) mod tips;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AllMarkPointNotify, DeleteMapMarkListReq, MapMarkFromType, MapMarkPoint, MapMarkPointType,
    MarkMapReq, MarkMapRsp, Retcode, Vector, mark_map_req::Operation,
};
use open_shen_types::{SceneId, Vec3};

use crate::basic::profile::{CharError, check_chars};

/// The limit: 350 is the most the client takes.
pub const MAX_MAP_MARKS: usize = 350;
const NAME_MAX_LENGTH: &str = "CONST_VALUE_MAP_MARK_MAX_LENGTH";
/// `CONST_VALUE_MAP_MARK_MAX_LENGTH` in 7.2.
const DEFAULT_NAME_MAX_CHARS: usize = 100;

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct MapMarks(pub(crate) Vec<MapMark>);

/// Two marks are one only when every field matches.
#[derive(Clone, Debug, Default)]
pub struct MapMark {
    pub scene_id: SceneId,
    pub name: String,
    pub pos: Vec3,
    pub point_type: i32,
    pub monster_id: u32,
    pub from_type: i32,
    pub quest_id: u32,
    pub map_layer_id: u32,
}

/// Positions compare by bits, so a NaN pin still matches.
impl PartialEq for MapMark {
    fn eq(&self, other: &Self) -> bool {
        let bits = |pos: Vec3| [pos.x.to_bits(), pos.y.to_bits(), pos.z.to_bits()];
        self.scene_id == other.scene_id
            && self.name == other.name
            && bits(self.pos) == bits(other.pos)
            && self.point_type == other.point_type
            && self.monster_id == other.monster_id
            && self.from_type == other.from_type
            && self.quest_id == other.quest_id
            && self.map_layer_id == other.map_layer_id
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MarkOp {
    Add(MapMark),
    /// `old` is `None` when the request carries none.
    Modify {
        old: Option<MapMark>,
        new: MapMark,
    },
    Delete(MapMark),
    Get,
}

/// Applies a mark op without the word filter, answers every mark on success.
pub fn mark_map(world: &mut World, player: Entity, op: MarkOp) -> Result<Vec<MapMark>, Retcode> {
    if let MarkOp::Add(mark) | MarkOp::Modify { new: mark, .. } = &op {
        check_name(world, &mark.name)?;
    }

    if let MarkOp::Add(mark) | MarkOp::Modify { new: mark, .. } | MarkOp::Delete(mark) = &op
        && deletes_marks(world, mark.scene_id)
    {
        return Err(Retcode::MARK_INVALID_SCENE_ID);
    }

    let mut marks = world.get::<MapMarks>(player).cloned().unwrap_or_default();
    match op {
        MarkOp::Add(mark) => {
            check_scene(world, mark.scene_id)?;
            if marks.0.len() >= MAX_MAP_MARKS {
                return Err(Retcode::MARK_OVERFLOW);
            }

            if marks.0.contains(&mark) {
                return Err(Retcode::MARK_ALREADY_EXISTS);
            }

            marks.0.push(mark);
        }
        MarkOp::Modify { old, new } => {
            let old = old.ok_or(Retcode::MARK_NOT_EXISTS)?;
            check_scene(world, new.scene_id)?;
            // The old mark is looked up in the new mark's scene only.
            let at = marks
                .0
                .iter()
                .position(|mark| *mark == old && mark.scene_id == new.scene_id)
                .ok_or(Retcode::MARK_NOT_EXISTS)?;
            marks.0.remove(at);
            if !marks.0.contains(&new) {
                marks.0.push(new);
            }
        }
        MarkOp::Delete(mark) => {
            check_scene(world, mark.scene_id)?;
            let at = marks
                .0
                .iter()
                .position(|kept| *kept == mark)
                .ok_or(Retcode::MARK_NOT_EXISTS)?;
            marks.0.remove(at);
        }
        MarkOp::Get => return Ok(marks.0),
    }

    let all = marks.0.clone();
    world.entity_mut(player).insert(marks);

    Ok(all)
}

/// Deletes each held mark of `picked` and answers what is left.
fn delete_marks(world: &mut World, player: Entity, picked: &[MapMark]) -> Vec<MapMark> {
    let mut marks = world.get::<MapMarks>(player).cloned().unwrap_or_default();
    let held = marks.0.len();
    marks.0.retain(|mark| !picked.contains(mark));
    if marks.0.len() != held {
        world.entity_mut(player).insert(marks.clone());
    }

    marks.0
}

/// The map's multi-delete, answered as a mark op since it has no reply of its own.
pub(super) fn on_delete_mark_list(world: &mut World, ctx: &HandlerCtx, req: DeleteMapMarkListReq) {
    let picked: Vec<MapMark> = req.mark_list.into_iter().map(from_point).collect();
    let marks = delete_marks(world, ctx.player, &picked);
    let rsp = MarkMapRsp {
        mark_list: marks.into_iter().map(to_point).collect(),
        ..MarkMapRsp::default()
    };

    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

/// Drops the saved marks of scenes that delete their marks, at login.
pub(crate) fn clear_deleting_scenes(world: &mut World, player: Entity) {
    let Some(marks) = world.get::<MapMarks>(player) else {
        return;
    };

    let kept: Vec<MapMark> = marks
        .0
        .iter()
        .filter(|mark| !deletes_marks(world, mark.scene_id))
        .cloned()
        .collect();

    // Left alone when nothing goes, so a login does not dirty the save.
    if kept.len() != marks.0.len() {
        world.entity_mut(player).insert(MapMarks(kept));
    }
}

/// Sent on every scene entry.
pub fn notify_all_marks(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let notify = AllMarkPointNotify {
        mark_list: all_points(world, player),
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

pub(super) fn on_mark_map(world: &mut World, ctx: &HandlerCtx, req: MarkMapReq) -> MarkMapRsp {
    let mark = || from_point(req.mark.clone().unwrap_or_default());
    let op = match req.op {
        Operation::ADD => MarkOp::Add(mark()),
        Operation::MOD => MarkOp::Modify { old: req.old.clone().map(from_point), new: mark() },
        Operation::DEL => MarkOp::Delete(mark()),
        Operation::GET => MarkOp::Get,
        _ => {
            return MarkMapRsp {
                retcode: Retcode::MARK_UNKNOWN_TYPE.0,
                ..MarkMapRsp::default()
            };
        }
    };

    match mark_map(world, ctx.player, op) {
        Ok(marks) => MarkMapRsp {
            mark_list: marks.into_iter().map(to_point).collect(),
            ..MarkMapRsp::default()
        },
        Err(retcode) => MarkMapRsp { retcode: retcode.0, ..MarkMapRsp::default() },
    }
}

/// Checks a named mark, an empty name passes.
fn check_name(world: &World, name: &str) -> Result<(), Retcode> {
    if name.is_empty() {
        return Ok(());
    }

    let data = &world.resource::<GameData>().0;
    let max_chars = data
        .item()
        .const_values
        .u32(NAME_MAX_LENGTH)
        .map_or(DEFAULT_NAME_MAX_CHARS, |chars| chars as usize);

    match check_chars(name, max_chars) {
        Err(CharError::Bad) => Err(Retcode::MARK_NAME_ILLEGAL),
        Err(CharError::TooMany) => Err(Retcode::MARK_NAME_TOO_LONG),
        Ok(()) => Ok(()),
    }
}

/// Only scenes whose row allows marks hold any.
fn check_scene(world: &World, scene: SceneId) -> Result<(), Retcode> {
    let data = &world.resource::<GameData>().0;
    let allowed = data
        .scene()
        .scenes
        .get(scene)
        .is_some_and(|row| row.is_allow_map_mark_point);
    if !allowed {
        return Err(Retcode::MARK_INVALID_SCENE_ID);
    }

    Ok(())
}

/// An unknown scene deletes nothing.
fn deletes_marks(world: &World, scene: SceneId) -> bool {
    let data = &world.resource::<GameData>().0;
    data.scene()
        .scenes
        .get(scene)
        .is_some_and(|row| row.is_delete_map_mark_point)
}

fn all_points(world: &World, player: Entity) -> Vec<MapMarkPoint> {
    world
        .get::<MapMarks>(player)
        .map(|marks| marks.0.iter().cloned().map(to_point).collect())
        .unwrap_or_default()
}

fn from_point(point: MapMarkPoint) -> MapMark {
    let pos = point.pos.unwrap_or_default();
    MapMark {
        scene_id: SceneId(point.scene_id),
        name: point.name,
        pos: Vec3::new(pos.x, pos.y, pos.z),
        point_type: point.point_type.0,
        monster_id: point.monster_id,
        from_type: point.from_type.0,
        quest_id: point.quest_id,
        map_layer_id: point.map_layer_id,
    }
}

fn to_point(mark: MapMark) -> MapMarkPoint {
    MapMarkPoint {
        scene_id: mark.scene_id.0,
        name: mark.name,
        pos: Some(Vector {
            x: mark.pos.x,
            y: mark.pos.y,
            z: mark.pos.z,
            ..Vector::default()
        }),
        point_type: MapMarkPointType(mark.point_type),
        monster_id: mark.monster_id,
        from_type: MapMarkFromType(mark.from_type),
        quest_id: mark.quest_id,
        map_layer_id: mark.map_layer_id,
        ..MapMarkPoint::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::testing::Harness;
    use crate::scene_progress::tests::{DUNGEON, MARKS_DELETED, TEYVAT};

    fn mark(name: &str, x: f32) -> MapMark {
        MapMark {
            scene_id: TEYVAT,
            name: name.to_owned(),
            pos: Vec3::new(x, 0.0, 1.0),
            point_type: 1,
            ..MapMark::default()
        }
    }

    #[test]
    fn a_mark_name_over_one_hundred_chars_is_refused() {
        let mut harness = Harness::spawned();
        let (world, player) = (&mut harness.world, harness.player);

        let long = mark(&"a".repeat(101), 0.0);
        let too_long = mark_map(world, player, MarkOp::Add(long));
        let bad = mark_map(world, player, MarkOp::Add(mark("a\u{1}", 0.0)));
        let unnamed = mark_map(world, player, MarkOp::Add(mark("", 0.0)));
        let full = mark_map(world, player, MarkOp::Add(mark(&"a".repeat(100), 1.0)));

        assert_eq!(too_long, Err(Retcode::MARK_NAME_TOO_LONG));
        assert_eq!(bad, Err(Retcode::MARK_NAME_ILLEGAL));
        assert_eq!(unnamed.map(|marks| marks.len()), Ok(1));
        assert_eq!(full.map(|marks| marks.len()), Ok(2));
    }

    #[test]
    fn the_three_hundred_fifty_first_mark_is_refused() {
        let mut harness = Harness::spawned();
        let (world, player) = (&mut harness.world, harness.player);
        for index in 0..MAX_MAP_MARKS {
            mark_map(world, player, MarkOp::Add(mark("pin", index as f32))).unwrap();
        }

        let over = mark_map(world, player, MarkOp::Add(mark("pin", -1.0)));

        assert_eq!(over, Err(Retcode::MARK_OVERFLOW));
        assert_eq!(
            world.get::<MapMarks>(player).unwrap().0.len(),
            MAX_MAP_MARKS
        );
    }

    #[test]
    fn modify_and_delete_match_the_whole_mark() {
        let mut harness = Harness::spawned();
        let (world, player) = (&mut harness.world, harness.player);
        mark_map(world, player, MarkOp::Add(mark("home", 0.0))).unwrap();

        let repeat = mark_map(world, player, MarkOp::Add(mark("home", 0.0)));
        let renamed = MarkOp::Modify {
            old: Some(mark("home", 0.0)),
            new: mark("base", 0.0),
        };

        let modified = mark_map(world, player, renamed);
        let stale = MarkOp::Modify {
            old: Some(mark("home", 0.0)),
            new: mark("camp", 0.0),
        };

        let missing_old = MarkOp::Modify { old: None, new: mark("camp", 0.0) };
        let stale = mark_map(world, player, stale);
        let missing_old = mark_map(world, player, missing_old);
        let moved = mark_map(world, player, MarkOp::Delete(mark("base", 2.0)));
        let deleted = mark_map(world, player, MarkOp::Delete(mark("base", 0.0)));

        assert_eq!(repeat, Err(Retcode::MARK_ALREADY_EXISTS));
        assert_eq!(modified, Ok(vec![mark("base", 0.0)]));
        assert_eq!(stale, Err(Retcode::MARK_NOT_EXISTS));
        assert_eq!(missing_old, Err(Retcode::MARK_NOT_EXISTS));
        assert_eq!(moved, Err(Retcode::MARK_NOT_EXISTS));
        assert_eq!(deleted, Ok(Vec::new()));
    }

    #[test]
    fn a_multi_delete_drops_the_held_marks_and_answers_the_rest() {
        let mut harness = Harness::spawned();
        let ctx = harness.ctx();
        for (name, x) in [("a", 0.0), ("b", 1.0), ("c", 2.0)] {
            mark_map(&mut harness.world, ctx.player, MarkOp::Add(mark(name, x))).unwrap();
        }

        harness.sent();
        let picked = [mark("a", 0.0), mark("c", 2.0), mark("gone", 9.0)];
        let req = DeleteMapMarkListReq {
            mark_list: picked.map(to_point).into(),
            ..DeleteMapMarkListReq::default()
        };
        on_delete_mark_list(&mut harness.world, &ctx, req);

        let marks = harness.world.get::<MapMarks>(ctx.player).unwrap();
        assert_eq!(marks.0, [mark("b", 1.0)]);
        let answer = MarkMapRsp {
            mark_list: vec![to_point(mark("b", 1.0))],
            ..MarkMapRsp::default()
        };
        assert_eq!(harness.sent(), [answer.into()]);
    }

    #[test]
    fn a_mark_at_a_nan_position_can_be_matched_and_deleted() {
        let mut harness = Harness::spawned();
        let (world, player) = (&mut harness.world, harness.player);
        mark_map(world, player, MarkOp::Add(mark("nan", f32::NAN))).unwrap();

        let repeat = mark_map(world, player, MarkOp::Add(mark("nan", f32::NAN)));
        let deleted = mark_map(world, player, MarkOp::Delete(mark("nan", f32::NAN)));

        assert_eq!(repeat, Err(Retcode::MARK_ALREADY_EXISTS));
        assert_eq!(deleted, Ok(Vec::new()));
    }

    #[test]
    fn a_scene_without_marks_is_refused() {
        let mut harness = Harness::spawned();
        let (world, player) = (&mut harness.world, harness.player);
        let in_dungeon = MapMark { scene_id: DUNGEON, ..mark("boss", 0.0) };

        let refused = mark_map(world, player, MarkOp::Add(in_dungeon));
        let get = mark_map(world, player, MarkOp::Get);

        assert_eq!(refused, Err(Retcode::MARK_INVALID_SCENE_ID));
        assert_eq!(get, Ok(Vec::new()));
    }

    #[test]
    fn a_scene_whose_row_deletes_marks_refuses_every_op_on_them() {
        let mut harness = Harness::spawned();
        let (world, player) = (&mut harness.world, harness.player);
        let deleted = MapMark { scene_id: MARKS_DELETED, ..mark("camp", 0.0) };

        let added = mark_map(world, player, MarkOp::Add(deleted.clone()));
        let moved = MarkOp::Modify { old: Some(mark("camp", 0.0)), new: deleted.clone() };
        let moved = mark_map(world, player, moved);
        let removed = mark_map(world, player, MarkOp::Delete(deleted));
        let kept = mark_map(world, player, MarkOp::Add(mark("camp", 0.0)));

        assert_eq!(added, Err(Retcode::MARK_INVALID_SCENE_ID));
        assert_eq!(moved, Err(Retcode::MARK_INVALID_SCENE_ID));
        assert_eq!(removed, Err(Retcode::MARK_INVALID_SCENE_ID));
        assert_eq!(kept.map(|marks| marks.len()), Ok(1));
    }

    #[test]
    fn login_clears_the_marks_saved_on_a_scene_that_deletes_them() {
        let mut harness = Harness::spawned();
        let saved = vec![
            mark("home", 0.0),
            MapMark { scene_id: MARKS_DELETED, ..mark("camp", 0.0) },
        ];
        harness
            .world
            .entity_mut(harness.player)
            .insert(MapMarks(saved));

        harness.login();

        let marks = harness.world.get::<MapMarks>(harness.player).unwrap();
        assert_eq!(marks.0, [mark("home", 0.0)]);
    }

    #[test]
    fn the_request_answers_every_mark_and_refuses_an_unknown_op() {
        let mut harness = Harness::spawned();
        let ctx = harness.ctx();
        let pin = MapMarkPoint {
            scene_id: TEYVAT.0,
            name: "pin".to_owned(),
            pos: Some(Vector { x: 1.0, y: 2.0, z: 3.0, ..Vector::default() }),
            point_type: MapMarkPointType(2),
            from_type: MapMarkFromType(1),
            ..MapMarkPoint::default()
        };

        let add = MarkMapReq {
            mark: Some(pin.clone()),
            op: Operation::ADD,
            ..MarkMapReq::default()
        };

        let unknown = MarkMapReq { op: Operation(7), ..MarkMapReq::default() };

        let added = on_mark_map(&mut harness.world, &ctx, add);
        let refused = on_mark_map(&mut harness.world, &ctx, unknown);

        assert_eq!(added.retcode, 0);
        assert_eq!(added.mark_list, [pin]);
        assert_eq!(refused.retcode, Retcode::MARK_UNKNOWN_TYPE.0);
        assert!(refused.mark_list.is_empty());
    }

    #[test]
    fn a_mark_keeps_its_map_layer_through_add_modify_and_the_notify() {
        let mut harness = Harness::spawned();
        let ctx = harness.ctx();
        let pin = MapMarkPoint {
            scene_id: TEYVAT.0,
            name: "chasm".to_owned(),
            pos: Some(Vector::default()),
            map_layer_id: 3701,
            ..MapMarkPoint::default()
        };

        let renamed = MapMarkPoint { name: "mine".to_owned(), ..pin.clone() };
        let add = MarkMapReq {
            mark: Some(pin.clone()),
            op: Operation::ADD,
            ..MarkMapReq::default()
        };

        let modify = MarkMapReq {
            mark: Some(renamed.clone()),
            old: Some(pin.clone()),
            op: Operation::MOD,
            ..MarkMapReq::default()
        };

        let added = on_mark_map(&mut harness.world, &ctx, add);
        let modified = on_mark_map(&mut harness.world, &ctx, modify);
        notify_all_marks(&mut harness.world, harness.player);

        let notified: Vec<AllMarkPointNotify> = harness
            .sent()
            .into_iter()
            .filter_map(|packet| AllMarkPointNotify::try_from(packet).ok())
            .collect();
        assert_eq!(added.mark_list, [pin]);
        assert_eq!(modified.mark_list, std::slice::from_ref(&renamed));
        assert_eq!(notified[0].mark_list, [renamed]);
    }

    #[test]
    fn a_delete_naming_another_map_layer_misses_the_mark() {
        let mut harness = Harness::spawned();
        let ctx = harness.ctx();
        let pin = MapMarkPoint {
            scene_id: TEYVAT.0,
            map_layer_id: 3701,
            ..MapMarkPoint::default()
        };

        let add = MarkMapReq {
            mark: Some(pin.clone()),
            op: Operation::ADD,
            ..MarkMapReq::default()
        };

        let delete = MarkMapReq {
            mark: Some(MapMarkPoint { map_layer_id: 0, ..pin }),
            op: Operation::DEL,
            ..MarkMapReq::default()
        };

        on_mark_map(&mut harness.world, &ctx, add);

        let missed = on_mark_map(&mut harness.world, &ctx, delete);

        assert_eq!(missed.retcode, Retcode::MARK_NOT_EXISTS.0);
    }

    #[test]
    fn all_marks_go_to_the_player_in_one_notify() {
        let mut harness = Harness::spawned();
        let (world, player) = (&mut harness.world, harness.player);
        mark_map(world, player, MarkOp::Add(mark("a", 0.0))).unwrap();
        mark_map(world, player, MarkOp::Add(mark("b", 1.0))).unwrap();

        notify_all_marks(world, player);

        let notifies: Vec<AllMarkPointNotify> = harness
            .sent()
            .into_iter()
            .filter_map(|packet| AllMarkPointNotify::try_from(packet).ok())
            .collect();
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].mark_list.len(), 2);
    }
}
