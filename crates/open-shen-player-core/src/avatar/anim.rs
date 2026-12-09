//! Sent in `AvatarInfo` and `SceneAvatarInfo`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AvatarChangeAnimHashReq, AvatarChangeAnimHashRsp, EntityChangeAnimHashReq,
    EntityChangeAnimHashRsp, Retcode,
};
use open_shen_types::Guid;

use super::{avatars, by_guid_with_trials, info, mirror, trial};

/// Avatar entity, runtime only: kept out of `AvatarBin`, so a login starts at 0.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnimHash(pub u32);

pub(crate) fn anim_hash(world: &World, avatar: Entity) -> u32 {
    world.get::<AnimHash>(avatar).map_or(0, |hash| hash.0)
}

/// Any avatar of the player, the guid echoed either way.
pub(crate) fn on_change_anim_hash(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarChangeAnimHashReq,
) -> AvatarChangeAnimHashRsp {
    let Some(avatar) = by_guid_with_trials(world, ctx.player, Guid(req.avatar_guid)) else {
        return AvatarChangeAnimHashRsp {
            retcode: Retcode::CAN_NOT_FIND_AVATAR.0,
            avatar_guid: req.avatar_guid,
            ..Default::default()
        };
    };
    world.entity_mut(avatar).insert(AnimHash(req.anim_hash));
    info::write_scene_info(world, avatar);

    AvatarChangeAnimHashRsp {
        avatar_guid: req.avatar_guid,
        anim_hash: req.anim_hash,
        ..Default::default()
    }
}

/// The 7.2 form: the player's avatar in the scene under `entity_id`, ids echoed either way.
pub(crate) fn on_entity_change_anim_hash(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EntityChangeAnimHashReq,
) -> EntityChangeAnimHashRsp {
    let Some(avatar) = by_entity_id(world, ctx.player, req.entity_id) else {
        return EntityChangeAnimHashRsp {
            retcode: Retcode::ENTITY_NOT_EXIST.0,
            entity_id: req.entity_id,
            ..Default::default()
        };
    };

    world.entity_mut(avatar).insert(AnimHash(req.anim_hash));
    info::write_scene_info(world, avatar);

    EntityChangeAnimHashRsp {
        entity_id: req.entity_id,
        anim_hash: req.anim_hash,
        ..Default::default()
    }
}

