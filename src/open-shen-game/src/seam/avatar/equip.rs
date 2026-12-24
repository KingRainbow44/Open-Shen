//! Equip wear and takeoff and avatar upgrade requests, behind the on-scene check.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::props::fight_prop_map;
use open_shen_player_core::avatar::{AvatarCore, by_guid, upgrade_in_order};
use open_shen_player_core::equip::{
    EquipSlot, WearPlan, check_takeoff, check_wear, equip_change_notify, takeoff, wear,
};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_proto::game::{
    AvatarUpgradeReq, AvatarUpgradeRsp, Retcode, TakeoffEquipReq, TakeoffEquipRsp, WearEquipReq,
    WearEquipRsp, WearReliquaryPlanReq, WearReliquaryPlanRsp,
};
use open_shen_types::{Guid, ItemId};
use open_shen_world_scene::enter::{ScenePresence, past_enter_ready};
use open_shen_world_scene::team::{CurrentAvatar, OnField, renew_weapon_id};
use tracing::warn;

use crate::runtime::defer;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_request(wear_equip);
    r.on_request(wear_reliquary_plan);
    r.on_request(takeoff_equip);
    r.on_request(avatar_upgrade);
    r.on_event(weapon_after_skin);
}

/// Whether the player's current avatar is on the scene.
pub(in crate::seam) fn cur_avatar_on_scene(world: &World, player: Entity) -> bool {
    if world.get::<ScenePresence>(player).is_none() || past_enter_ready(world, player) {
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

/// Equip switching is never closed here, so there is no check for it.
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
    wear_and_send(world, plan);

    Ok(())
}

fn wear_and_send(world: &mut World, plan: WearPlan) {
    let slot = plan.slot();
    for avatar in wear(world, plan) {
        if slot == EquipSlot::Weapon {
            renew_weapon(world, avatar);
        }
        send_equip_change(world, avatar, slot);
    }
}

fn wear_reliquary_plan(
    world: &mut World,
    ctx: &HandlerCtx,
    req: WearReliquaryPlanReq,
) -> WearReliquaryPlanRsp {
    let retcode = match try_wear_all(world, ctx.player, &req) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };

    WearReliquaryPlanRsp { retcode: retcode.0, ..Default::default() }
}

