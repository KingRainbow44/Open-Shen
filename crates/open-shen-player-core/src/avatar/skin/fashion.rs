//! Costumes and wind gliders: owning, wearing and the defaults.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AvatarChangeCostumeReq, AvatarChangeCostumeRsp, AvatarFlycloakChangeNotify,
    AvatarGainCostumeNotify, AvatarGainFlycloakNotify, AvatarWearFlycloakReq,
    AvatarWearFlycloakRsp, BeyondDelCostumeSetReq, BeyondDelCostumeSetRsp,
    BeyondRenameCostumeSetReq, BeyondRenameCostumeSetRsp, Retcode,
};
use open_shen_resources::{ExclusiveRuleType, ProfilePictureUnlockType};
use open_shen_types::{AvatarId, Guid};
use tracing::warn;

use crate::avatar::{AvatarFashion, Wardrobe, by_guid, by_id, info};
use crate::basic::LoginPlatform;
use crate::basic::open_state::OpenStateId;
use crate::basic::profile;
use crate::event::{PlayerEventKind, emit_player};
use crate::team::facts::WorldFacts;

const OPEN_STATE_AVATAR_FASHION: OpenStateId = OpenStateId(54);

/// The `skinId` of an `AvatarCostumeExcelConfigData` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CostumeId(pub u32);

/// A wind glider, the id of an `AvatarFlycloakExcelConfigData` row and of its material.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FlycloakId(pub u32);

/// Worn until another is chosen, owned by every player.
const DEFAULT_FLYCLOAK: FlycloakId = FlycloakId(140_001);

/// Built only by `check_change_costume`.
#[derive(Debug)]
pub struct CostumePlan {
    player: Entity,
    avatar: Entity,
    costume: Option<CostumeId>,
}

/// False for an unknown or owned costume, else `AvatarGainCostumeNotify`.
pub fn unlock_costume(world: &mut World, player: Entity, costume: CostumeId) -> bool {
    if !own_costume(world, player, costume) {
        return false;
    }

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let notify = AvatarGainCostumeNotify { costume_id: costume.0, ..Default::default() };
        send(world, Recipient::Player(uid), notify);
    }

    true
}

/// Fresh logins drop the notify, the burst lists them.
pub(in crate::avatar) fn unlock_default_costumes(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    for row in data.avatar().costumes.iter() {
        if row.is_default_unlock {
            unlock_costume(world, player, CostumeId(row.skin_id));
        }
    }
}

/// Adds it to the wardrobe with its 7.2 `ByCostume` pictures, false when unknown or owned.
fn own_costume(world: &mut World, player: Entity, costume: CostumeId) -> bool {
    let data = world.resource::<GameData>().0.clone();
    if !data.avatar().costumes.contains(costume.0) {
        warn!("costume {} is not in the pack; not unlocked", costume.0);
        return false;
    }

    let owned = world
        .get::<Wardrobe>(player)
        .is_some_and(|wardrobe| wardrobe.costumes.contains(&costume));
    if owned {
        return false;
    }

    let mut player_entity = world.entity_mut(player);
    let mut wardrobe = player_entity.entry::<Wardrobe>().or_default().into_mut();
    wardrobe.costumes.insert(costume);

    let by_costume = ProfilePictureUnlockType::ByCostume;
    profile::unlock_pictures(world, player, by_costume, costume.0);

    true
}

/// `None` wears the default outfit and skips the costume checks.
pub fn check_change_costume(
    world: &World,
    player: Entity,
    guid: Guid,
    costume: Option<CostumeId>,
) -> Result<CostumePlan, Retcode> {
    if WorldFacts::of(world, player).in_dungeon {
        return Err(Retcode::IS_IN_DUNGEON);
    }

    let current = world.get::<ActiveTeam>(player).map(|team| team.current);
    if current.is_some_and(|avatar| info::in_combat(world, avatar)) {
        return Err(Retcode::AVATAR_IN_COMBAT);
    }

    let avatar = by_guid(world, player, guid).ok_or(Retcode::AVATAR_ID_ERROR)?;
    if !crate::basic::is_open(world, player, OPEN_STATE_AVATAR_FASHION) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    match costume {
        Some(costume) => owned_costume(world, player, avatar, costume),
        None => Ok(CostumePlan { player, avatar, costume }),
    }
}

