//! Player-core's item requests behind the world's on-scene check.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{
    EquipLock, on_calc_return_items, on_reliquary_upgrade, on_weapon_promote, on_weapon_upgrade,
    set_lock,
};
use open_shen_proto::game::{
    CalcWeaponUpgradeReturnItemsReq, CalcWeaponUpgradeReturnItemsRsp, ReliquaryUpgradeReq,
    ReliquaryUpgradeRsp, Retcode, SetEquipLockStateReq, SetEquipLockStateRsp, WeaponPromoteReq,
    WeaponPromoteRsp, WeaponUpgradeReq, WeaponUpgradeRsp,
};
use open_shen_types::Guid;

use super::equip::cur_avatar_on_scene;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(weapon_upgrade);
    r.on_request(calc_return_items);
    r.on_request(weapon_promote);
    r.on_request(reliquary_upgrade);
    r.on_request(set_equip_lock_state);
}

const OFF_SCENE: i32 = Retcode::AVATAR_NOT_ON_SCENE.0;

fn weapon_upgrade(world: &mut World, ctx: &HandlerCtx, req: WeaponUpgradeReq) -> WeaponUpgradeRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return WeaponUpgradeRsp {
            retcode: OFF_SCENE,
            ..Default::default()
        };
    }
    on_weapon_upgrade(world, ctx, req)
}

fn calc_return_items(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CalcWeaponUpgradeReturnItemsReq,
) -> CalcWeaponUpgradeReturnItemsRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return CalcWeaponUpgradeReturnItemsRsp {
            retcode: OFF_SCENE,
            ..Default::default()
        };
    }
    on_calc_return_items(world, ctx, req)
}

fn weapon_promote(world: &mut World, ctx: &HandlerCtx, req: WeaponPromoteReq) -> WeaponPromoteRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return WeaponPromoteRsp {
            retcode: OFF_SCENE,
            ..Default::default()
        };
    }
    on_weapon_promote(world, ctx, req)
}

fn reliquary_upgrade(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReliquaryUpgradeReq,
) -> ReliquaryUpgradeRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return ReliquaryUpgradeRsp {
            retcode: OFF_SCENE,
            ..Default::default()
        };
    }
    on_reliquary_upgrade(world, ctx, req)
}

/// Official `onSetEquipLockStateReq`: a missing equip answers without its guid and lock.
fn set_equip_lock_state(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetEquipLockStateReq,
) -> SetEquipLockStateRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return SetEquipLockStateRsp {
            retcode: OFF_SCENE,
            ..Default::default()
        };
    }
    let lock = if req.is_locked {
        EquipLock::Locked
    } else {
        EquipLock::Unlocked
    };
    match set_lock(world, ctx.player, Guid(req.target_equip_guid), lock) {
        Ok(()) => SetEquipLockStateRsp {
            target_equip_guid: req.target_equip_guid,
            is_locked: req.is_locked,
            ..Default::default()
        },
        Err(retcode) => SetEquipLockStateRsp {
            retcode: retcode.0,
            ..Default::default()
        },
    }
}
