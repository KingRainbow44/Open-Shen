//! `WearEquipReq`, `TakeoffEquipReq` and `AvatarUpgradeReq`: player-core's rules behind the
//! world's on-scene check.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::props::fight_prop_map;
use open_shen_player_core::avatar::{AvatarCore, by_guid, check_upgrade, upgrade};
use open_shen_player_core::equip::{
    EquipSlot, check_takeoff, check_wear, equip_change_notify, takeoff, wear,
};
use open_shen_proto::game::{
    AvatarUpgradeReq, AvatarUpgradeRsp, Retcode, TakeoffEquipReq, TakeoffEquipRsp, WearEquipReq,
    WearEquipRsp,
};
use open_shen_types::{Guid, ItemId};
use open_shen_world_scene::enter::{ScenePresence, is_entering};
use open_shen_world_scene::team::{CurrentAvatar, OnField};

pub(super) fn register(r: &mut Registrar) {
    r.on_request(wear_equip);
    r.on_request(takeoff_equip);
    r.on_request(avatar_upgrade);
}

/// Official `PlayerAvatarComp::isCurAvatarOnScene`.
fn cur_avatar_on_scene(world: &World, player: Entity) -> bool {
    if world.get::<ScenePresence>(player).is_none() || is_entering(world, player) {
        return false;
    }
    let Some(mut current) = world.try_query_filtered::<Entity, With<CurrentAvatar>>() else {
        return false;
    };
    current
        .iter(world)
        .any(|avatar| owner_of(world, avatar).is_some_and(|(owner, _)| owner == player))
}

fn wear_equip(world: &mut World, ctx: &HandlerCtx, req: WearEquipReq) -> WearEquipRsp {
    let mut rsp = WearEquipRsp::default();
    rsp.retcode = match try_wear(world, ctx.player, &req, &mut rsp) {
        Ok(()) => Retcode::SUCC.0,
        Err(retcode) => retcode.0,
    };
    rsp
}

/// The `isEquipSwitchClosed` config of official is never set here.
fn try_wear(
    world: &mut World,
    player: Entity,
    req: &WearEquipReq,
    rsp: &mut WearEquipRsp,
) -> Result<(), Retcode> {
    if !cur_avatar_on_scene(world, player) {
        return Err(Retcode::AVATAR_NOT_ON_SCENE);
    }
    by_guid(world, player, Guid(req.avatar_guid)).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    rsp.avatar_guid = req.avatar_guid;

    let plan = check_wear(world, player, Guid(req.avatar_guid), Guid(req.equip_guid))?;
    let slot = plan.slot();
    for avatar in wear(world, plan) {
        send_equip_change(world, avatar, slot);
    }
    Ok(())
}

fn takeoff_equip(world: &mut World, ctx: &HandlerCtx, req: TakeoffEquipReq) -> TakeoffEquipRsp {
    let mut rsp = TakeoffEquipRsp::default();
    rsp.retcode = match try_takeoff(world, ctx.player, &req, &mut rsp) {
        Ok(()) => Retcode::SUCC.0,
        Err(retcode) => retcode.0,
    };
    rsp
}

fn try_takeoff(
    world: &mut World,
    player: Entity,
    req: &TakeoffEquipReq,
    rsp: &mut TakeoffEquipRsp,
) -> Result<(), Retcode> {
    if !cur_avatar_on_scene(world, player) {
        return Err(Retcode::AVATAR_NOT_ON_SCENE);
    }
    let avatar = by_guid(world, player, Guid(req.avatar_guid));
    avatar.ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    rsp.avatar_guid = req.avatar_guid;
    rsp.slot = req.slot;

    let plan = check_takeoff(world, player, Guid(req.avatar_guid), req.slot)?;
    takeoff(world, plan);
    if let (Some(avatar), Some(slot)) = (avatar, EquipSlot::from_code(req.slot)) {
        send_equip_change(world, avatar, slot);
    }
    Ok(())
}

/// Official `Avatar::notifySceneTeam`: the scene team is the world's, so every player in it.
fn send_equip_change(world: &mut World, avatar: Entity, slot: EquipSlot) {
    let Some(mut notify) = equip_change_notify(world, avatar, slot) else {
        return;
    };
    let weapon_id = world.get::<OnField>(avatar).map(|field| field.weapon_id);
    if let (Some(weapon), Some(weapon_id)) = (notify.weapon.as_mut(), weapon_id) {
        weapon.entity_id = weapon_id.raw();
    }
    send(world, Recipient::World { except: None }, notify);
}

/// Official `onAvatarUpgradeReq`: fight prop maps read before and after the upgrade.
fn avatar_upgrade(world: &mut World, ctx: &HandlerCtx, req: AvatarUpgradeReq) -> AvatarUpgradeRsp {
    let mut rsp = AvatarUpgradeRsp {
        avatar_guid: req.avatar_guid,
        ..AvatarUpgradeRsp::default()
    };
    let guid = Guid(req.avatar_guid);
    let Some(avatar) = by_guid(world, ctx.player, guid) else {
        rsp.retcode = Retcode::CAN_NOT_FIND_AVATAR.0;
        return rsp;
    };
    rsp.old_fight_prop_map = fight_props(world, avatar);
    rsp.old_level = world.get::<AvatarCore>(avatar).map_or(0, |core| core.level);

    let item = ItemId(req.item_id);
    match check_upgrade(world, ctx.player, guid, item, req.count) {
        Ok(plan) => {
            let outcome = upgrade(world, plan);
            rsp.cur_fight_prop_map = fight_props(world, avatar);
            rsp.cur_level = outcome.new_level;
        }
        Err(retcode) => rsp.retcode = retcode.0,
    }
    rsp
}

/// The prop sources' totals until world-combat's fight props can be read here.
fn fight_props(world: &World, avatar: Entity) -> std::collections::BTreeMap<u32, f32> {
    world
        .get::<PropSources>(avatar)
        .map(fight_prop_map)
        .unwrap_or_default()
}