/// A costume the player owns, on the avatar it is made for.
fn owned_costume(
    world: &World,
    player: Entity,
    avatar: Entity,
    costume: CostumeId,
) -> Result<CostumePlan, Retcode> {
    let data = &world.resource::<GameData>().0;
    let row = data
        .avatar()
        .costumes
        .get(costume.0)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let owned = world
        .get::<Wardrobe>(player)
        .is_some_and(|wardrobe| wardrobe.costumes.contains(&costume));
    if !owned {
        return Err(Retcode::NOT_HAS_COSTUME);
    }

    let avatar_id = world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id);
    if avatar_id != Some(row.character_id) {
        return Err(Retcode::COSTUME_AVATAR_ERROR);
    }

    Ok(CostumePlan { player, avatar, costume: Some(costume) })
}

/// A quest dresses an avatar, in a domain and in a fight too.
pub fn wear_by_quest(
    world: &mut World,
    player: Entity,
    avatar_id: AvatarId,
    costume: CostumeId,
) -> Result<(), Retcode> {
    let avatar = by_id(world, player, avatar_id).ok_or(Retcode::AVATAR_ID_ERROR)?;
    let plan = owned_costume(world, player, avatar, costume)?;
    change_costume(world, plan);

    if let Some(guid) = world.get::<ObjectGuid>(avatar).map(|guid| guid.0) {
        emit_player(world, player, PlayerEventKind::CostumeChanged { guid });
    }

    Ok(())
}

/// World-scene shows it on the field.
///
/// A head image of this avatar follows it.
pub fn change_costume(world: &mut World, plan: CostumePlan) {
    let CostumePlan { player, avatar, costume } = plan;
    let mut fashion = world
        .get::<AvatarFashion>(avatar)
        .copied()
        .unwrap_or_default();
    if fashion.costume == costume {
        return;
    }

    fashion.costume = costume;
    world.entity_mut(avatar).insert(fashion);
    info::write_scene_info(world, avatar);
    if let Some(avatar_id) = world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id) {
        let costume_id = costume.map_or(0, |costume| costume.0);
        profile::follow_costume(world, player, avatar_id, costume_id);
    }
}

/// Not built: refused in a dungeon (158) and in combat (128), world-owned facts.
pub(crate) fn on_avatar_change_costume(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarChangeCostumeReq,
) -> AvatarChangeCostumeRsp {
    let costume = (req.costume_id != 0).then_some(CostumeId(req.costume_id));
    let retcode = match check_change_costume(world, ctx.player, Guid(req.avatar_guid), costume) {
        Ok(plan) => {
            change_costume(world, plan);
            let guid = Guid(req.avatar_guid);
            emit_player(world, ctx.player, PlayerEventKind::CostumeChanged { guid });

            Retcode::SUCC
        }
        Err(retcode) => retcode,
    };

    AvatarChangeCostumeRsp {
        retcode: retcode.0,
        avatar_guid: req.avatar_guid,
        costume_id: req.costume_id,
        ..Default::default()
    }
}

/// Built only by `check_wear_flycloak`.
#[derive(Debug)]
pub struct FlycloakPlan {
    avatars: Vec<Entity>,
    flycloak: FlycloakId,
}