/// Wears nothing when one of the artifacts can't be worn.
fn try_wear_all(
    world: &mut World,
    player: Entity,
    req: &WearReliquaryPlanReq,
) -> Result<(), Retcode> {
    if !cur_avatar_on_scene(world, player) {
        return Err(Retcode::AVATAR_NOT_ON_SCENE);
    }

    let avatar_guid = Guid(req.avatar_guid);
    let avatar = by_guid(world, player, avatar_guid).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    let mut slots = BTreeSet::new();
    let mut new = Vec::new();
    for guid in req.equip_guid_list.iter().copied().map(Guid) {
        // Wearing a worn piece again is refused, so the ones kept are left out.
        let item = world.resource::<GuidIndex>().get(guid);
        let worn = item.and_then(|item| world.get::<EquippedBy>(item));
        if worn == Some(&EquippedBy(avatar)) {
            continue;
        }

        let plan = check_wear(world, player, avatar_guid, guid)?;
        if plan.slot() == EquipSlot::Weapon || !slots.insert(plan.slot()) {
            return Err(Retcode::FAIL);
        }
        new.push(guid);
    }

    for guid in new {
        let plan = check_wear(world, player, avatar_guid, guid)?;
        wear_and_send(world, plan);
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

/// Gives the avatar a new weapon entity id, which the notify sent next names.
fn renew_weapon(world: &mut World, avatar: Entity) {
    if let Err(error) = renew_weapon_id(world, avatar) {
        warn!("{avatar}'s new weapon keeps its old entity id: {error}");
    }
}

/// Sends the change to every player in the world, since the scene team is shared.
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

/// Skins postdate 3.4, so this redraw is a guess: a weapon change's new entity.
fn weapon_after_skin(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::WeaponSkinChanged { guid } = event.kind else {
        return;
    };
    let player = event.player;
    defer(world, move |cx| {
        let avatar = by_guid(cx.world, player, guid);
        let Some(avatar) = avatar.filter(|avatar| cx.world.get::<OnField>(*avatar).is_some())
        else {
            return;
        };
        renew_weapon(cx.world, avatar);
        send_equip_change(cx.world, avatar, EquipSlot::Weapon);
    });
}

/// Upgrades with each item in order, stopping at the first refusal.
///
/// The fight prop maps are read before the first item and after the last.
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

    let (cur_level, retcode) = upgrade_in_order(world, ctx.player, guid, &upgrade_items(&req));
    rsp.retcode = retcode.0;
    if let Some(cur_level) = cur_level {
        rsp.cur_fight_prop_map = fight_props(world, avatar);
        rsp.cur_level = cur_level;
    }

    rsp
}

/// The 3.4 pair when its count is set, then the 7.2 list.
///
/// An empty request keeps the 0 pair.
fn upgrade_items(req: &AvatarUpgradeReq) -> Vec<(ItemId, u32)> {
    let mut items: Vec<_> = req
        .item_param_list
        .iter()
        .map(|book| (ItemId(book.item_id), book.count))
        .collect();
    if req.count > 0 || items.is_empty() {
        items.insert(0, (ItemId(req.item_id), req.count));
    }

    items
}

/// The prop sources' totals until world-combat's fight props can be read here.
fn fight_props(world: &World, avatar: Entity) -> BTreeMap<u32, f32> {
    world
        .get::<PropSources>(avatar)
        .map(fight_prop_map)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::{
        AddNotify, WeaponSkinId, add_exp, by_id, obtain, unlock_weapon_skins,
    };
    use open_shen_proto::Packet;
    use open_shen_proto::game::{
        ActionReasonType, AvatarChangeWeaponSkinReq, AvatarEquipChangeNotify, ItemParam,
    };
    use open_shen_types::{AvatarId, FightProp};
    use open_shen_world_scene::kind::SceneKind;

    use std::sync::Arc;
    use std::time::Duration;

    use super::*;
    use crate::coop::testing::{self, Coop, HOST};
    use crate::login::born::tests::HERO;
    use crate::runtime::testing::{LEVEL, Sent};

    /// The fixture pack's sword skin, as the fixture hero holds a sword.
    const SWORD_SKIN: WeaponSkinId = WeaponSkinId(990_001);
    const SESSION: u32 = 7;

    /// The fixture hero's max HP at level 2: base 1000 on a curve of 1.5.
    const HERO_LEVEL_2_HP: f32 = 1500.0;

    /// The co-op test registry with world-combat, whose recalc sends the fight prop notifies.
    fn combat_registry() -> Arc<Registry> {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(crate::coop::plugin());
        registrar.add(open_shen_world_combat::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);

        Arc::new(registrar.finish().unwrap())
    }

    fn settled(world: &mut World, registry: &Registry, react: &mut Schedule) -> Vec<Packet> {
        settle(world, registry.routes(), react, SettleLimits::default());
        testing::sent(world)
            .into_iter()
            .map(|(_, packet)| packet)
            .collect()
    }

    fn book(item_id: u32, count: u32) -> ItemParam {
        ItemParam { item_id, count, ..ItemParam::default() }
    }

    #[test]
    fn the_single_pair_goes_first_then_every_list_entry_in_order() {
        let req = AvatarUpgradeReq {
            item_id: 104001,
            count: 2,
            item_param_list: vec![book(104003, 3), book(104002, 1)],
            ..AvatarUpgradeReq::default()
        };
        let items = vec![
            (ItemId(104001), 2),
            (ItemId(104003), 3),
            (ItemId(104002), 1),
        ];
        assert_eq!(upgrade_items(&req), items);
    }

    #[test]
    fn a_7_2_request_feeds_only_its_list() {
        let req = AvatarUpgradeReq {
            item_param_list: vec![book(104003, 3)],
            ..AvatarUpgradeReq::default()
        };
        assert_eq!(upgrade_items(&req), vec![(ItemId(104003), 3)]);
    }

    #[test]
    fn an_empty_request_keeps_the_zero_count_pair_for_its_retcode() {
        let req = AvatarUpgradeReq { item_id: 104003, ..AvatarUpgradeReq::default() };
        assert_eq!(upgrade_items(&req), vec![(ItemId(104003), 0)]);
    }

    #[test]
    fn a_zero_count_list_entry_is_kept_so_it_refuses_the_rest() {
        let req = AvatarUpgradeReq {
            item_param_list: vec![book(104003, 0), book(104002, 1)],
            ..AvatarUpgradeReq::default()
        };
        let items = vec![(ItemId(104003), 0), (ItemId(104002), 1)];
        assert_eq!(upgrade_items(&req), items);
    }

    #[test]
    fn a_level_up_settles_its_fight_prop_update_before_any_response() {
        let registry = combat_registry();
        let mut react = registry.build_react();
        let mut world = testing::world(&registry, HOST);
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let (hero, reason) = (AvatarId(HERO), ActionReasonType::ADD_AVATAR);
        obtain(&mut world, player, hero, reason, AddNotify::Skip);
        let avatar = by_id(&world, player, hero).unwrap();
        settled(&mut world, &registry, &mut react);

        add_exp(&mut world, avatar, 1000);

        let max_hp = settled(&mut world, &registry, &mut react)
            .into_iter()
            .find_map(|packet| match packet {
                Packet::AvatarFightPropUpdateNotify(update) => {
                    update.fight_prop_map.get(&FightProp::MaxHp.code()).copied()
                }
                _ => None,
            });

        assert_eq!(max_hp, Some(HERO_LEVEL_2_HP));
    }

    /// Sends the skin request.
    ///
    /// The equip change follows its response, if one comes within a second.
    async fn equip_change_after_skin(
        coop: &mut Coop,
        guid: Guid,
        skin: WeaponSkinId,
    ) -> Option<AvatarEquipChangeNotify> {
        let req = AvatarChangeWeaponSkinReq {
            avatar_guid_list: vec![guid.0],
            weapon_skin_id: skin.0,
            ..AvatarChangeWeaponSkinReq::default()
        };

        coop.gate(SESSION).send_packet(SESSION, req.into(), 10);

        let gate = coop.gate(SESSION);
        let response = async {
            loop {
                let Sent::Packet(_, packet, _) = gate.next_sent().await else {
                    continue;
                };

                match packet {
                    Packet::AvatarChangeWeaponSkinRsp(rsp) => break rsp.retcode,
                    Packet::AvatarEquipChangeNotify(_) => {
                        panic!("equip change before the response")
                    }
                    _ => {}
                }
            }
        };

        let retcode = tokio::time::timeout(Duration::from_secs(5), response).await;
        assert_eq!(retcode.expect("no skin response"), Retcode::SUCC.0);

        let change = async {
            loop {
                if let Sent::Packet(_, Packet::AvatarEquipChangeNotify(notify), _) =
                    gate.next_sent().await
                {
                    return *notify;
                }
            }
        };

        tokio::time::timeout(Duration::from_secs(1), change)
            .await
            .ok()
    }

    #[tokio::test(start_paused = true)]
    async fn a_worn_skin_respawns_the_field_weapon_after_the_response_and_not_off_the_field() {
        let mut coop = Coop::start().await;
        coop.born(SESSION, HOST).await;
        let (guid, old_weapon) = coop
            .on(HOST, |world| {
                let player = world.resource::<PlayerIndex>().get(HOST).unwrap();
                unlock_weapon_skins(world, player, &[SWORD_SKIN]);
                let avatar = by_id(world, player, AvatarId(HERO)).unwrap();
                let weapon = world.get::<OnField>(avatar).unwrap().weapon_id;
                (world.get::<ObjectGuid>(avatar).unwrap().0, weapon.raw())
            })
            .await;

        let change = equip_change_after_skin(&mut coop, guid, SWORD_SKIN).await;
        let weapon = change.expect("an equip change").weapon.unwrap();
        assert_eq!(weapon.weapon_skin_id, SWORD_SKIN.0);
        assert_ne!(weapon.entity_id, old_weapon);

        coop.on(HOST, |world| {
            let player = world.resource::<PlayerIndex>().get(HOST).unwrap();
            let avatar = by_id(world, player, AvatarId(HERO)).unwrap();
            world.entity_mut(avatar).remove::<OnField>();
        })
        .await;
        let off_field = equip_change_after_skin(&mut coop, guid, WeaponSkinId(0)).await;
        assert_eq!(off_field, None);
    }
}
