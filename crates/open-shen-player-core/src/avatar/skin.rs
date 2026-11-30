//! 7.2 trace effects and weapon skins, recovered from the 7.2 data and client.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AvatarChangeTraceEffectReq, AvatarChangeTraceEffectRsp, AvatarChangeWeaponSkinReq,
    AvatarChangeWeaponSkinRsp, AvatarGainTraceEffectNotify, AvatarWeaponSkinDataNotify, Retcode,
    WeaponSkinInfo,
};
use open_shen_types::{Guid, ItemId};

use super::{CostumeId, FlycloakId, by_guid, info};
use crate::event::{PlayerEventKind, emit_player};

/// A trace effect, the `itemId` of its `AvatarTraceEffectExcelConfigData` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TraceEffectId(pub u32);

/// The `weaponSkinId` of an `AvatarWeaponSkinExcelConfigData` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WeaponSkinId(pub u32);

/// A photograph pose, the `fetterId` of its `PhotographPosenameExcelConfigData` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PhotographPoseId(pub u32);

/// Player entity: the cosmetics the player owns.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Wardrobe {
    pub costumes: BTreeSet<CostumeId>,
    pub trace_effects: BTreeSet<TraceEffectId>,
    pub weapon_skins: BTreeSet<WeaponSkinId>,
    /// Gained ones; the default glider is owned without being listed.
    pub flycloaks: BTreeSet<FlycloakId>,
    pub photograph_poses: BTreeSet<PhotographPoseId>,
}

/// Avatar entity: the cosmetics it wears.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AvatarFashion {
    /// `None` wears the default outfit.
    pub costume: Option<CostumeId>,
    pub trace_effect: Option<TraceEffectId>,
    pub weapon_skin: Option<WeaponSkinId>,
    /// `None` wears the default glider.
    pub flycloak: Option<FlycloakId>,
}

/// Never expires: official 3.4 leaves the expiry unset; the 7.2 client keeps its low 32 bits.
const SKIN_NEVER_EXPIRES: u64 = 0;

/// Built only by `check_wear_skin`.
#[derive(Debug)]
pub struct SkinPlan {
    player: Entity,
    avatars: Vec<Entity>,
    skin: Option<WeaponSkinId>,
}

/// Built only by `check_trace`.
#[derive(Debug)]
pub struct TracePlan {
    avatar: Entity,
    trace: Option<TraceEffectId>,
}

/// `ITEM_USE_UNLOCK_AVATAR_TRACE`; false for an unknown or already owned trace effect.
pub fn unlock_trace_effect(world: &mut World, player: Entity, trace: TraceEffectId) -> bool {
    let data = world.resource::<GameData>().0.clone();
    if data.avatar().trace_effects.get(ItemId(trace.0)).is_none() {
        return false;
    }
    let mut player_entity = world.entity_mut(player);
    let mut wardrobe = player_entity.entry::<Wardrobe>().or_default().into_mut();
    if !wardrobe.trace_effects.insert(trace) {
        return false;
    }

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let notify = AvatarGainTraceEffectNotify {
            trace_effect_id: trace.0,
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
    true
}

/// `None` takes the trace effect off; one the player lacks or made for another avatar is `FAIL`.
pub fn check_trace(
    world: &World,
    player: Entity,
    guid: Guid,
    trace: Option<TraceEffectId>,
) -> Result<TracePlan, Retcode> {
    let avatar = by_guid(world, player, guid).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    let Some(trace) = trace else {
        return Ok(TracePlan { avatar, trace });
    };
    let owned = world
        .get::<Wardrobe>(player)
        .is_some_and(|wardrobe| wardrobe.trace_effects.contains(&trace));
    let data = &world.resource::<GameData>().0;
    let row = data.avatar().trace_effects.get(ItemId(trace.0));
    let avatar_id = world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id);
    if !owned || row.map(|row| row.avatar_id) != avatar_id {
        return Err(Retcode::FAIL);
    }

    Ok(TracePlan {
        avatar,
        trace: Some(trace),
    })
}