/// False for an unknown or owned glider, else `AvatarGainFlycloakNotify`.
pub fn unlock_flycloak(world: &mut World, player: Entity, flycloak: FlycloakId) -> bool {
    let data = world.resource::<GameData>().0.clone();
    if !data.avatar().flycloaks.contains(flycloak.0) {
        warn!("flycloak {} is not in the pack; not unlocked", flycloak.0);
        return false;
    }

    if has_flycloak(world, player, flycloak) {
        return false;
    }

    let mut player_entity = world.entity_mut(player);
    let mut wardrobe = player_entity.entry::<Wardrobe>().or_default().into_mut();
    wardrobe.flycloaks.insert(flycloak);

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let notify = AvatarGainFlycloakNotify { flycloak_id: flycloak.0, ..Default::default() };
        send(world, Recipient::Player(uid), notify);
    }

    true
}

/// Checks a flycloak wear request, which lists the avatars in 7.2.
pub fn check_wear_flycloak(
    world: &World,
    player: Entity,
    guids: &[Guid],
    flycloak: FlycloakId,
) -> Result<FlycloakPlan, Retcode> {
    if !has_flycloak(world, player, flycloak) {
        return Err(Retcode::NOT_HAS_FLYCLOAK);
    }

    if !flycloak_usable(world, player, flycloak) {
        return Err(Retcode::FLYCLOAK_PLATFORM_TYPE_ERR);
    }

    let avatars = guids
        .iter()
        .map(|guid| by_guid(world, player, *guid).ok_or(Retcode::CAN_NOT_FIND_AVATAR))
        .collect::<Result<Vec<_>, _>>()?;
    if avatars.is_empty() {
        return Err(Retcode::CAN_NOT_FIND_AVATAR);
    }

    if !crate::basic::is_open(world, player, OPEN_STATE_AVATAR_FASHION) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    Ok(FlycloakPlan { avatars, flycloak })
}

/// Notifies the world for each avatar whose glider changed.
pub fn wear_flycloak(world: &mut World, plan: FlycloakPlan) {
    let FlycloakPlan { avatars, flycloak } = plan;
    for avatar in avatars {
        if worn_flycloak(world, avatar) == flycloak.0 {
            continue;
        }

        let mut fashion = world
            .get::<AvatarFashion>(avatar)
            .copied()
            .unwrap_or_default();
        fashion.flycloak = Some(flycloak);
        world.entity_mut(avatar).insert(fashion);
        info::write_scene_info(world, avatar);

        let Some(guid) = world.get::<ObjectGuid>(avatar).map(|guid| guid.0) else {
            continue;
        };

        let notify = AvatarFlycloakChangeNotify {
            flycloak_id: flycloak.0,
            avatar_guid: guid.0,
            avatar_guid_list: vec![guid.0],
            ..Default::default()
        };

        send(world, Recipient::World { except: None }, notify);
    }
}

pub(crate) fn on_avatar_wear_flycloak(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarWearFlycloakReq,
) -> AvatarWearFlycloakRsp {
    let guids: Vec<Guid> = match req.avatar_guid_list.as_slice() {
        [] => vec![Guid(req.avatar_guid)],
        list => list.iter().copied().map(Guid).collect(),
    };
    let flycloak = FlycloakId(req.flycloak_id);
    let retcode = match check_wear_flycloak(world, ctx.player, &guids, flycloak) {
        Ok(plan) => {
            wear_flycloak(world, plan);
            Retcode::SUCC
        }
        Err(retcode) => retcode,
    };

    AvatarWearFlycloakRsp {
        retcode: retcode.0,
        avatar_guid: req.avatar_guid,
        avatar_guid_list: req.avatar_guid_list,
        flycloak_id: req.flycloak_id,
        ..Default::default()
    }
}

/// A glider is usable on this login's platform.
fn flycloak_usable(world: &World, player: Entity, flycloak: FlycloakId) -> bool {
    let platform = world
        .get::<LoginPlatform>(player)
        .copied()
        .unwrap_or_default();
    let tables = world.resource::<GameData>().0.avatar();

    tables.exclusive_object_can_use(ExclusiveRuleType::Flycloak, flycloak.0, platform.0)
}

