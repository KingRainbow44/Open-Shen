//! With world-play and feature-activity, the Irodori master galleries: start, cutscene, settle.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::irodori_master::{
    MasterSettled, is_current_master, mark_master_cg_viewed, master_gallery_started,
    master_settled, start_master,
};
use open_shen_lua::ScriptEvent;
use open_shen_player_core::avatar::trial::{self, DelNotify, GrantMode, TrialGrant};
use open_shen_player_core::avatar::{TrialId, by_guid, choose_avatar};
use open_shen_player_core::team::specified::set_scene_team;
use open_shen_proto::game::{
    GalleryStopReason, IrodoriMasterGalleryCgEndNotify, IrodoriMasterGallerySettleInfo,
    IrodoriMasterGallerySettleNotify, IrodoriMasterStartGalleryReq,
};
use open_shen_resources::IrodoriMasterLevelRow;
use open_shen_types::{Guid, Retcode};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::dynamic::{Unload, register_dynamic_group, unregister_dynamic_group};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::group::{GroupIndex, GroupKey};
use open_shen_world_play::gallery::irodori_master::{IrodoriMaster, cg_end, init_detail};
use open_shen_world_play::gallery::{find, start_for, stop};
use open_shen_world_play::{Gallery, GalleryId, GallerySettled, SettleDetail, StopReason};
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use open_shen_world_scene::events::TransferFinished;
use tracing::debug;

use super::vintage::listed_trial;

/// Official `is_resource_guard_` and `grant_trial_avatar_guid_`, on the gallery's owner.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct LentMaster {
    gallery: Entity,
    scene: Entity,
    level_id: u32,
    arrived: bool,
    trial: Option<(TrialId, Guid)>,
}

pub(super) fn register(r: &mut Registrar) {
    r.on_notify(start_master_gallery);
    r.on_notify(master_cg_ended);
    r.on_event(on_transfer_finished);
    r.on_event(on_gallery_settled);
}

/// Never answered: base gives `IrodoriMasterStartGalleryRsp` no command id, so a refusal is logged.
fn start_master_gallery(world: &mut World, ctx: &HandlerCtx, req: IrodoriMasterStartGalleryReq) {
    let (level_id, difficulty) = (req.level_id, req.difficulty);
    if let Err(retcode) = start_gallery(world, ctx.player, level_id, difficulty) {
        debug!("Irodori master level {level_id} at {difficulty} refused: {retcode:?}");
    }
}

/// Official `startIrodoriMasterGallery` past its checks, then `onStart`'s jump with reason 82.
fn start_gallery(
    world: &mut World,
    player: Entity,
    level_id: u32,
    difficulty: u32,
) -> Result<(), Retcode> {
    let start = start_master(world, player, level_id, difficulty)?;
    let presence = world
        .get::<ScenePresence>(player)
        .copied()
        .ok_or(Retcode::FAIL)?;
    if presence.scene_id != start.scene_id {
        return Err(Retcode::FAIL);
    }
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;

    let gallery_id = GalleryId(start.gallery_id);
    let gallery = start_for(world, presence.scene, gallery_id, vec![uid]).map_err(|error| {
        debug!("Irodori master gallery {gallery_id:?} not started: {error}");
        Retcode::FAIL
    })?;
    init_detail(world, gallery, level_id, difficulty, start.is_cg_viewed);
    master_gallery_started(world, player, level_id, difficulty, start.gallery_id);

    let lent = LentMaster {
        gallery,
        scene: presence.scene,
        level_id,
        arrived: false,
        trial: None,
    };
    world.entity_mut(player).insert(lent);
    let dest = TransferDest::Point {
        scene_id: start.scene_id,
        point_id: start.point_id,
    };
    if begin_transfer(world, player, dest, TransferReason::IrodoriMaster).is_err() {
        stop(world, gallery, StopReason::InitFailed, true);
    }

    Ok(())
}

/// Official `onPlayerEnter`: the jump's arrival takes the group and trial, any later entry stops it.
fn on_transfer_finished(world: &mut World, event: &TransferFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(lent) = world.get::<LentMaster>(player).copied() else {
        return;
    };

    let reason = match (lent.arrived, event.reason) {
        (false, TransferReason::IrodoriMaster) => {
            if arrive(world, player, lent).is_some() {
                return;
            }
            StopReason::InitFailed
        }
        (true, TransferReason::IrodoriMaster) => StopReason::InitFailed,
        _ => StopReason::OwnerLeaveScene,
    };
    stop(world, lent.gallery, reason, true);
}

