//! Official `HandballGallery`: the ball's place Lua sets, sent in the gallery info.

use open_shen_ecs::convert::to_vector;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    PlaceInfo, SceneGalleryHandballInfo, SceneGalleryInfo, scene_gallery_info,
};
use open_shen_types::{Retcode, Vec3};

use crate::gallery::kinds::{GalleryKind, GalleryKindDef};
use crate::gallery::{Gallery, mark_info};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::Handball,
    init,
    can_start: None,
    on_start: None,
    on_stop: None,
    on_player_enter: None,
    fill_info: Some(fill_info),
    settle_detail: None,
    update_score: None,
    on_avatar_died: None,
};

/// On the gallery entity; `None` until Lua places the ball.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct HandballBall(pub Option<BallPlace>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallPlace {
    pub pos: Vec3,
    pub rot: Vec3,
}

/// Lua `SetHandballGalleryBallPosAndRot`, for a running handball gallery (a prepare counts).
pub fn set_ball(world: &mut World, gallery: Entity, pos: Vec3, rot: Vec3) -> Result<(), Retcode> {
    let running = world
        .get::<Gallery>(gallery)
        .is_some_and(|held| held.stage.is_running());
    let mut ball = world
        .get_mut::<HandballBall>(gallery)
        .filter(|_| running)
        .ok_or(Retcode::FAIL)?;
    ball.0 = Some(BallPlace { pos, rot });
    mark_info(world, gallery);

    Ok(())
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    world.entity_mut(gallery).insert(HandballBall::default());
    Ok(())
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(HandballBall(Some(place))) = world.get::<HandballBall>(gallery) else {
        return;
    };
    let ball_place_info = PlaceInfo {
        pos: Some(to_vector(place.pos)),
        rot: Some(to_vector(place.rot)),
        ..PlaceInfo::default()
    };
    let handball = SceneGalleryHandballInfo {
        ball_place_info: Some(ball_place_info),
        is_have_ball: true,
        ..SceneGalleryHandballInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::HandballInfo(handball));
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::SceneGalleryInfoNotify;

    use super::*;
    use crate::gallery::{GalleryStage, StopReason, start};
    use crate::testing::*;

    fn started(harness: &mut Harness, id: crate::gallery::GalleryId) -> Entity {
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, id).unwrap();
        harness.settle();
        harness.drain();
        gallery
    }

    #[test]
    fn a_ball_set_on_a_running_handball_gallery_fills_its_info() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, HANDBALL);
        let pos = Vec3::new(-4739.0, 233.5, -3708.5);

        set_ball(&mut harness.world, gallery, pos, Vec3::ZERO).unwrap();
        harness.settle();

        let infos = harness.sent::<SceneGalleryInfoNotify>();
        assert_eq!(infos.len(), 1);
        let info = infos[0].1.gallery_info.clone().unwrap().info;
        let Some(scene_gallery_info::Info::HandballInfo(ball)) = info else {
            panic!("{info:?}");
        };
        assert!(ball.is_have_ball);
        let place = ball.ball_place_info.unwrap();
        let sent = place.pos.unwrap();
        assert_eq!((sent.x, sent.y, sent.z), (pos.x, pos.y, pos.z));
        assert!(place.rot.is_some());
    }

    #[test]
    fn a_handball_gallery_sends_no_ball_before_one_is_set() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();

        start(&mut harness.world, scene, HANDBALL).unwrap();
        harness.settle();

        let infos = harness.sent::<SceneGalleryInfoNotify>();
        assert_eq!(infos[0].1.gallery_info.clone().unwrap().info, None);
    }

    #[test]
    fn a_ball_is_refused_on_another_kind() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, TIMED);

        let refused = set_ball(&mut harness.world, gallery, Vec3::ZERO, Vec3::ZERO);

        assert_eq!(refused, Err(Retcode::FAIL));
    }

    #[test]
    fn a_ball_is_refused_on_a_stopped_handball_gallery() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, HANDBALL);
        let mut held = harness.world.get_mut::<Gallery>(gallery).unwrap();
        held.stage = GalleryStage::Stopped(StopReason::LuaSuccess);

        let refused = set_ball(&mut harness.world, gallery, Vec3::ZERO, Vec3::ZERO);
        harness.settle();

        assert_eq!(refused, Err(Retcode::FAIL));
        let ball = harness.world.get::<HandballBall>(gallery).unwrap();
        assert_eq!(ball.0, None);
        assert!(harness.sent::<SceneGalleryInfoNotify>().is_empty());
    }
}