/// A glider this platform may not wear gives way, silently.
pub(in crate::avatar) fn take_off_exclusive_flycloaks(world: &mut World, player: Entity) {
    for avatar in crate::avatar::avatars(world, player) {
        let worn = FlycloakId(worn_flycloak(world, avatar));
        if flycloak_usable(world, player, worn) {
            continue;
        }

        let mut fashion = world
            .get::<AvatarFashion>(avatar)
            .copied()
            .unwrap_or_default();
        fashion.flycloak = Some(DEFAULT_FLYCLOAK);
        world.entity_mut(avatar).insert(fashion);
        info::write_scene_info(world, avatar);
    }
}

/// Login puts the default glider in the owned set.
fn has_flycloak(world: &World, player: Entity, flycloak: FlycloakId) -> bool {
    flycloak == DEFAULT_FLYCLOAK
        || world
            .get::<Wardrobe>(player)
            .is_some_and(|wardrobe| wardrobe.flycloaks.contains(&flycloak))
}

pub(crate) fn owned_flycloaks(world: &World, player: Entity) -> Vec<u32> {
    let gained = world
        .get::<Wardrobe>(player)
        .into_iter()
        .flat_map(|wardrobe| &wardrobe.flycloaks)
        .copied();
    let owned: BTreeSet<FlycloakId> = gained.chain([DEFAULT_FLYCLOAK]).collect();

    owned.into_iter().map(|flycloak| flycloak.0).collect()
}

pub(crate) fn worn_flycloak(world: &World, avatar: Entity) -> u32 {
    world
        .get::<AvatarFashion>(avatar)
        .and_then(|fashion| fashion.flycloak)
        .unwrap_or(DEFAULT_FLYCLOAK)
        .0
}

pub(crate) fn owned_costumes(world: &World, player: Entity) -> Vec<u32> {
    world
        .get::<Wardrobe>(player)
        .into_iter()
        .flat_map(|wardrobe| &wardrobe.costumes)
        .map(|costume| costume.0)
        .collect()
}

/// 0 for the default outfit.
pub(crate) fn worn_costume(world: &World, avatar: Entity) -> u32 {
    world
        .get::<AvatarFashion>(avatar)
        .and_then(|fashion| fashion.costume)
        .map_or(0, |costume| costume.0)
}

/// Refuses the delete: Beyond costume sets aren't built.
pub(crate) fn on_beyond_del_costume_set(
    _: &mut World,
    _: &HandlerCtx,
    req: BeyondDelCostumeSetReq,
) -> BeyondDelCostumeSetRsp {
    BeyondDelCostumeSetRsp {
        retcode: Retcode::FEATURE_CLOSED.0,
        avatar_guid: req.avatar_guid,
        costume_set_index: req.costume_set_index,
        ..BeyondDelCostumeSetRsp::default()
    }
}

