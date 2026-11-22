//! `InterruptGalleryReq` and `GetAllSceneGalleryInfoReq`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GetAllSceneGalleryInfoReq, GetAllSceneGalleryInfoRsp, InterruptGalleryReq, InterruptGalleryRsp,
};
use open_shen_types::Retcode;
use open_shen_world_scene::enter::ScenePresence;

use crate::gallery::{Gallery, GalleryId, StopReason, find, running_with, scene_info, stop};

pub(crate) fn on_interrupt(
    world: &mut World,
    ctx: &HandlerCtx,
    req: InterruptGalleryReq,
) -> InterruptGalleryRsp {
    let id = GalleryId(req.gallery_id);
    let retcode = match interrupt(world, ctx.player, id) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };

    InterruptGalleryRsp {
        gallery_id: id.0,
        retcode: retcode.0,
        ..InterruptGalleryRsp::default()
    }
}

/// Official `onInterruptGalleryReq`; the owner check is the home scene's (052).
fn interrupt(world: &mut World, player: Entity, id: GalleryId) -> Result<(), Retcode> {
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::FAIL)?
        .scene;
    let gallery = find(world, scene, id).ok_or(Retcode::GALLERY_NOT_START)?;
    let held = world
        .get::<Gallery>(gallery)
        .ok_or(Retcode::GALLERY_NOT_START)?;
    if !held.stage.is_running() {
        return Err(Retcode::GALLERY_NOT_START);
    }
    if !held.can_interrupt {
        return Err(Retcode::GALLERY_CANNOT_INTERRUPT);
    }
    if held.player_count > 1 {
        return Err(Retcode::GALLERY_INTERRUPT_ONLY_ON_SINGLE_MODE);
    }

    stop(world, gallery, StopReason::ClientInterrupt, false);

    Ok(())
}

pub(crate) fn on_get_all(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetAllSceneGalleryInfoReq,
) -> GetAllSceneGalleryInfoRsp {
    let Some(scene) = world
        .get::<ScenePresence>(ctx.player)
        .map(|presence| presence.scene)
    else {
        return GetAllSceneGalleryInfoRsp {
            retcode: Retcode::FAIL.0,
            ..GetAllSceneGalleryInfoRsp::default()
        };
    };
    let gallery_info_list = running_with(world, scene, ctx.uid)
        .into_iter()
        .filter_map(|gallery| scene_info(world, gallery))
        .collect();

    GetAllSceneGalleryInfoRsp {
        gallery_info_list,
        ..GetAllSceneGalleryInfoRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::GalleryStopNotify;
    use open_shen_types::Uid;

    use super::*;
    use crate::gallery::{start, start_for};
    use crate::testing::*;

    fn interrupt(harness: &mut Harness, uid: open_shen_types::Uid, id: GalleryId) -> Retcode {
        let req = InterruptGalleryReq {
            gallery_id: id.0,
            ..InterruptGalleryReq::default()
        };
        let rsp: InterruptGalleryRsp = harness.request(uid, req);
        assert_eq!(rsp.gallery_id, id.0);
        Retcode(rsp.retcode)
    }

    fn started(harness: &mut Harness, id: GalleryId) {
        harness.load_control_group();
        let scene = harness.scene();
        start(&mut harness.world, scene, id).unwrap();
        harness.settle();
    }

    #[test]
    fn interrupt_stops_a_single_player_gallery_before_answering() {
        let mut harness = Harness::new();
        started(&mut harness, TIMED);
        harness.drain();

        let retcode = interrupt(&mut harness, OWNER, TIMED);

        assert_eq!(retcode, Retcode::SUCC);
        assert!(find(&harness.world, harness.scene(), TIMED).is_none());
        let stops = harness.sent::<GalleryStopNotify>();
        assert_eq!(
            stops[0].1.reason.0,
            StopReason::ClientInterrupt.code() as i32
        );
    }

    #[test]
    fn interrupt_is_refused_for_a_gallery_not_running() {
        let mut harness = Harness::new();

        assert_eq!(
            interrupt(&mut harness, OWNER, TIMED),
            Retcode::GALLERY_NOT_START
        );
    }

    #[test]
    fn interrupt_is_refused_when_the_row_forbids_it() {
        let mut harness = Harness::new();
        started(&mut harness, PREPARED);

        let retcode = interrupt(&mut harness, OWNER, PREPARED);

        assert_eq!(retcode, Retcode::GALLERY_CANNOT_INTERRUPT);
    }

    #[test]
    fn interrupt_is_refused_in_co_op() {
        let mut harness = Harness::new();
        harness.add_guest();
        started(&mut harness, TIMED);

        let retcode = interrupt(&mut harness, GUEST, TIMED);

        assert_eq!(retcode, Retcode::GALLERY_INTERRUPT_ONLY_ON_SINGLE_MODE);
    }

    #[test]
    fn interrupt_ignores_a_uid_absent_at_the_start() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        start_for(&mut harness.world, scene, TIMED, vec![OWNER, Uid(7)]).unwrap();
        harness.settle();

        let retcode = interrupt(&mut harness, OWNER, TIMED);

        assert_eq!(retcode, Retcode::SUCC);
    }

    #[test]
    fn all_scene_gallery_info_lists_the_requesters_running_galleries() {
        let mut harness = Harness::new();
        started(&mut harness, TIMED);

        let rsp: GetAllSceneGalleryInfoRsp =
            harness.request(OWNER, GetAllSceneGalleryInfoReq::default());

        assert_eq!(rsp.retcode, 0);
        let ids: Vec<u32> = rsp
            .gallery_info_list
            .iter()
            .map(|info| info.gallery_id)
            .collect();
        assert_eq!(ids, [TIMED.0]);
    }
}
