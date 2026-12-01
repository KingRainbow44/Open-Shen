//! Trust rank level rewards and the exp this side produces; the level itself lives in the home.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::{
    ActionReasonType, GetHomeLevelUpRewardReq, GetHomeLevelUpRewardRsp, Retcode,
};
use open_shen_resources::formula::reward;
use open_shen_types::{ItemCount, ItemLimitType, Uid};
use tracing::warn;

use crate::snapshot::HomeSnapshot;
use crate::{OPEN_STATE, unlock};

/// The levels whose reward was taken, as official `levelup_reward_got_level_list`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct TrustRewards {
    pub taken: BTreeSet<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeExpReason {
    FurnitureMake,
}

/// Run by the game in the owner's home world; dropped with a warning when none is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddHomeExp {
    pub owner: Uid,
    pub exp: u32,
    pub reason: HomeExpReason,
}

impl Intent for AddHomeExp {}

/// Official `onGetHomeLevelUpRewardReq` and `getHomeLevelUpReward`.
pub fn take_level_reward(
    world: &mut World,
    player: Entity,
    level: u32,
) -> Result<Vec<ItemCount>, Retcode> {
    if !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::HOME_STATE_NOT_OPEN);
    }
    if level > HomeSnapshot::of(world, player).level() {
        return Err(Retcode::FAIL);
    }
    let rewards = world.get::<TrustRewards>(player);
    if rewards.is_some_and(|rewards| rewards.taken.contains(&level)) {
        return Err(Retcode::REWARD_HAS_TAKEN);
    }
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.home().levels.get(level) else {
        return Err(Retcode::FAIL);
    };
    let items = reward::items(&data, row.reward_id).map_err(|error| {
        warn!("trust rank {level} reward: {error}");
        Retcode::FAIL
    })?;
    let reason = ActionReason::limited(
        ActionReasonType::GET_HOME_LEVELUP_REWARD,
        ItemLimitType::HOME_LEVELUP_REWARD,
    );
    item::check_grant(world, player, &items, reason)?;
    crate::part_mut::<TrustRewards>(world, player)
        .taken
        .insert(level);
    if item::check_and_record_reward(world, player, row.reward_id, reason.item_limit) {
        item::grant(world, player, &items, reason);
    }
    unlock::notify_comp_info(world, player);
    Ok(items)
}

/// Official echoes the asked level whatever the outcome.
pub(crate) fn on_level_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetHomeLevelUpRewardReq,
) -> GetHomeLevelUpRewardRsp {
    let retcode = take_level_reward(world, ctx.player, req.level)
        .err()
        .unwrap_or(Retcode::SUCC);

    GetHomeLevelUpRewardRsp {
        level: req.level,
        retcode: retcode.0,
        ..GetHomeLevelUpRewardRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn a_level_reward_is_taken_once() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE);
        crate::snapshot::on_level(&mut harness.world, harness.player, 2, 0);

        let first = take_level_reward(&mut harness.world, harness.player, 2);
        let again = take_level_reward(&mut harness.world, harness.player, 2);

        assert_eq!(first, Ok(vec![line(REWARD_ITEM, 5)]));
        assert_eq!(again, Err(Retcode::REWARD_HAS_TAKEN));
        assert_eq!(harness.count(REWARD_ITEM), 5);
    }

    #[test]
    fn an_unreached_level_reward_is_refused() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE);

        let result = take_level_reward(&mut harness.world, harness.player, 2);

        assert_eq!(result, Err(Retcode::FAIL));
        assert_eq!(harness.count(REWARD_ITEM), 0);
    }

    #[test]
    fn a_level_reward_before_the_home_opens_is_refused() {
        let mut harness = Harness::new();
        crate::snapshot::on_level(&mut harness.world, harness.player, 2, 0);

        let result = take_level_reward(&mut harness.world, harness.player, 2);

        assert_eq!(result, Err(Retcode::HOME_STATE_NOT_OPEN));
        assert_eq!(harness.count(REWARD_ITEM), 0);
    }
}