/// Refuses the rename: Beyond costume sets aren't built.
pub(crate) fn on_beyond_rename_costume_set(
    _: &mut World,
    _: &HandlerCtx,
    req: BeyondRenameCostumeSetReq,
) -> BeyondRenameCostumeSetRsp {
    BeyondRenameCostumeSetRsp {
        retcode: Retcode::FEATURE_CLOSED.0,
        avatar_guid: req.avatar_guid,
        costume_set_index: req.costume_set_index,
        ..BeyondRenameCostumeSetRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::ActionReasonType;
    use open_shen_types::SkillId;

    use super::*;
    use crate::avatar::{
        AddNotify, ObtainOutcome, WorldAvatarView, avatar_data_notify, avatar_info, by_id, obtain,
    };
    use crate::basic::profile::Profile;
    use crate::basic::testing::{
        AETHER, AETHER_COSTUME, COSTUME_PICTURE, Harness, OTHER_AVATAR, OTHER_COSTUME,
        OTHER_DEFAULT_COSTUME, OTHER_PICTURE, PC_PLATFORM, PS5_PLATFORM, PSN_GLIDER, STARLIT,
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
    fn unlocking_a_costume_owns_it_unlocks_its_picture_and_notifies_once() {
        let (mut harness, _, _) = with_avatar();
        let player = harness.player;

        assert!(unlock_costume(&mut harness.world, player, OTHER_COSTUME));
        assert!(!unlock_costume(&mut harness.world, player, OTHER_COSTUME));
        assert!(!unlock_costume(&mut harness.world, player, CostumeId(1)));

        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::AvatarGainCostumeNotify]);
        let gain = AvatarGainCostumeNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(gain.costume_id, OTHER_COSTUME.0);
        let data = avatar_data_notify(&harness.world, player);
        assert!(data.owned_costume_list.contains(&OTHER_COSTUME.0));
        let profile = harness.world.get::<Profile>(player).unwrap();
        assert!(profile.pictures.contains(&COSTUME_PICTURE));
    }

    #[test]
    fn the_default_unlock_costumes_are_owned_from_login_and_notified_once() {
        let mut harness = Harness::spawned();
        harness.login();
        let player = harness.player;

        assert_eq!(owned_costumes(&harness.world, player), [AETHER_COSTUME.0]);
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::AvatarGainCostumeNotify]);
        let gain = AvatarGainCostumeNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(gain.costume_id, AETHER_COSTUME.0);

        harness.login();
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_login_with_every_default_costume_owned_leaves_the_wardrobe_unchanged() {
        let mut harness = Harness::spawned();
        harness.login();
        harness.world.clear_trackers();

        harness.login();

        let player = harness.player;
        let wardrobe = harness.world.entity(player).get_ref::<Wardrobe>().unwrap();
        assert!(!wardrobe.is_changed());
    }

    #[test]
    fn a_costume_goes_only_on_its_owned_avatar() {
        let (mut harness, _, guid) = with_avatar();
        let player = harness.player;
        let world = &harness.world;

        let unowned = check_change_costume(world, player, guid, Some(OTHER_COSTUME));
        assert_eq!(unowned.unwrap_err(), Retcode::NOT_HAS_COSTUME);
        let unknown = check_change_costume(world, player, guid, Some(CostumeId(1)));
        assert_eq!(unknown.unwrap_err(), Retcode::NOT_FOUND_CONFIG);
        let stranger = check_change_costume(world, player, Guid(9), Some(OTHER_COSTUME));
        assert_eq!(stranger.unwrap_err(), Retcode::AVATAR_ID_ERROR);

        unlock_costume(&mut harness.world, player, AETHER_COSTUME);
        let foreign = check_change_costume(&harness.world, player, guid, Some(AETHER_COSTUME));
        assert_eq!(foreign.unwrap_err(), Retcode::COSTUME_AVATAR_ERROR);
    }

    #[test]
    fn a_quest_dresses_an_avatar_in_a_dungeon_but_only_in_a_costume_owned() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        let in_dungeon = WorldFacts { in_dungeon: true, ..WorldFacts::default() };
        harness.world.entity_mut(player).insert(in_dungeon);
        let dress = |world: &mut World| wear_by_quest(world, player, OTHER_AVATAR, OTHER_COSTUME);

        let unowned = dress(&mut harness.world);
        unlock_costume(&mut harness.world, player, OTHER_COSTUME);
        let owned = dress(&mut harness.world);

        assert_eq!((unowned, owned), (Err(Retcode::NOT_HAS_COSTUME), Ok(())));
        assert_eq!(worn_costume(&harness.world, avatar), OTHER_COSTUME.0);
        harness.settle();
        let told = PlayerEventKind::CostumeChanged { guid };
        assert!(harness.events().contains(&told));
    }

    #[test]
    fn a_costume_change_is_refused_in_a_dungeon_then_in_combat() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_costume(&mut harness.world, player, OTHER_COSTUME);
        let team = ActiveTeam { avatars: vec![avatar], current: avatar };
        let in_dungeon = WorldFacts { in_dungeon: true, ..WorldFacts::default() };
        harness.world.entity_mut(player).insert((team, in_dungeon));
        harness.world.insert_resource(WorldAvatarView {
            in_combat: Some(|_, _| true),
            ..WorldAvatarView::default()
        });

        let refused = check_change_costume(&harness.world, player, guid, Some(OTHER_COSTUME));
        assert_eq!(refused.unwrap_err(), Retcode::IS_IN_DUNGEON);

        harness
            .world
            .entity_mut(player)
            .insert(WorldFacts::default());
        let refused = check_change_costume(&harness.world, player, guid, Some(OTHER_COSTUME));
        assert_eq!(refused.unwrap_err(), Retcode::AVATAR_IN_COMBAT);

        harness.world.remove_resource::<WorldAvatarView>();
        assert!(check_change_costume(&harness.world, player, guid, Some(OTHER_COSTUME)).is_ok());
    }

    #[test]
    fn wearing_a_costume_shows_in_the_info_the_scene_and_the_head_image() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_costume(&mut harness.world, player, OTHER_COSTUME);
        let mut profile = harness.world.get_mut::<Profile>(player).unwrap();
        profile.head_image.avatar_id = OTHER_AVATAR;

        let plan = check_change_costume(&harness.world, player, guid, Some(OTHER_COSTUME));
        change_costume(&mut harness.world, plan.unwrap());

        let info = avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(info.costume_id, OTHER_COSTUME.0);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.costume_id, OTHER_COSTUME.0);
        let head = harness.world.get::<Profile>(player).unwrap().head_image;
        assert_eq!(head.costume_id, OTHER_COSTUME.0);
        let card = &harness.world.get::<PlayerCard>(player).unwrap().0;
        assert_eq!(
            card.profile_picture.as_ref().unwrap().costume_id,
            OTHER_COSTUME.0
        );

        let plan = check_change_costume(&harness.world, player, guid, None);
        change_costume(&mut harness.world, plan.unwrap());
        assert_eq!(worn_costume(&harness.world, avatar), 0);
        let head = harness.world.get::<Profile>(player).unwrap().head_image;
        assert_eq!(head.costume_id, 0);
    }

    #[test]
    fn a_costume_change_leaves_another_avatar_s_head_image_alone() {
        let (mut harness, _, guid) = with_avatar();
        let player = harness.player;
        unlock_costume(&mut harness.world, player, OTHER_COSTUME);
        let mut profile = harness.world.get_mut::<Profile>(player).unwrap();
        profile.head_image.avatar_id = AETHER;

        let plan = check_change_costume(&harness.world, player, guid, Some(OTHER_COSTUME));
        change_costume(&mut harness.world, plan.unwrap());

        let head = harness.world.get::<Profile>(player).unwrap().head_image;
        assert_eq!(head.costume_id, 0);
    }

    #[test]
    fn a_costume_change_leaves_the_worn_picture_alone() {
        let (mut harness, _, guid) = with_avatar();
        let player = harness.player;
        unlock_costume(&mut harness.world, player, OTHER_COSTUME);
        let mut profile = harness.world.get_mut::<Profile>(player).unwrap();
        profile.head_image.avatar_id = OTHER_AVATAR;
        profile.head_image.picture = OTHER_PICTURE;

        let plan = check_change_costume(&harness.world, player, guid, Some(OTHER_COSTUME));
        change_costume(&mut harness.world, plan.unwrap());

        let head = harness.world.get::<Profile>(player).unwrap().head_image;
        assert_eq!(head.costume_id, OTHER_COSTUME.0);
        assert_eq!(head.picture, OTHER_PICTURE);
        let card = &harness.world.get::<PlayerCard>(player).unwrap().0;
        let shown = card.profile_picture.as_ref().unwrap().picture_id;
        assert_eq!(shown, OTHER_PICTURE.0);
    }

    #[test]
    fn a_costume_change_raises_costume_changed_and_sends_no_skill_info_itself() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_costume(&mut harness.world, player, OTHER_COSTUME);
        harness.sent();
        let now = harness.world.get::<PausableClock>(player).unwrap().now_ms();
        let cooling = SkillCooldown { start_ms: now, full_cd_ms: [6_000].into() };
        let cooldowns = SkillCooldowns([(SkillId(90032), cooling)].into());
        harness.world.entity_mut(avatar).insert(cooldowns);
        let ctx = harness.ctx();
        let req = |costume: CostumeId| AvatarChangeCostumeReq {
            avatar_guid: guid.0,
            costume_id: costume.0,
            ..Default::default()
        };

        on_avatar_change_costume(&mut harness.world, &ctx, req(OTHER_COSTUME));
        on_avatar_change_costume(&mut harness.world, &ctx, req(CostumeId(1)));
        harness.settle();

        let skill_infos = harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::AvatarSkillInfoNotify)
            .count();
        assert_eq!(skill_infos, 0);
        let changed: Vec<_> = harness
            .events()
            .into_iter()
            .filter(|kind| matches!(kind, PlayerEventKind::CostumeChanged { .. }))
            .collect();
        assert_eq!(changed, [PlayerEventKind::CostumeChanged { guid }]);
    }

    #[test]
    fn the_costume_handler_echoes_the_request_with_the_retcode() {
        let (mut harness, avatar, guid) = with_avatar();
        let ctx = harness.ctx();
        let req = AvatarChangeCostumeReq {
            avatar_guid: guid.0,
            costume_id: OTHER_DEFAULT_COSTUME.0,
            ..Default::default()
        };

        let rsp = on_avatar_change_costume(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::NOT_HAS_COSTUME.0);
        assert_eq!(
            (rsp.avatar_guid, rsp.costume_id),
            (guid.0, OTHER_DEFAULT_COSTUME.0)
        );
        assert_eq!(worn_costume(&harness.world, avatar), 0);
    }

    #[test]
    fn unlocking_a_flycloak_owns_it_and_notifies_once() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        assert!(unlock_flycloak(&mut harness.world, player, STARLIT));
        assert!(!unlock_flycloak(&mut harness.world, player, STARLIT));
        assert!(!unlock_flycloak(
            &mut harness.world,
            player,
            DEFAULT_FLYCLOAK
        ));
        assert!(!unlock_flycloak(&mut harness.world, player, FlycloakId(1)));

        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::AvatarGainFlycloakNotify]);
        let gain = AvatarGainFlycloakNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(gain.flycloak_id, STARLIT.0);
        let data = avatar_data_notify(&harness.world, player);
        assert_eq!(data.owned_flycloak_list, [DEFAULT_FLYCLOAK.0, STARLIT.0]);
    }

    #[test]
    fn a_flycloak_goes_only_on_found_avatars_from_the_owned_ones() {
        let (mut harness, _, guid) = with_avatar();
        let player = harness.player;
        let world = &harness.world;

        let unowned = check_wear_flycloak(world, player, &[guid], STARLIT);
        assert_eq!(unowned.unwrap_err(), Retcode::NOT_HAS_FLYCLOAK);
        let stranger = check_wear_flycloak(world, player, &[guid, Guid(9)], DEFAULT_FLYCLOAK);
        assert_eq!(stranger.unwrap_err(), Retcode::CAN_NOT_FIND_AVATAR);
        let nobody = check_wear_flycloak(world, player, &[], DEFAULT_FLYCLOAK);
        assert_eq!(nobody.unwrap_err(), Retcode::CAN_NOT_FIND_AVATAR);

        unlock_flycloak(&mut harness.world, player, STARLIT);
        assert!(check_wear_flycloak(&harness.world, player, &[guid], STARLIT).is_ok());
    }

    #[test]
    fn wearing_a_flycloak_shows_in_the_info_and_the_scene_and_tells_the_world_once() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_flycloak(&mut harness.world, player, STARLIT);
        harness.sent();
        let ctx = harness.ctx();
        let req = AvatarWearFlycloakReq {
            avatar_guid_list: vec![guid.0],
            flycloak_id: STARLIT.0,
            ..Default::default()
        };

        let rsp = on_avatar_wear_flycloak(&mut harness.world, &ctx, req.clone());

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(
            (rsp.avatar_guid_list, rsp.flycloak_id),
            (vec![guid.0], STARLIT.0)
        );
        let sent = harness.world.resource_mut::<Outbox>().take();
        let [change] = sent.as_slice() else {
            panic!("one notify: {sent:?}");
        };

        assert_eq!(change.to, Recipient::World { except: None });
        let notify = AvatarFlycloakChangeNotify::try_from(change.packet.clone()).unwrap();
        assert_eq!(notify.avatar_guid_list, [guid.0]);
        assert_eq!(notify.flycloak_id, STARLIT.0);
        let info = avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(info.wearing_flycloak_id, STARLIT.0);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.wearing_flycloak_id, STARLIT.0);

        let again = on_avatar_wear_flycloak(&mut harness.world, &ctx, req);
        assert_eq!(again.retcode, Retcode::SUCC.0);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_flycloak_request_without_a_list_reads_the_single_guid() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_flycloak(&mut harness.world, player, STARLIT);
        let ctx = harness.ctx();
        let req = AvatarWearFlycloakReq {
            avatar_guid: guid.0,
            flycloak_id: STARLIT.0,
            ..Default::default()
        };

        let rsp = on_avatar_wear_flycloak(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.avatar_guid, rsp.flycloak_id), (guid.0, STARLIT.0));
        assert_eq!(worn_flycloak(&harness.world, avatar), STARLIT.0);
    }

    fn on_platform(harness: &mut Harness, platform_type: u32) {
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert(LoginPlatform(platform_type));
    }

    #[test]
    fn a_playstation_glider_is_refused_off_playstation_with_169_and_worn_on_it() {
        let (mut harness, _, guid) = with_avatar();
        let player = harness.player;
        unlock_flycloak(&mut harness.world, player, PSN_GLIDER);

        on_platform(&mut harness, PC_PLATFORM);
        let pc = check_wear_flycloak(&harness.world, player, &[guid], PSN_GLIDER);
        on_platform(&mut harness, PS5_PLATFORM);
        let ps5 = check_wear_flycloak(&harness.world, player, &[guid], PSN_GLIDER);

        assert_eq!(pc.unwrap_err(), Retcode::FLYCLOAK_PLATFORM_TYPE_ERR);
        assert!(ps5.is_ok());
        on_platform(&mut harness, PC_PLATFORM);
        assert!(check_wear_flycloak(&harness.world, player, &[guid], DEFAULT_FLYCLOAK).is_ok());
    }

    #[test]
    fn a_login_off_playstation_puts_the_default_glider_back_on_silently() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_flycloak(&mut harness.world, player, PSN_GLIDER);
        on_platform(&mut harness, PS5_PLATFORM);
        let plan = check_wear_flycloak(&harness.world, player, &[guid], PSN_GLIDER).unwrap();
        wear_flycloak(&mut harness.world, plan);
        harness.sent();

        on_platform(&mut harness, PS5_PLATFORM);
        harness.login();
        let kept = worn_flycloak(&harness.world, avatar);
        on_platform(&mut harness, PC_PLATFORM);
        harness.login();

        assert_eq!(kept, PSN_GLIDER.0);
        assert_eq!(worn_flycloak(&harness.world, avatar), DEFAULT_FLYCLOAK.0);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.wearing_flycloak_id, DEFAULT_FLYCLOAK.0);
        let sent = harness.sent();
        assert!(
            !sent
                .iter()
                .any(|packet| packet.kind() == MessageKind::AvatarFlycloakChangeNotify)
        );
        assert!(has_flycloak(&harness.world, player, PSN_GLIDER));
    }
}
