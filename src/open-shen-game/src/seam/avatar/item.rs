//! Player-core's item requests behind the world's on-scene check.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{by_guid, by_guid_with_trials, choose_avatar};
use open_shen_player_core::intent::UseGainedItem;
use open_shen_player_core::item::{
    EquipLock, ItemEffect, UsePlan, UseTarget, UseTargets, check_use, consume, gained_effects,
    on_calc_return_items, on_reliquary_upgrade, on_weapon_awaken, on_weapon_promote,
    on_weapon_quest_snezhnaya_enhance, on_weapon_upgrade, set_lock, set_locks,
};
use open_shen_proto::game::{
    CalcWeaponUpgradeReturnItemsReq, CalcWeaponUpgradeReturnItemsRsp, PropChangeReason,
    ReliquaryUpgradeReq, ReliquaryUpgradeRsp, Retcode, SetEquipLockStateBatchReq,
    SetEquipLockStateBatchRsp, SetEquipLockStateReq, SetEquipLockStateRsp, UseItemReq, UseItemRsp,
    WeaponAwakenReq, WeaponAwakenRsp, WeaponPromoteReq, WeaponPromoteRsp, WeaponUpgradeReq,
    WeaponUpgradeRsp,
};
use open_shen_types::{ElementType, Guid, ItemId};
use open_shen_world_combat::{
    BuffId, EnergyGain, HealAmount, HpReason, Life, ReviveHp, StaminaReason, add_avatar_buff,
    add_energy, add_satiation, add_team_buff, change_stamina, heal, revive, satiation_full,
};
use open_shen_world_dungeon::tower;
use open_shen_world_gadget::spawn_at_avatar;
use open_shen_world_scene::team::{CurrentAvatar, on_field};
use tracing::debug;

use super::equip::cur_avatar_on_scene;
use super::team::add_revived_to_share;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_request(weapon_upgrade);
    r.on_request(calc_return_items);
    r.on_request(weapon_promote);
    r.on_request(weapon_awaken);
    r.on_request(on_weapon_quest_snezhnaya_enhance);
    r.on_request(reliquary_upgrade);
    r.on_request(set_equip_lock_state);
    r.on_request(set_equip_lock_state_batch);
    r.on_request(use_item);
}

const OFF_SCENE: i32 = Retcode::AVATAR_NOT_ON_SCENE.0;

fn weapon_upgrade(world: &mut World, ctx: &HandlerCtx, req: WeaponUpgradeReq) -> WeaponUpgradeRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return WeaponUpgradeRsp { retcode: OFF_SCENE, ..Default::default() };
    }
    on_weapon_upgrade(world, ctx, req)
}

fn calc_return_items(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CalcWeaponUpgradeReturnItemsReq,
) -> CalcWeaponUpgradeReturnItemsRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return CalcWeaponUpgradeReturnItemsRsp { retcode: OFF_SCENE, ..Default::default() };
    }
    on_calc_return_items(world, ctx, req)
}

fn weapon_promote(world: &mut World, ctx: &HandlerCtx, req: WeaponPromoteReq) -> WeaponPromoteRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return WeaponPromoteRsp { retcode: OFF_SCENE, ..Default::default() };
    }
    on_weapon_promote(world, ctx, req)
}

fn weapon_awaken(world: &mut World, ctx: &HandlerCtx, req: WeaponAwakenReq) -> WeaponAwakenRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return WeaponAwakenRsp { retcode: OFF_SCENE, ..Default::default() };
    }
    on_weapon_awaken(world, ctx, req)
}

fn reliquary_upgrade(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReliquaryUpgradeReq,
) -> ReliquaryUpgradeRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return ReliquaryUpgradeRsp { retcode: OFF_SCENE, ..Default::default() };
    }
    on_reliquary_upgrade(world, ctx, req)
}

/// Locks or unlocks an equip.
///
/// A missing equip answers without its guid and lock.
fn set_equip_lock_state(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetEquipLockStateReq,
) -> SetEquipLockStateRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return SetEquipLockStateRsp { retcode: OFF_SCENE, ..Default::default() };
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
        Err(retcode) => SetEquipLockStateRsp { retcode: retcode.0, ..Default::default() },
    }
}

