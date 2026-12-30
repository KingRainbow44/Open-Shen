//! The shooter's weapon page, and the rounds its guns shoot and pick up.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::by_guid_with_trials;
use open_shen_player_core::avatar::shooter::{
    change_ammunition, client_knows, unlock_gun_accessory, wear_guns,
};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::flush_item_notifies;
use open_shen_proto::game::{
    AvatarTpsWeaponChangeNotify, Retcode, UnlockTpsWeaponAccessoryReq, UnlockTpsWeaponAccessoryRsp,
    WearTpsWeaponReq, WearTpsWeaponRsp, scene_entity_info,
};
use open_shen_types::Guid;
use open_shen_world_ability::AmmunitionChanged;
use open_shen_world_scene::info::build_entity_info;
use open_shen_world_scene::team::renew_gun_ids;
use tracing::warn;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_request(wear_tps_weapon);
    r.on_request(unlock_tps_weapon_accessory);
    r.on_event(guns_after_change);
    r.on_event(rounds_changed);
}

fn wear_tps_weapon(world: &mut World, ctx: &HandlerCtx, req: WearTpsWeaponReq) -> WearTpsWeaponRsp {
    let guns: Vec<Guid> = req.equip_guid_list.iter().copied().map(Guid).collect();
    let retcode = match wear_guns(world, ctx.player, Guid(req.avatar_guid), &guns) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };

    WearTpsWeaponRsp {
        avatar_guid: req.avatar_guid,
        equip_guid_list: req.equip_guid_list,
        retcode: retcode.0,
        ..WearTpsWeaponRsp::default()
    }
}

fn unlock_tps_weapon_accessory(
    world: &mut World,
    ctx: &HandlerCtx,
    req: UnlockTpsWeaponAccessoryReq,
) -> UnlockTpsWeaponAccessoryRsp {
    let gun = Guid(req.weapon_guid);
    let (wearer, retcode) = match unlock_gun_accessory(world, ctx.player, gun, req.accessory_id) {
        Ok(wearer) => (wearer, Retcode::SUCC),
        Err(retcode) => (None, retcode),
    };

    UnlockTpsWeaponAccessoryRsp {
        avatar_guid: wearer.map_or(0, |wearer| wearer.0),
        weapon_guid: req.weapon_guid,
        accessory_id: req.accessory_id,
        retcode: retcode.0,
        ..UnlockTpsWeaponAccessoryRsp::default()
    }
}

/// The client takes the guns in hand from this notify alone.
fn guns_after_change(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ShooterGunsChanged { guid } = event.kind else {
        return;
    };

    let player = event.player;
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    let avatar = by_guid_with_trials(world, player, guid);
    let (Some(uid), Some(avatar)) = (uid, avatar) else {
        return;
    };

    if !client_knows(world, player) {
        return;
    }

    if let Err(error) = renew_gun_ids(world, avatar) {
        warn!("{uid}'s new guns have no entity id: {error}");
    }

    let info = build_entity_info(world, avatar);
    let Some(scene_entity_info::Entity::Avatar(shown)) = info.entity else {
        return;
    };

    // The client looks each gun up in the bag, so a gained one goes there first.
    flush_item_notifies(world, player);
    let notify = AvatarTpsWeaponChangeNotify {
        avatar_guid: guid.0,
        tps_weapon_list: shown.tps_weapon_list,
        ..AvatarTpsWeaponChangeNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

fn rounds_changed(world: &mut World, event: &AmmunitionChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    change_ammunition(world, player, event.avatar, &event.changes, event.is_supply);
}
