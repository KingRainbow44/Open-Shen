//! Player-core's item requests behind the world's on-scene check.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{
    EquipLock, ItemEffect, check_use, consume, on_calc_return_items, on_reliquary_upgrade,
    on_weapon_promote, on_weapon_upgrade, set_lock,
};
use open_shen_proto::game::{
    CalcWeaponUpgradeReturnItemsReq, CalcWeaponUpgradeReturnItemsRsp, PropChangeReason,
    ReliquaryUpgradeReq, ReliquaryUpgradeRsp, Retcode, SetEquipLockStateReq, SetEquipLockStateRsp,
    UseItemReq, UseItemRsp, WeaponPromoteReq, WeaponPromoteRsp, WeaponUpgradeReq, WeaponUpgradeRsp,
};
use open_shen_types::{ElementType, Guid, ItemId};
use open_shen_world_combat::{
    EnergyGain, HealAmount, HpReason, StaminaReason, add_energy, change_stamina, heal,
};
use open_shen_world_scene::team::{CurrentAvatar, OnField};

use super::equip::cur_avatar_on_scene;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(weapon_upgrade);
    r.on_request(calc_return_items);
    r.on_request(weapon_promote);
    r.on_request(reliquary_upgrade);
    r.on_request(set_equip_lock_state);
    r.on_request(use_item);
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

/// Official `onUseItemReq`; the 3.4 revive dish's team join is not built, nothing revives yet.
fn use_item(world: &mut World, ctx: &HandlerCtx, req: UseItemReq) -> UseItemRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return UseItemRsp {
            retcode: OFF_SCENE,
            ..Default::default()
        };
    }
    let mut rsp = UseItemRsp {
        guid: req.guid,
        target_guid: req.target_guid,
        option_idx: req.option_idx,
        ..Default::default()
    };
    let plan = match check_use(world, ctx.player, Guid(req.guid), req.count) {
        Ok(plan) => plan,
        Err(retcode) => {
            rsp.retcode = retcode.0;
            return rsp;
        }
    };

    let item = plan.item();
    for effect in consume(world, plan) {
        apply(world, ctx.player, item, effect);
    }
    rsp.item_id = item.0;
    rsp
}

/// World-combat's half of official `internalUseItem`.
fn apply(world: &mut World, player: Entity, item: ItemId, effect: ItemEffect) {
    let gain = match effect {
        ItemEffect::Stamina { points } => {
            let hundredths = (points * 100.0).round() as i32;
            change_stamina(world, player, hundredths, StaminaReason::ItemUse);
            return;
        }
        ItemEffect::CurHp { hp } => {
            // `heal` skips the dead, as official heals only `LIFE_ALIVE` members.
            for avatar in team_avatars(world, player) {
                heal(world, avatar, HealAmount::Flat(hp), HpReason::AddItem);
            }
            return;
        }
        ItemEffect::ElemEnergy {
            element,
            same,
            other,
        } => {
            let Some(element) = ElementType::from_code(element) else {
                return;
            };
            EnergyGain::Ball {
                element,
                same,
                other,
            }
        }
        ItemEffect::AllEnergy { value } => EnergyGain::All(value),
    };
    let Some(avatar) = current_avatar(world, player) else {
        return;
    };
    add_energy(
        world,
        avatar,
        gain,
        PropChangeReason::ENERGY_BALL,
        &[item.0],
    );
}

fn current_avatar(world: &World, player: Entity) -> Option<Entity> {
    let mut current = world.try_query_filtered::<Entity, With<CurrentAvatar>>()?;
    current
        .iter(world)
        .find(|avatar| owner_of(world, *avatar).is_some_and(|(owner, _)| owner == player))
}

fn team_avatars(world: &World, player: Entity) -> Vec<Entity> {
    let Some(mut team) = world.try_query_filtered::<Entity, With<OnField>>() else {
        return Vec::new();
    };
    team.iter(world)
        .filter(|avatar| owner_of(world, *avatar).is_some_and(|(owner, _)| owner == player))
        .collect()
}
