//! Official `FormalAvatar::is_focus`, saved and sent in `AvatarInfo`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{FocusAvatarReq, FocusAvatarRsp, Retcode};
use open_shen_types::Guid;

use super::by_guid;

/// Formal avatar entity; absent reads as not focused.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AvatarFocus(pub bool);

pub(crate) fn is_focus(world: &World, avatar: Entity) -> bool {
    world
        .get::<AvatarFocus>(avatar)
        .is_some_and(|focus| focus.0)
}

/// Official `onFocusAvatarReq`: a trial or mirror avatar is not found, and nothing is echoed then.
pub(crate) fn on_focus_avatar(
    world: &mut World,
    ctx: &HandlerCtx,
    req: FocusAvatarReq,
) -> FocusAvatarRsp {
    let Some(avatar) = by_guid(world, ctx.player, Guid(req.avatar_guid)) else {
        return FocusAvatarRsp {
            retcode: Retcode::CAN_NOT_FIND_AVATAR.0,
            ..Default::default()
        };
    };
    world.entity_mut(avatar).insert(AvatarFocus(req.is_focus));
    FocusAvatarRsp {
        avatar_guid: req.avatar_guid,
        is_focus: req.is_focus,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::avatar::{AddNotify, ObtainOutcome, avatar_info, by_id, obtain};
    use crate::basic::testing::{Harness, OTHER_AVATAR};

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
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        (harness, avatar, guid)
    }

    fn focus(harness: &mut Harness, guid: Guid, is_focus: bool) -> FocusAvatarRsp {
        let ctx = harness.ctx();
        let req = FocusAvatarReq {
            avatar_guid: guid.0,
            is_focus,
            ..Default::default()
        };
        on_focus_avatar(&mut harness.world, &ctx, req)
    }

    #[test]
    fn a_focus_change_shows_in_the_avatar_info_and_is_echoed() {
        let (mut harness, avatar, guid) = with_avatar();
        assert!(!avatar_info(&harness.world, avatar).unwrap().is_focus);

        let rsp = focus(&mut harness, guid, true);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.avatar_guid, rsp.is_focus), (guid.0, true));
        assert!(avatar_info(&harness.world, avatar).unwrap().is_focus);

        let rsp = focus(&mut harness, guid, false);

        assert_eq!((rsp.avatar_guid, rsp.is_focus), (guid.0, false));
        assert!(!is_focus(&harness.world, avatar));
    }

    #[test]
    fn an_unknown_guid_is_can_not_find_avatar_with_nothing_echoed() {
        let (mut harness, avatar, guid) = with_avatar();

        let rsp = focus(&mut harness, Guid(guid.0 + 99), true);

        assert_eq!(rsp.retcode, Retcode::CAN_NOT_FIND_AVATAR.0);
        assert_eq!((rsp.avatar_guid, rsp.is_focus), (0, false));
        assert!(!is_focus(&harness.world, avatar));
    }
}
