//! `TryEnterHomeReq`: the player-side checks, then `EnterHome` for the game to carry out.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic;
use open_shen_proto::game::{Retcode, TryEnterHomeReq, TryEnterHomeRsp};
use open_shen_types::Uid;

use crate::unlock;
use crate::{OPEN_STATE, OPEN_STATE_ENTER};

/// The game finds or starts the owner's home world, answers `TryEnterHomeRsp` and moves the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnterHome {
    pub uid: Uid,
    pub owner: Uid,
    pub target: EnterTarget,
}

impl Intent for EnterHome {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnterTarget {
    Default,
    MainHouse,
    SafePoint,
    Point(u32),
}

/// Official `PlayerHomeComp::checkEnterHome`; combat, dungeon and match refusals are the game's.
pub fn check_enter(
    world: &World,
    player: Entity,
    req: &TryEnterHomeReq,
) -> Result<EnterHome, Retcode> {
    let uid = world.get::<PlayerUid>(player).map_or(Uid(0), |uid| uid.0);
    let owner = match req.target_uid {
        0 => uid,
        target => Uid(target),
    };
    if !basic::is_open(world, player, OPEN_STATE_ENTER) {
        return Err(Retcode::HOME_STATE_NOT_OPEN);
    }
    if owner != uid && !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::HOME_STATE_NOT_OPEN);
    }
    if owner == uid && unlock::unlocks(world, player).first_module.is_none() {
        return Err(Retcode::HOME_MODULE_NOT_UNLOCKED);
    }
    let here = world.get_resource::<WorldOwner>();
    if here.is_some_and(|here| here.kind == WorldKind::Home && here.uid == owner) {
        return Err(Retcode::HOME_ALREADY_IN_TARGET_HOME_WORLD);
    }
    let target = if req.is_transfer_to_main_house {
        EnterTarget::MainHouse
    } else if req.is_transfer_to_safe_point {
        EnterTarget::SafePoint
    } else if req.target_point != 0 {
        EnterTarget::Point(req.target_point)
    } else {
        EnterTarget::Default
    };
    Ok(EnterHome { uid, owner, target })
}

pub(crate) fn on_try_enter(world: &mut World, ctx: &HandlerCtx, req: TryEnterHomeReq) {
    match check_enter(world, ctx.player, &req) {
        Ok(enter) => request(world, enter),
        Err(retcode) => {
            let rsp = TryEnterHomeRsp {
                retcode: retcode.0,
                target_uid: req.target_uid,
                ..TryEnterHomeRsp::default()
            };
            world.resource_mut::<Outbox>().respond(ctx, rsp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;
    use crate::unlock::HomeModuleId;

    fn req(target_uid: u32) -> TryEnterHomeReq {
        TryEnterHomeReq {
            target_uid,
            ..TryEnterHomeReq::default()
        }
    }

    #[test]
    fn entering_needs_the_entry_open_state_and_a_chosen_realm() {
        let mut harness = Harness::new();

        let closed = check_enter(&harness.world, harness.player, &req(0));
        harness.open(crate::OPEN_STATE_ENTER);
        let homeless = check_enter(&harness.world, harness.player, &req(0));
        unlock::choose_module(
            &mut harness.world,
            harness.player,
            HomeModuleId(FREE_MODULE),
        )
        .unwrap();
        let entered = check_enter(&harness.world, harness.player, &req(0));

        assert_eq!(closed, Err(Retcode::HOME_STATE_NOT_OPEN));
        assert_eq!(homeless, Err(Retcode::HOME_MODULE_NOT_UNLOCKED));
        let own = EnterHome {
            uid: UID,
            owner: UID,
            target: EnterTarget::Default,
        };
        assert_eq!(entered, Ok(own));
    }

    #[test]
    fn a_friends_home_needs_the_pot_open_state_too() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE_ENTER);
        let friend = TryEnterHomeReq {
            is_transfer_to_main_house: true,
            ..req(10002)
        };

        let closed = check_enter(&harness.world, harness.player, &friend);
        harness.open(crate::OPEN_STATE);
        let open = check_enter(&harness.world, harness.player, &friend);

        assert_eq!(closed, Err(Retcode::HOME_STATE_NOT_OPEN));
        assert_eq!(open.unwrap().target, EnterTarget::MainHouse);
    }

    #[test]
    fn entering_the_home_already_stood_in_is_refused() {
        let mut harness = Harness::at_home();
        harness.open(crate::OPEN_STATE_ENTER);
        unlock::choose_module(
            &mut harness.world,
            harness.player,
            HomeModuleId(FREE_MODULE),
        )
        .unwrap();

        let result = check_enter(&harness.world, harness.player, &req(UID.0));

        assert_eq!(result, Err(Retcode::HOME_ALREADY_IN_TARGET_HOME_WORLD));
    }
}