/// The group registered, the chosen avatar's listed trial lent alone, then the difficulty event.
fn arrive(world: &mut World, player: Entity, mut lent: LentMaster) -> Option<()> {
    let uid = world.get::<PlayerUid>(player)?.0;
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().irodori_master_levels.get(lent.level_id)?;
    lent.arrived = true;
    world.entity_mut(player).insert(lent);
    register_dynamic_group(world, uid, row.scene_id, row.group_id, 0).ok()?;

    let chosen = by_guid(world, player, choose_avatar(world, player)?)?;
    let avatar_id = world.get::<Avatar>(chosen)?.avatar_id;
    let trial_id = listed_trial(data.avatar(), &row.trial_avatar_list, avatar_id)?;
    let grant = TrialGrant::IrodoriMaster;
    let guid = trial::grant(world, player, trial_id, grant, GrantMode::Force).ok()??;
    lent.trial = Some((trial_id, guid));
    world.entity_mut(player).insert(lent);
    set_scene_team(world, player, &[guid]);

    raise_on_level_group(world, lent, row, EventType::SelectDifficulty)
}

/// Official's difficulty and ready events: the gallery, level, difficulty and cutscene flag.
fn raise_on_level_group(
    world: &mut World,
    lent: LentMaster,
    row: &IrodoriMasterLevelRow,
    kind: EventType,
) -> Option<()> {
    let key = GroupKey {
        scene: lent.scene,
        group: row.group_id,
    };
    let group = world.resource::<GroupIndex>().get(key)?;
    let held = world.get::<Gallery>(lent.gallery)?;
    let master = world.get::<IrodoriMaster>(lent.gallery)?;

    let evt = ScriptEvent {
        param1: held.id.0.into(),
        param2: master.level_id.into(),
        param3: master.difficulty.into(),
        param4: i64::from(master.is_cg_viewed),
        uid: Some(held.owner),
        ..ScriptEvent::default()
    };
    raise_now(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
    Some(())
}

/// Official `onIrodoriMasterGalleryCgEnd`: the running gallery's clock starts and the duel loads.
fn master_cg_ended(world: &mut World, ctx: &HandlerCtx, notify: IrodoriMasterGalleryCgEndNotify) {
    let player = ctx.player;
    let (gallery_id, level_id) = (notify.gallery_id, notify.level_id);
    if !is_current_master(world, player, gallery_id, level_id) {
        return debug!("Irodori master cutscene of {gallery_id} level {level_id} is not running");
    }
    let Some(lent) = world.get::<LentMaster>(player).copied() else {
        return;
    };
    if find(world, lent.scene, GalleryId(gallery_id)) != Some(lent.gallery) {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().irodori_master_levels.get(level_id);
    let group_loaded = row.is_some_and(|row| {
        let key = GroupKey {
            scene: lent.scene,
            group: row.group_id,
        };
        world.resource::<GroupIndex>().get(key).is_some()
    });
    if let Some(row) = row.filter(|_| group_loaded)
        && cg_end(world, lent.gallery)
    {
        raise_on_level_group(world, lent, row, EventType::IrodoriMasterReady);
    }
    mark_master_cg_viewed(world, player, level_id);
}

/// Official `onStop`: `recycleGalleryResource`, the settle notify, then the activity.
fn on_gallery_settled(world: &mut World, event: &GallerySettled) {
    let SettleDetail::IrodoriMaster(settle) = &event.result.detail else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let lent = world.get::<LentMaster>(player).copied();
    if let Some(lent) = lent.filter(|lent| lent.gallery == event.gallery) {
        world.entity_mut(player).remove::<LentMaster>();
        if lent.arrived {
            recycle(world, player, lent);
        }
    }

    let notify = IrodoriMasterGallerySettleNotify {
        gallery_id: event.gallery_id.0,
        settle_info: Some(IrodoriMasterGallerySettleInfo {
            reason: GalleryStopReason(event.result.reason.code() as i32),
            difficult: settle.difficulty,
            finish_time: settle.finish_time_s,
            level_id: settle.level_id,
            is_finish: settle.is_finish,
            ..IrodoriMasterGallerySettleInfo::default()
        }),
        ..IrodoriMasterGallerySettleNotify::default()
    };
    send(world, Recipient::Player(event.uid), notify);

    let settled = MasterSettled {
        gallery_id: event.gallery_id.0,
        level_id: settle.level_id,
        difficulty: settle.difficulty,
        is_finish: settle.is_finish,
        finish_time_s: settle.finish_time_s,
        is_attempt: settle.reason.is_attempt(),
    };
    master_settled(world, player, &settled);
}

/// Official `recycleGalleryResource`: the group forced out, the team back, the trial gone.
fn recycle(world: &mut World, player: Entity, lent: LentMaster) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    if let Some(row) = data.activity().irodori_master_levels.get(lent.level_id) {
        unregister_dynamic_group(world, uid, row.scene_id, row.group_id, Unload::Now);
    }
    set_scene_team(world, player, &[]);
    if let Some((trial_id, _)) = lent.trial {
        trial::remove(world, player, trial_id, DelNotify::Send);
    }
}