pub fn set_trace(world: &mut World, plan: TracePlan) {
    let TracePlan { avatar, trace } = plan;
    let mut fashion = world
        .get::<AvatarFashion>(avatar)
        .copied()
        .unwrap_or_default();
    fashion.trace_effect = trace;
    world.entity_mut(avatar).insert(fashion);
    info::write_scene_info(world, avatar);
}

pub(crate) fn on_avatar_change_trace_effect(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarChangeTraceEffectReq,
) -> AvatarChangeTraceEffectRsp {
    let trace = (req.trace_effect_id != 0).then_some(TraceEffectId(req.trace_effect_id));
    let retcode = match check_trace(world, ctx.player, Guid(req.avatar_guid), trace) {
        Ok(plan) => {
            set_trace(world, plan);
            Retcode::SUCC
        }
        Err(retcode) => retcode,
    };
    AvatarChangeTraceEffectRsp {
        retcode: retcode.0,
        avatar_guid: req.avatar_guid,
        trace_effect_id: req.trace_effect_id,
        ..Default::default()
    }
}

/// `ITEM_USE_ADD_WEAPON_SKIN`; skins the pack lacks are skipped, true when one was new.
pub fn unlock_weapon_skins(world: &mut World, player: Entity, skins: &[WeaponSkinId]) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let mut player_entity = world.entity_mut(player);
    let mut wardrobe = player_entity.entry::<Wardrobe>().or_default().into_mut();
    let mut added = false;
    for skin in skins {
        if data.avatar().weapon_skins.contains(skin.0) {
            added |= wardrobe.weapon_skins.insert(*skin);
        }
    }
    if !added {
        return false;
    }

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let notify = weapon_skin_data(world, player);
        send(world, Recipient::Player(uid), notify);
    }
    true
}

/// `None` takes the skin off every avatar named.
pub fn check_wear_skin(
    world: &World,
    player: Entity,
    avatars: &[Guid],
    skin: Option<WeaponSkinId>,
) -> Result<SkinPlan, Retcode> {
    if avatars.is_empty() {
        return Err(Retcode::FAIL);
    }
    let mut entities = Vec::with_capacity(avatars.len());
    for &guid in avatars {
        entities.push(by_guid(world, player, guid).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?);
    }
    let Some(skin) = skin else {
        return Ok(SkinPlan {
            player,
            avatars: entities,
            skin,
        });
    };

    let owned = world
        .get::<Wardrobe>(player)
        .is_some_and(|wardrobe| wardrobe.weapon_skins.contains(&skin));
    let data = &world.resource::<GameData>().0;
    let row = data
        .avatar()
        .weapon_skins
        .get(skin.0)
        .filter(|_| owned)
        .ok_or(Retcode::FAIL)?;
    for &avatar in &entities {
        let weapon_type = world
            .get::<Avatar>(avatar)
            .and_then(|avatar| data.avatar().avatars.get(avatar.avatar_id))
            .map(|avatar| avatar.weapon_type);
        if weapon_type != Some(row.weapon_type) {
            return Err(Retcode::AVATAR_CAN_NOT_USE);
        }
    }

    Ok(SkinPlan {
        player,
        avatars: entities,
        skin: Some(skin),
    })
}

/// Sets the skin, then sends `AvatarWeaponSkinDataNotify`, which goes before the response.
pub fn wear_skin(world: &mut World, plan: SkinPlan) {
    let SkinPlan {
        player,
        avatars,
        skin,
    } = plan;
    for avatar in avatars {
        let mut fashion = world
            .get::<AvatarFashion>(avatar)
            .copied()
            .unwrap_or_default();
        fashion.weapon_skin = skin;
        world.entity_mut(avatar).insert(fashion);
        info::write_scene_info(world, avatar);
    }

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let notify = weapon_skin_data(world, player);
        send(world, Recipient::Player(uid), notify);
    }
}