/// Finds the player's avatar, trial and mirror ones included, by scene entity id.
///
/// An off-field avatar reads id 0, so it never matches.
fn by_entity_id(world: &World, player: Entity, entity_id: u32) -> Option<Entity> {
    if entity_id == 0 {
        return None;
    }

    let trials = trial::trial_avatars(world, player).into_iter();
    let mirrors = mirror::mirrors(world, player).into_iter();
    let borrowed = trials.chain(mirrors).map(|(_, avatar)| avatar);

    avatars(world, player)
        .into_iter()
        .chain(borrowed)
        .find(|avatar| info::entity_id(world, *avatar) == entity_id)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;
    use open_shen_types::EntityId;

    use super::*;
    use crate::avatar::trial::{TrialAvatar, grant};
    use crate::avatar::{
        AddNotify, AvatarCore, GrantMode, ObtainOutcome, TrialGrant, WorldAvatarView, avatar_info,
        by_id, obtain,
    };
    use crate::basic::testing::{Harness, OTHER_AVATAR, TRIAL};
    use crate::team::tests::born;

    const HASH: u32 = 0x5a17_c0de;

    fn change(harness: &mut Harness, guid: Guid, hash: u32) -> AvatarChangeAnimHashRsp {
        let ctx = harness.ctx();
        let req = AvatarChangeAnimHashReq {
            avatar_guid: guid.0,
            anim_hash: hash,
            ..Default::default()
        };

        on_change_anim_hash(&mut harness.world, &ctx, req)
    }

    #[test]
    fn an_anim_hash_rides_in_the_avatar_info_and_the_scene_info() {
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

        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();

        let rsp = change(&mut harness, guid, HASH);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.avatar_guid, rsp.anim_hash), (guid.0, HASH));
        assert_eq!(avatar_info(&harness.world, avatar).unwrap().anim_hash, HASH);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.anim_hash, HASH);
    }

    #[test]
    fn a_trial_avatar_takes_an_anim_hash_too() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        let guid = grant(
            &mut harness.world,
            player,
            TRIAL,
            TrialGrant::TrialAvatarActivity,
            GrantMode::Compare,
        )
        .unwrap()
        .unwrap();
        harness.settle();

        let rsp = change(&mut harness, guid, HASH);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let avatar = by_guid_with_trials(&harness.world, player, guid).unwrap();
        assert_eq!(anim_hash(&harness.world, avatar), HASH);
    }

    #[test]
    fn an_unknown_guid_is_can_not_find_avatar_with_the_guid_echoed() {
        let mut harness = Harness::spawned();

        let rsp = change(&mut harness, Guid(99), HASH);

        assert_eq!(rsp.retcode, Retcode::CAN_NOT_FIND_AVATAR.0);
        assert_eq!((rsp.avatar_guid, rsp.anim_hash), (99, 0));
    }

    const FIELD_ID: u32 = 0x0100_0007;

    /// Every avatar stands on the field as `FIELD_ID`.
    fn on_field(harness: &mut Harness) {
        let view = WorldAvatarView {
            entity_id: Some(|world, entity| {
                world
                    .get::<AvatarCore>(entity)
                    .map(|_| EntityId::from_raw(FIELD_ID))
            }),
            ..WorldAvatarView::default()
        };

        harness.world.insert_resource(view);
    }

    /// Only trial avatars stand on the field, as `FIELD_ID`.
    fn trial_on_field(harness: &mut Harness) {
        let view = WorldAvatarView {
            entity_id: Some(|world, entity| {
                world
                    .get::<TrialAvatar>(entity)
                    .map(|_| EntityId::from_raw(FIELD_ID))
            }),
            ..WorldAvatarView::default()
        };

        harness.world.insert_resource(view);
    }

    fn change_by_entity(harness: &mut Harness, entity_id: u32) -> EntityChangeAnimHashRsp {
        let ctx = harness.ctx();
        let req = EntityChangeAnimHashReq { entity_id, anim_hash: HASH, ..Default::default() };

        on_entity_change_anim_hash(&mut harness.world, &ctx, req)
    }

    #[test]
    fn a_field_avatar_takes_an_anim_hash_by_its_entity_id() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        on_field(&mut harness);

        let rsp = change_by_entity(&mut harness, FIELD_ID);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.entity_id, rsp.anim_hash), (FIELD_ID, HASH));
        assert_eq!(anim_hash(&harness.world, avatar), HASH);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.anim_hash, HASH);
    }

    #[test]
    fn a_trial_avatar_takes_an_anim_hash_by_its_entity_id() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        let guid = grant(
            &mut harness.world,
            player,
            TRIAL,
            TrialGrant::TrialAvatarActivity,
            GrantMode::Compare,
        )
        .unwrap()
        .unwrap();
        harness.settle();
        let avatar = by_guid_with_trials(&harness.world, player, guid).unwrap();
        trial_on_field(&mut harness);

        let rsp = change_by_entity(&mut harness, FIELD_ID);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(anim_hash(&harness.world, avatar), HASH);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.anim_hash, HASH);
    }

    #[test]
    fn an_entity_id_of_no_avatar_is_entity_not_exist_with_the_id_echoed() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        on_field(&mut harness);

        for entity_id in [0, FIELD_ID + 1] {
            let rsp = change_by_entity(&mut harness, entity_id);
            assert_eq!(rsp.retcode, Retcode::ENTITY_NOT_EXIST.0);
            assert_eq!((rsp.entity_id, rsp.anim_hash), (entity_id, 0));
        }

        assert_eq!(anim_hash(&harness.world, avatar), 0);
    }
}
