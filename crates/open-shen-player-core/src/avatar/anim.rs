//! Official `Avatar::anim_hash`, sent in `AvatarInfo` and `SceneAvatarInfo`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{AvatarChangeAnimHashReq, AvatarChangeAnimHashRsp, Retcode};
use open_shen_types::Guid;

use super::{by_guid_with_trials, info};

/// Avatar entity, runtime only: official keeps it out of `AvatarBin`, so a login starts at 0.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnimHash(pub u32);

pub(crate) fn anim_hash(world: &World, avatar: Entity) -> u32 {
    world.get::<AnimHash>(avatar).map_or(0, |hash| hash.0)
}

/// Official `onAvatarChangeAnimHashReq`: any avatar of the player, the guid echoed either way.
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

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::avatar::trial::grant;
    use crate::avatar::{
        AddNotify, GrantMode, ObtainOutcome, TrialGrant, avatar_info, by_id, obtain,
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
}