/// Every owned skin in id order with its wearers in guid order; the record list names them all.
pub(crate) fn weapon_skin_data(world: &World, player: Entity) -> AvatarWeaponSkinDataNotify {
    let owned: Vec<WeaponSkinId> = world
        .get::<Wardrobe>(player)
        .map(|wardrobe| wardrobe.weapon_skins.iter().copied().collect())
        .unwrap_or_default();
    let mut wearers: BTreeMap<WeaponSkinId, Vec<u64>> = BTreeMap::new();
    for avatar in super::avatars(world, player) {
        let skin = world
            .get::<AvatarFashion>(avatar)
            .and_then(|fashion| fashion.weapon_skin);
        if let (Some(skin), Some(guid)) = (skin, world.get::<ObjectGuid>(avatar)) {
            wearers.entry(skin).or_default().push(guid.0.0);
        }
    }

    let mut infos = Vec::with_capacity(owned.len());
    for skin in &owned {
        let mut equipped = wearers.remove(skin).unwrap_or_default();
        equipped.sort_unstable();
        infos.push(WeaponSkinInfo {
            weapon_skin_id: skin.0,
            equipped_avatar_guid_list: equipped,
            expire_time: SKIN_NEVER_EXPIRES,
            ..Default::default()
        });
    }
    AvatarWeaponSkinDataNotify {
        weapon_skin_info_list: infos,
        record_weapon_skin_id_list: owned.iter().map(|skin| skin.0).collect(),
        ..Default::default()
    }
}

pub(crate) fn on_avatar_change_weapon_skin(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarChangeWeaponSkinReq,
) -> AvatarChangeWeaponSkinRsp {
    let mut guids: Vec<Guid> = Vec::with_capacity(req.avatar_guid_list.len());
    for guid in req.avatar_guid_list.iter().copied().map(Guid) {
        if !guids.contains(&guid) {
            guids.push(guid);
        }
    }
    let skin = (req.weapon_skin_id != 0).then_some(WeaponSkinId(req.weapon_skin_id));
    let retcode = match check_wear_skin(world, ctx.player, &guids, skin) {
        Ok(plan) => {
            wear_skin(world, plan);
            for &guid in &guids {
                let changed = PlayerEventKind::WeaponSkinChanged { guid };
                emit_player(world, ctx.player, changed);
            }
            Retcode::SUCC
        }
        Err(retcode) => retcode,
    };
    AvatarChangeWeaponSkinRsp {
        retcode: retcode.0,
        avatar_guid_list: req.avatar_guid_list,
        weapon_skin_id: req.weapon_skin_id,
        ..Default::default()
    }
}

pub(crate) fn worn_weapon_skin(world: &World, avatar: Entity) -> u32 {
    world
        .get::<AvatarFashion>(avatar)
        .and_then(|fashion| fashion.weapon_skin)
        .map_or(0, |skin| skin.0)
}

pub(crate) fn owned_trace_effects(world: &World, player: Entity) -> Vec<u32> {
    world
        .get::<Wardrobe>(player)
        .into_iter()
        .flat_map(|wardrobe| &wardrobe.trace_effects)
        .map(|trace| trace.0)
        .collect()
}

