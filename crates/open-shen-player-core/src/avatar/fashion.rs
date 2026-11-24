//! Costumes: owning, wearing and the default outfits.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AvatarChangeCostumeReq, AvatarChangeCostumeRsp, AvatarGainCostumeNotify, Retcode,
};
use open_shen_resources::ProfilePictureUnlockType;
use open_shen_types::Guid;
use tracing::warn;

use super::{AvatarFashion, Wardrobe, by_guid, info};
use crate::basic::open_state::OpenStateId;
use crate::basic::profile;

const OPEN_STATE_AVATAR_FASHION: OpenStateId = OpenStateId(54);

/// The `skinId` of an `AvatarCostumeExcelConfigData` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CostumeId(pub u32);

/// Built only by `check_change_costume`.
#[derive(Debug)]
pub struct CostumePlan {
    player: Entity,
    avatar: Entity,
    costume: Option<CostumeId>,
}

/// Official `addCostume`: false for an unknown or owned costume, else `AvatarGainCostumeNotify`.
pub fn unlock_costume(world: &mut World, player: Entity, costume: CostumeId) -> bool {
    if !own_costume(world, player, costume) {
        return false;
    }

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let notify = AvatarGainCostumeNotify {
            costume_id: costume.0,
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }

    true
}

/// Official `tryAddDefaultUnlockCostume`; fresh logins drop the notify, the burst lists them.
pub(super) fn unlock_default_costumes(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    for row in data.avatar().costumes.iter() {
        if row.is_default_unlock {
            unlock_costume(world, player, CostumeId(row.skin_id));
        }
    }
}

/// Adds it to the wardrobe with its 7.2 `ByCostume` pictures; false when unknown or owned.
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

/// Official `avatarChangeCostume`; `None` wears the default outfit and skips the costume checks.
pub fn check_change_costume(
    world: &World,
    player: Entity,
    guid: Guid,
    costume: Option<CostumeId>,
) -> Result<CostumePlan, Retcode> {
    let avatar = by_guid(world, player, guid).ok_or(Retcode::AVATAR_ID_ERROR)?;
    if !crate::basic::is_open(world, player, OPEN_STATE_AVATAR_FASHION) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    let plan = CostumePlan {
        player,
        avatar,
        costume,
    };
    let Some(costume) = costume else {
        return Ok(plan);
    };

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

    Ok(plan)
}

/// World-scene shows it on the field; a head image of this avatar follows it.
pub fn change_costume(world: &mut World, plan: CostumePlan) {
    let CostumePlan {
        player,
        avatar,
        costume,
    } = plan;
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

/// Not built: official refuses in a dungeon (158) and in combat (128), world-owned facts.
pub(crate) fn on_avatar_change_costume(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarChangeCostumeReq,
) -> AvatarChangeCostumeRsp {
    let costume = (req.costume_id != 0).then_some(CostumeId(req.costume_id));
    let retcode = match check_change_costume(world, ctx.player, Guid(req.avatar_guid), costume) {
        Ok(plan) => {
            let avatar = plan.avatar;
            change_costume(world, plan);
            if let Some(notify) = info::skill_info_notify(world, avatar) {
                send(world, Recipient::Player(ctx.uid), notify);
            }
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

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{ActionReasonType, AvatarSkillInfo, AvatarSkillInfoNotify};
    use open_shen_types::SkillId;

    use super::*;
    use crate::avatar::{AddNotify, ObtainOutcome, avatar_data_notify, avatar_info, by_id, obtain};
    use crate::basic::profile::Profile;
    use crate::basic::testing::{
        AETHER, AETHER_COSTUME, COSTUME_PICTURE, Harness, OTHER_AVATAR, OTHER_COSTUME,
        OTHER_DEFAULT_COSTUME,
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
    fn a_costume_change_sends_the_avatars_cooling_skills() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_costume(&mut harness.world, player, OTHER_COSTUME);
        harness.sent();
        let now = harness.world.get::<PausableClock>(player).unwrap().now_ms();
        let cooling = SkillCooldown {
            start_ms: now,
            full_cd_ms: [6_000].into(),
        };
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

        let sent = harness.sent();
        let notifies: Vec<_> = sent
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::AvatarSkillInfoNotify)
            .map(|packet| AvatarSkillInfoNotify::try_from(packet).unwrap())
            .collect();
        let info = AvatarSkillInfo {
            pass_cd_time: 200,
            full_cd_time_list: vec![6_000],
            max_charge_count: 1,
            ..Default::default()
        };
        let expected = AvatarSkillInfoNotify {
            guid: guid.0,
            skill_map: [(90032, info)].into(),
            ..Default::default()
        };
        assert_eq!(notifies, [expected]);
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
}
