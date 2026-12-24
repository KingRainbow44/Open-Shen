//! Anecdote Stamps: one per anecdote first finished, traded in for a reward.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game as wire;
use open_shen_resources::{AnecdoteRules, reward};
use open_shen_types::Retcode;
use tracing::debug;

use super::exec_state_of;
use crate::exec::state::{ExecState, exec_state};
use crate::notify::audience;
use crate::tables;

impl ExecState {
    /// The stamps no reward took yet.
    fn anecdote_stamps(&self, rules: &AnecdoteRules) -> u32 {
        let finished = u32::try_from(self.finished_anecdotes.len()).unwrap_or(u32::MAX);
        let spent = self
            .anecdote_rewards_taken
            .saturating_mul(rules.reward_target);

        finished.saturating_sub(spent)
    }
}

/// The client shows `progress` out of `target_count` and claims at or past it.
pub(super) fn info(world: &World, player: Entity) -> wire::AnecdoteRewardInfo {
    let held = exec_state_of(world, player);
    let Some(rules) = tables(world).quest().anecdote_rules else {
        return wire::AnecdoteRewardInfo::default();
    };

    let progress = held.anecdote_stamps(&rules);

    wire::AnecdoteRewardInfo {
        reward_index: held.anecdote_rewards_taken,
        reward_id: rules.reward.0,
        progress,
        target_count: rules.reward_target,
        is_finished: progress >= rules.reward_target,
        completed_anecdote_id_list: held.finished_anecdotes.into_iter().collect(),
        ..Default::default()
    }
}

pub(super) fn notify(world: &mut World, player: Entity) {
    let Some(to) = audience(world, player) else {
        return;
    };

    let notify = wire::AnecdoteRewardInfoUpdateNotify {
        anecdote_reward_info: Some(info(world, player)),
        ..Default::default()
    };
    send(world, Recipient::Player(to), notify);
}

pub(crate) fn on_take_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::AnecdoteTakeRewardReq,
) -> wire::AnecdoteTakeRewardRsp {
    let taken = take(world, ctx.player, req.reward_index);
    match taken {
        Ok(()) => notify(world, ctx.player),
        Err(retcode) => debug!(
            "{} cannot take anecdote reward {}: {retcode}",
            ctx.uid, req.reward_index
        ),
    }

    wire::AnecdoteTakeRewardRsp {
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        ..Default::default()
    }
}

/// `index` is the client's copy of the rewards taken, so a repeated press pays once.
fn take(world: &mut World, player: Entity, index: u32) -> Result<(), Retcode> {
    let data = tables(world);
    let rules = data
        .quest()
        .anecdote_rules
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let held = exec_state_of(world, player);
    let claimable = held.anecdote_stamps(&rules) >= rules.reward_target;
    if index != held.anecdote_rewards_taken || !claimable {
        return Err(Retcode::FAIL);
    }

    let items = reward::items(&data, rules.reward).map_err(|_| Retcode::NOT_FOUND_CONFIG)?;
    let reason = ActionReason::new(wire::ActionReasonType::ANECDOTE_TAKE_REWARD);
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;

    exec_state(world, player).anecdote_rewards_taken += 1;
    item::grant(world, player, &items, reason);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_types::RewardId;

    use super::*;
    use crate::testing::{ANECDOTE, Harness, OTHER_ANECDOTE, REWARD, of};

    /// Two stamps a reward, `finished` anecdotes in hand.
    fn with_finished(finished: &[u32]) -> Harness {
        let mut harness = Harness::new();
        for id in finished {
            super::super::finish(&mut harness.world, harness.player, *id);
        }

        harness
    }

    fn take_reward(harness: &mut Harness, reward_index: u32) -> Retcode {
        let ctx = harness.ctx();
        let req = wire::AnecdoteTakeRewardReq { reward_index, ..Default::default() };

        Retcode(on_take_reward(&mut harness.world, &ctx, req).retcode)
    }

    #[test]
    fn a_first_finish_moves_the_stamps_toward_the_reward() {
        let mut harness = with_finished(&[ANECDOTE]);

        let sent: Vec<wire::AnecdoteRewardInfoUpdateNotify> = of(&harness.sent());

        let info = sent[0].anecdote_reward_info.as_ref().unwrap();
        assert_eq!((info.progress, info.target_count), (1, 2));
        assert_eq!(RewardId(info.reward_id), REWARD);
        assert!(!info.is_finished);
    }

    #[test]
    fn a_reward_short_of_its_stamps_is_refused() {
        let mut harness = with_finished(&[ANECDOTE]);

        assert_eq!(take_reward(&mut harness, 0), Retcode::FAIL);
    }

    #[test]
    fn a_claimed_reward_spends_its_stamps_and_a_second_press_pays_nothing() {
        let mut harness = with_finished(&[ANECDOTE, OTHER_ANECDOTE]);

        let first = take_reward(&mut harness, 0);
        let again = take_reward(&mut harness, 0);

        assert_eq!((first, again), (Retcode::SUCC, Retcode::FAIL));
        let after = info(&harness.world, harness.player);
        assert_eq!((after.reward_index, after.progress), (1, 0));
    }
}