/// The 7.2 refine page's batch unlock, behind the same on-scene check as the single lock.
fn set_equip_lock_state_batch(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetEquipLockStateBatchReq,
) -> SetEquipLockStateBatchRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return SetEquipLockStateBatchRsp { retcode: OFF_SCENE, ..Default::default() };
    }

    let lock = if req.is_locked {
        EquipLock::Locked
    } else {
        EquipLock::Unlocked
    };
    let guids: Vec<Guid> = req.equip_guid_list.iter().copied().map(Guid).collect();
    let retcode = set_locks(world, ctx.player, &guids, lock).err();

    SetEquipLockStateBatchRsp {
        retcode: retcode.map_or(0, |retcode| retcode.0),
        is_locked: req.is_locked,
        ..Default::default()
    }
}

/// Uses the item on its targets, then tells a co-op revive to the share.
fn use_item(world: &mut World, ctx: &HandlerCtx, req: UseItemReq) -> UseItemRsp {
    if !cur_avatar_on_scene(world, ctx.player) {
        return UseItemRsp { retcode: OFF_SCENE, ..Default::default() };
    }

    let option_idx = picked_option(&req);
    let mut rsp = UseItemRsp {
        guid: req.guid,
        target_guid: req.target_guid,
        option_idx,
        option_idx_list: req.option_idx_list.clone(),
        ..Default::default()
    };

    let plan = match check_use_request(world, ctx.player, &req, option_idx) {
        Ok(plan) => plan,
        Err(retcode) => {
            rsp.retcode = retcode.0;
            return rsp;
        }
    };

    let item = plan.item();
    let relived = consume_and_apply(world, ctx.player, plan);
    if relived && req.is_enter_mp_dungeon_team && req.target_guid != 0 {
        add_revived_to_share(world, ctx.player, Guid(req.target_guid));
    }

    rsp.item_id = item.0;

    rsp
}

fn check_use_request(
    world: &mut World,
    player: Entity,
    req: &UseItemReq,
    option_idx: u32,
) -> Result<UsePlan, Retcode> {
    let targets = use_targets(world, player, Guid(req.target_guid));
    let allowed = if tower::in_level(world, player) {
        Err(Retcode::IN_TOWER_LEVEL)
    } else {
        Ok(())
    };

    check_use(
        world,
        player,
        Guid(req.guid),
        req.count,
        option_idx,
        &targets,
        allowed,
    )
}

/// A gain names no avatar, so a targeted op goes to the player's own team.
pub(in crate::seam) fn use_gained_item(world: &mut World, intent: UseGainedItem) {
    let UseGainedItem { uid, item, count } = intent;
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        debug!("gained item {item} of {uid}, who left this world, not used");
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let targets = use_targets(world, player, Guid(0));
    match gained_effects(&data, item, count, &targets) {
        Ok(effects) => {
            for effect in effects {
                apply(world, player, item, effect);
            }
        }
        Err(retcode) => debug!("gained item {item} of {uid} not used: {retcode:?}"),
    }
}

/// Whether any effect revived an avatar.
fn consume_and_apply(world: &mut World, player: Entity, plan: UsePlan) -> bool {
    let item = plan.item();
    let mut relived = false;
    for effect in consume(world, plan) {
        relived |= matches!(effect, ItemEffect::Relive { .. });
        apply(world, player, item, effect);
    }

    relived
}

/// The 7.2 client sends its pick in `option_idx_list` and leaves `option_idx` unset.
fn picked_option(req: &UseItemReq) -> u32 {
    match req.option_idx {
        0 => req.option_idx_list.first().copied().unwrap_or(0),
        idx => idx,
    }
}

fn use_targets(world: &World, player: Entity, chosen: Guid) -> UseTargets {
    let target = |avatar: Entity| {
        let guid = world.get::<ObjectGuid>(avatar)?.0;
        let life = world.get::<Life>(avatar)?.state;
        let satiation_full = satiation_full(world, avatar);

        Some(UseTarget { guid, life, satiation_full })
    };

    UseTargets {
        team: on_field(world, player)
            .into_iter()
            .filter_map(target)
            .collect(),
        current: current_avatar(world, player).and_then(target),
        chosen: by_guid_with_trials(world, player, chosen).and_then(target),
        player_avatar: choose_avatar(world, player)
            .and_then(|guid| by_guid(world, player, guid))
            .and_then(target),
    }
}