pub(crate) fn worn_trace_effect(world: &World, avatar: Entity) -> u32 {
    world
        .get::<AvatarFashion>(avatar)
        .and_then(|fashion| fashion.trace_effect)
        .map_or(0, |trace| trace.0)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::avatar::{AddNotify, ObtainOutcome, avatar_data_notify, avatar_info, by_id, obtain};
    use crate::basic::testing::{
        AETHER, AETHER_TRACE, BOW_SKIN, Harness, OTHER_AVATAR, OTHER_TRACE, SWORD_SKIN,
    };

    fn with_avatar() -> (Harness, Entity, Guid) {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let ObtainOutcome::Created { guid } = outcome else {
            panic!("no avatar: {outcome:?}");
        };
        harness.sent();
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        (harness, avatar, guid)
    }

    #[test]
    fn unlocking_a_trace_effect_adds_it_to_the_wardrobe() {
        let (mut harness, _, _) = with_avatar();
        let player = harness.player;

        assert!(unlock_trace_effect(&mut harness.world, player, OTHER_TRACE));
        assert!(!unlock_trace_effect(
            &mut harness.world,
            player,
            OTHER_TRACE
        ));
        assert!(!unlock_trace_effect(
            &mut harness.world,
            player,
            TraceEffectId(1)
        ));

        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::AvatarGainTraceEffectNotify]);
        let gain = AvatarGainTraceEffectNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(gain.trace_effect_id, OTHER_TRACE.0);
        let data = avatar_data_notify(&harness.world, player);
        assert_eq!(data.owned_trails_list, [OTHER_TRACE.0]);
    }

    #[test]
    fn a_trace_effect_goes_only_on_its_avatar() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_trace_effect(&mut harness.world, player, OTHER_TRACE);
        unlock_trace_effect(&mut harness.world, player, AETHER_TRACE);
        let world = &harness.world;

        let foreign = check_trace(world, player, guid, Some(AETHER_TRACE));
        assert_eq!(foreign.unwrap_err(), Retcode::FAIL);
        let unowned = check_trace(world, player, guid, Some(TraceEffectId(1)));
        assert_eq!(unowned.unwrap_err(), Retcode::FAIL);
        let plan = check_trace(world, player, guid, Some(OTHER_TRACE)).unwrap();
        set_trace(&mut harness.world, plan);

        let info = avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(info.trace_effect_id, OTHER_TRACE.0);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.trace_effect_id, OTHER_TRACE.0);
    }

    #[test]
    fn a_trace_effect_the_player_lacks_is_refused() {
        let (harness, _, guid) = with_avatar();

        let unowned = check_trace(&harness.world, harness.player, guid, Some(OTHER_TRACE));

        assert_eq!(unowned.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn trace_effect_zero_takes_it_off() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_trace_effect(&mut harness.world, player, OTHER_TRACE);
        let plan = check_trace(&harness.world, player, guid, Some(OTHER_TRACE)).unwrap();
        set_trace(&mut harness.world, plan);
        let ctx = harness.ctx();

        let req = AvatarChangeTraceEffectReq {
            avatar_guid: guid.0,
            trace_effect_id: 0,
            ..Default::default()
        };
        let rsp = on_avatar_change_trace_effect(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.avatar_guid, rsp.trace_effect_id), (guid.0, 0));
        assert_eq!(worn_trace_effect(&harness.world, avatar), 0);
    }

    #[test]
    fn the_trace_handler_answers_can_not_find_avatar_for_an_unknown_guid() {
        let (mut harness, _, guid) = with_avatar();
        let ctx = harness.ctx();
        let req = AvatarChangeTraceEffectReq {
            avatar_guid: guid.0 + 99,
            trace_effect_id: OTHER_TRACE.0,
            ..Default::default()
        };

        let rsp = on_avatar_change_trace_effect(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::CAN_NOT_FIND_AVATAR.0);
        assert_eq!(rsp.trace_effect_id, OTHER_TRACE.0);
    }

    fn with_two_avatars() -> (Harness, [(Entity, Guid); 2]) {
        let (mut harness, other, other_guid) = with_avatar();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(&mut harness.world, player, AETHER, reason, AddNotify::Skip);
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let aether_guid = harness.world.get::<ObjectGuid>(aether).unwrap().0;
        harness.sent();
        (harness, [(other, other_guid), (aether, aether_guid)])
    }

    fn worn(harness: &Harness, avatar: Entity) -> Option<WeaponSkinId> {
        harness
            .world
            .get::<AvatarFashion>(avatar)
            .and_then(|fashion| fashion.weapon_skin)
    }

    #[test]
    fn unlocking_weapon_skins_keeps_known_ones_and_notifies_once() {
        let (mut harness, _, _) = with_avatar();
        let player = harness.player;
        let skins = [SWORD_SKIN, WeaponSkinId(1), BOW_SKIN];

        assert!(unlock_weapon_skins(&mut harness.world, player, &skins));
        assert!(!unlock_weapon_skins(
            &mut harness.world,
            player,
            &[SWORD_SKIN]
        ));

        let wardrobe = harness.world.get::<Wardrobe>(player).unwrap();
        let owned: Vec<_> = wardrobe.weapon_skins.iter().copied().collect();
        assert_eq!(owned, [SWORD_SKIN, BOW_SKIN]);
        let kinds: Vec<_> = harness.sent().iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::AvatarWeaponSkinDataNotify]);
    }

    #[test]
    fn a_weapon_skin_goes_only_on_its_weapon_type() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_weapon_skins(&mut harness.world, player, &[SWORD_SKIN, BOW_SKIN]);

        let bow = check_wear_skin(&harness.world, player, &[guid], Some(BOW_SKIN));
        assert_eq!(bow.unwrap_err(), Retcode::AVATAR_CAN_NOT_USE);
        let plan = check_wear_skin(&harness.world, player, &[guid], Some(SWORD_SKIN)).unwrap();
        wear_skin(&mut harness.world, plan);

        assert_eq!(worn(&harness, avatar), Some(SWORD_SKIN));
        let info = avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(info.weapon_skin_id, SWORD_SKIN.0);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.weapon_skin_id, SWORD_SKIN.0);
    }

    #[test]
    fn the_worn_skin_rides_on_the_scene_weapon_until_taken_off() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_weapon_skins(&mut harness.world, player, &[SWORD_SKIN]);
        let plan = check_wear_skin(&harness.world, player, &[guid], Some(SWORD_SKIN)).unwrap();
        wear_skin(&mut harness.world, plan);

        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.weapon.as_ref().unwrap().weapon_skin_id, SWORD_SKIN.0);
        let weapon = info::scene_weapon(&harness.world, avatar).unwrap();
        assert_eq!(weapon.weapon_skin_id, SWORD_SKIN.0);

        let plan = check_wear_skin(&harness.world, player, &[guid], None).unwrap();
        wear_skin(&mut harness.world, plan);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.weapon.as_ref().unwrap().weapon_skin_id, 0);
    }

    #[test]
    fn a_skin_the_player_lacks_is_fail() {
        let (harness, _, guid) = with_avatar();
        let world = &harness.world;

        let unowned = check_wear_skin(world, harness.player, &[guid], Some(SWORD_SKIN));
        assert_eq!(unowned.unwrap_err(), Retcode::FAIL);
        let unknown = check_wear_skin(world, harness.player, &[guid], Some(WeaponSkinId(1)));
        assert_eq!(unknown.unwrap_err(), Retcode::FAIL);
        let nobody = check_wear_skin(world, harness.player, &[], None);
        assert_eq!(nobody.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn an_unknown_avatar_is_can_not_find_avatar() {
        let (mut harness, _, guid) = with_avatar();
        let player = harness.player;
        unlock_weapon_skins(&mut harness.world, player, &[SWORD_SKIN]);
        let stranger = Guid(guid.0 + 99);

        let refused = check_wear_skin(&harness.world, player, &[guid, stranger], Some(SWORD_SKIN));

        assert_eq!(refused.unwrap_err(), Retcode::CAN_NOT_FIND_AVATAR);
    }

    #[test]
    fn one_skin_is_worn_by_several_avatars() {
        let (mut harness, [(other, other_guid), (aether, aether_guid)]) = with_two_avatars();
        let player = harness.player;
        unlock_weapon_skins(&mut harness.world, player, &[SWORD_SKIN]);
        let guids = [other_guid, aether_guid];

        let plan = check_wear_skin(&harness.world, player, &guids, Some(SWORD_SKIN)).unwrap();
        wear_skin(&mut harness.world, plan);

        assert_eq!(worn(&harness, other), Some(SWORD_SKIN));
        assert_eq!(worn(&harness, aether), Some(SWORD_SKIN));
    }

    #[test]
    fn skin_id_zero_takes_the_skin_off() {
        let (mut harness, [(other, other_guid), (aether, aether_guid)]) = with_two_avatars();
        let player = harness.player;
        unlock_weapon_skins(&mut harness.world, player, &[SWORD_SKIN]);
        let guids = [other_guid, aether_guid];
        let plan = check_wear_skin(&harness.world, player, &guids, Some(SWORD_SKIN)).unwrap();
        wear_skin(&mut harness.world, plan);
        let ctx = harness.ctx();

        let req = AvatarChangeWeaponSkinReq {
            avatar_guid_list: vec![other_guid.0],
            weapon_skin_id: 0,
            ..Default::default()
        };
        let rsp = on_avatar_change_weapon_skin(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(worn(&harness, other), None);
        assert_eq!(worn(&harness, aether), Some(SWORD_SKIN));
        assert_eq!(worn_weapon_skin(&harness.world, other), 0);
    }

    #[test]
    fn the_weapon_skin_data_lists_each_skin_with_its_wearers_and_no_expiry() {
        let (mut harness, [(_, other_guid), (_, aether_guid)]) = with_two_avatars();
        let player = harness.player;
        unlock_weapon_skins(&mut harness.world, player, &[BOW_SKIN, SWORD_SKIN]);
        let guids = [aether_guid, other_guid];
        let plan = check_wear_skin(&harness.world, player, &guids, Some(SWORD_SKIN)).unwrap();
        wear_skin(&mut harness.world, plan);

        let data = weapon_skin_data(&harness.world, player);

        assert_eq!(data.record_weapon_skin_id_list, [SWORD_SKIN.0, BOW_SKIN.0]);
        let infos: Vec<_> = data
            .weapon_skin_info_list
            .iter()
            .map(|info| {
                let wearers = info.equipped_avatar_guid_list.clone();
                (info.weapon_skin_id, wearers, info.expire_time)
            })
            .collect();
        let mut wearers = vec![other_guid.0, aether_guid.0];
        wearers.sort_unstable();
        assert_eq!(
            infos,
            [(SWORD_SKIN.0, wearers, 0), (BOW_SKIN.0, Vec::new(), 0)]
        );
    }

    #[test]
    fn the_skin_handler_sends_the_skin_data_before_the_response() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_weapon_skins(&mut harness.world, player, &[SWORD_SKIN]);
        harness.sent();
        let ctx = harness.ctx();
        let req = AvatarChangeWeaponSkinReq {
            avatar_guid_list: vec![guid.0],
            weapon_skin_id: SWORD_SKIN.0,
            ..Default::default()
        };

        let rsp = on_avatar_change_weapon_skin(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.avatar_guid_list, [guid.0]);
        assert_eq!(rsp.weapon_skin_id, SWORD_SKIN.0);
        assert_eq!(worn(&harness, avatar), Some(SWORD_SKIN));
        let sent = harness.sent();
        let data = AvatarWeaponSkinDataNotify::try_from(sent.last().unwrap().clone()).unwrap();
        assert_eq!(
            data.weapon_skin_info_list[0].equipped_avatar_guid_list,
            [guid.0]
        );

        let req = AvatarChangeWeaponSkinReq {
            avatar_guid_list: vec![guid.0],
            weapon_skin_id: BOW_SKIN.0,
            ..Default::default()
        };
        let refused = on_avatar_change_weapon_skin(&mut harness.world, &ctx, req);
        assert_eq!(refused.retcode, Retcode::FAIL.0);
        assert_eq!(refused.weapon_skin_id, BOW_SKIN.0);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_worn_skin_tells_the_world_once_per_avatar_and_a_refusal_not_at_all() {
        let (mut harness, [(_, first), (_, second)]) = with_two_avatars();
        let player = harness.player;
        unlock_weapon_skins(&mut harness.world, player, &[SWORD_SKIN]);
        let ctx = harness.ctx();
        let req = |skin: WeaponSkinId| AvatarChangeWeaponSkinReq {
            avatar_guid_list: vec![first.0, second.0, first.0],
            weapon_skin_id: skin.0,
            ..Default::default()
        };

        on_avatar_change_weapon_skin(&mut harness.world, &ctx, req(BOW_SKIN));
        on_avatar_change_weapon_skin(&mut harness.world, &ctx, req(SWORD_SKIN));
        harness.settle();

        let changed: Vec<_> = harness
            .events()
            .into_iter()
            .filter(|kind| matches!(kind, PlayerEventKind::WeaponSkinChanged { .. }))
            .collect();
        let expected = [first, second].map(|guid| PlayerEventKind::WeaponSkinChanged { guid });
        assert_eq!(changed, expected);
    }
}
