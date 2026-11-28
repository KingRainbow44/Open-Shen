use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    RoleCombatActResult, RoleCombatCoinChangeReason, RoleCombatSettleInfo,
};
use tracing::debug;

use crate::handlers::change_coin;
use crate::run::RoleCombat;

/// Server-only (079): what an act pays in coin, 0 until it is recovered.
const LEVEL_REWARD_COIN: i64 = 0;

/// How an act's dungeon ended, as the game's seam reads it from the dungeon settle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActOutcome {
    Success,
    Fail,
    /// A stage quit or a scene teardown.
    Cancel,
}

/// A won act's coin paid, then 677's info; `None` outside a run or for a lost or quit act.
pub fn on_act_settled(
    world: &mut World,
    player: Entity,
    outcome: ActOutcome,
    use_time: u32,
) -> Option<RoleCombatSettleInfo> {
    if outcome != ActOutcome::Success {
        return None;
    }
    world.get::<RoleCombat>(player)?.run.as_ref()?;

    let reason = RoleCombatCoinChangeReason::LEVEL_REWARD;
    if let Err(retcode) = change_coin(world, player, LEVEL_REWARD_COIN, reason) {
        debug!("act reward of {LEVEL_REWARD_COIN} coin refused: {retcode:?}");
    }

    let run = world.get::<RoleCombat>(player)?.run.as_ref()?;
    let act_result = RoleCombatActResult {
        difficulty_id: run.difficulty.0,
        ..RoleCombatActResult::default()
    };
    Some(RoleCombatSettleInfo {
        act_result: Some(act_result),
        difficulty_id: run.difficulty.0,
        coin_num: run.coin,
        use_time,
        ..RoleCombatSettleInfo::default()
    })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::role_combat_avatar_pick::Detail;
    use open_shen_proto::game::{RoleCombatActResult, RoleCombatCoinChangeNotify};
    use open_shen_proto::game::{RoleCombatAvatarPick, RoleCombatSelectAvatarReq};

    use super::*;
    use crate::testing::*;

    fn started() -> Harness {
        let pick = |detail| RoleCombatAvatarPick {
            detail: Some(detail),
            ..RoleCombatAvatarPick::default()
        };
        let req = RoleCombatSelectAvatarReq {
            pick_list: vec![pick(Detail::AvatarId(FURINA.0))],
            difficulty_id: DIFFICULTY,
            ..RoleCombatSelectAvatarReq::default()
        };
        let mut harness = Harness::new();
        harness.select(req);
        harness.sent();
        harness
    }

    #[test]
    fn a_settled_act_reports_the_run_s_difficulty_and_coin_with_the_use_time() {
        let mut harness = started();
        let player = harness.player;

        let info = on_act_settled(&mut harness.world, player, ActOutcome::Success, 95).unwrap();

        let act_result = RoleCombatActResult {
            difficulty_id: DIFFICULTY,
            ..RoleCombatActResult::default()
        };
        let expected = RoleCombatSettleInfo {
            act_result: Some(act_result),
            difficulty_id: DIFFICULTY,
            coin_num: 0,
            use_time: 95,
            ..RoleCombatSettleInfo::default()
        };
        assert_eq!(info, expected);
    }

    #[test]
    fn an_act_paying_no_coin_sends_no_coin_change() {
        let mut harness = started();
        let player = harness.player;

        on_act_settled(&mut harness.world, player, ActOutcome::Success, 95);
        harness.settle();

        assert!(harness.sent_of::<RoleCombatCoinChangeNotify>().is_empty());
    }

    #[test]
    fn a_lost_or_cancelled_act_has_no_info() {
        let mut harness = started();
        let player = harness.player;

        let lost = on_act_settled(&mut harness.world, player, ActOutcome::Fail, 95);
        let cancelled = on_act_settled(&mut harness.world, player, ActOutcome::Cancel, 95);

        assert_eq!((lost, cancelled), (None, None));
    }

    #[test]
    fn a_settle_outside_a_run_has_no_info() {
        let mut harness = Harness::new();
        let player = harness.player;

        assert_eq!(
            on_act_settled(&mut harness.world, player, ActOutcome::Success, 95),
            None
        );
    }
}