/// Applies one effect of a used item through world-combat.
fn apply(world: &mut World, player: Entity, item: ItemId, effect: ItemEffect) {
    let gain = match effect {
        ItemEffect::Stamina { points } => {
            let hundredths = (points * 100.0).round() as i32;
            change_stamina(world, player, hundredths, StaminaReason::ItemUse);
            return;
        }
        ItemEffect::CurHp { hp, avatars } => return heal_avatars(world, player, hp, &avatars),
        ItemEffect::Relive { avatars } => return revive_avatars(world, player, item, &avatars),
        ItemEffect::TeamBuff { buff, duration_ms } => {
            if let Err(error) = add_team_buff(world, player, BuffId(buff), duration_ms) {
                debug!("item {item} added no team buff: {error}");
            }
            return;
        }
        ItemEffect::AvatarBuff { buff, duration_ms, avatars } => {
            return buff_avatars(world, player, item, BuffId(buff), duration_ms, &avatars);
        }
        ItemEffect::MakeGadget { gadget_id } => {
            if let Err(error) = spawn_at_avatar(world, player, gadget_id) {
                debug!("item {item} made no gadget {gadget_id}: {error}");
            }
            return;
        }
        ItemEffect::Satiation { avatars, param_a, param_b, count } => {
            let avatars = entities(world, player, &avatars);
            add_satiation(world, player, &avatars, param_a, param_b, count);
            return;
        }
        ItemEffect::ElemEnergy { element, same, other } => {
            let Some(element) = ElementType::from_code(element) else {
                return;
            };
            EnergyGain::Ball { element, same, other }
        }
        ItemEffect::AllEnergy { value } => EnergyGain::All(value),
        ItemEffect::Picked { .. } => return,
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

fn heal_avatars(world: &mut World, player: Entity, hp: f32, avatars: &[Guid]) {
    for avatar in entities(world, player, avatars) {
        heal(world, avatar, HealAmount::Flat(hp), HpReason::AddItem);
    }
}

fn revive_avatars(world: &mut World, player: Entity, item: ItemId, avatars: &[Guid]) {
    // HP stays at 0 for the dish's buff to heal.
    for avatar in entities(world, player, avatars) {
        let revived = revive(world, avatar, ReviveHp::Kept, HpReason::AddRevive);
        if let Err(error) = revived {
            debug!("item {item} revived nobody: {error}");
        }
    }
}

fn buff_avatars(
    world: &mut World,
    player: Entity,
    item: ItemId,
    buff: BuffId,
    duration_ms: u32,
    avatars: &[Guid],
) {
    for avatar in entities(world, player, avatars) {
        if let Err(error) = add_avatar_buff(world, avatar, buff, duration_ms) {
            debug!("item {item} added no avatar buff: {error}");
        }
    }
}

fn current_avatar(world: &World, player: Entity) -> Option<Entity> {
    let mut current = world.try_query_filtered::<Entity, With<CurrentAvatar>>()?;
    current
        .iter(world)
        .find(|avatar| owner_of(world, *avatar).is_some_and(|(owner, _)| owner == player))
}

fn entities(world: &World, player: Entity, avatars: &[Guid]) -> Vec<Entity> {
    avatars
        .iter()
        .filter_map(|guid| by_guid_with_trials(world, player, *guid))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(option_idx: u32, option_idx_list: Vec<u32>) -> UseItemReq {
        UseItemReq {
            option_idx,
            option_idx_list,
            ..UseItemReq::default()
        }
    }

    #[test]
    fn the_pick_comes_from_the_7_2_list_when_option_idx_is_unset() {
        assert_eq!(picked_option(&req(0, vec![2])), 2);
        assert_eq!(picked_option(&req(3, vec![2])), 3);
        assert_eq!(picked_option(&req(0, Vec::new())), 0);
    }
}
