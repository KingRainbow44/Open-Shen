//! Random task rewards after official `PlayerRandTaskComp`; the encounter itself is the seam's.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, boundaries_crossed};
use open_shen_player_core::item::ActionReason;
use open_shen_proto::game::ActionReasonType;
use open_shen_types::{DropId, GroupId, ItemLimitType, UnixMillis};

use crate::daily::grant_drop;

/// Official `isCreatedByRandTask`, then `finishRandTask` on the scene; `None` when not created.
pub type FinishRandTask = fn(&mut World, Entity, GroupId, u32, bool) -> Option<i64>;

/// The seam's scene encounter, which bindings can't reach; unset, no group is a rand task's.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct RandTaskHooks {
    pub finish: Option<FinishRandTask>,
}

/// Whose world the reward is paid in, official `ACTION_REASON_RAND_TASK_HOST` or `_GUEST`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Payee {
    Host,
    Guest,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RandTasks {
    pub(crate) reward_num: u32,
    pub(crate) last_reward: UnixMillis,
}

/// Official `getRewardNum`: rewards taken since the last daily boundary.
pub fn reward_num(world: &World, player: Entity) -> u32 {
    let Some(tasks) = world.get::<RandTasks>(player) else {
        return 0;
    };
    let now = world.resource::<WallClock>().now();
    let rules = world
        .get_resource::<DailyRules>()
        .copied()
        .unwrap_or_default();
    if boundaries_crossed(tasks.last_reward, now, rules) == 0 {
        tasks.reward_num
    } else {
        0
    }
}

/// Official `updateRewardNum`.
pub fn record_reward(world: &mut World, player: Entity) {
    let num = reward_num(world, player);
    let now = world.resource::<WallClock>().now();
    if let Some(mut tasks) = world.get_mut::<RandTasks>(player) {
        tasks.reward_num = num + 1;
        // Never back: a later day a rewind left the stamp in keeps counting this reward.
        tasks.last_reward = tasks.last_reward.max(now);
    }
}

/// Official `finishRandTask`'s per-player step: the drop and the count, only under `cap`.
pub fn reward(world: &mut World, player: Entity, drop_id: DropId, cap: u32, payee: Payee) -> bool {
    if reward_num(world, player) >= cap {
        return false;
    }

    let reason = match payee {
        Payee::Host => ActionReasonType::RAND_TASK_HOST,
        Payee::Guest => ActionReasonType::RAND_TASK_GUEST,
    };
    let reason = ActionReason::limited(reason, ItemLimitType::RAND_TASK_DROP);
    grant_drop(world, player, drop_id, reason);
    record_reward(world, player);

    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Harness;

    #[test]
    fn the_reward_count_starts_over_after_the_daily_boundary() {
        let mut harness = Harness::new();
        let player = harness.player;

        record_reward(&mut harness.world, player);
        record_reward(&mut harness.world, player);
        let today = reward_num(&harness.world, player);
        let now = harness.world.resource::<WallClock>().now();
        let tomorrow = UnixMillis(now.0 + 86_400_000);
        harness.world.resource_mut::<WallClock>().set(tomorrow);
        let next_day = reward_num(&harness.world, player);
        record_reward(&mut harness.world, player);

        assert_eq!((today, next_day), (2, 0));
        assert_eq!(reward_num(&harness.world, player), 1);
    }

    #[test]
    fn a_reward_is_paid_and_counted_only_under_the_cap() {
        let mut harness = Harness::new();
        let player = harness.player;
        let drop_id = DropId(1);

        let paid = [0; 3].map(|_| reward(&mut harness.world, player, drop_id, 2, Payee::Host));

        assert_eq!(paid, [true, true, false]);
        assert_eq!(reward_num(&harness.world, player), 2);
    }

    #[test]
    fn rewards_dated_on_a_later_day_count_until_that_day_has_passed() {
        let mut harness = Harness::new();
        let player = harness.player;

        record_reward(&mut harness.world, player);
        let now = harness.world.resource::<WallClock>().now();
        let later = UnixMillis(now.0 + 2 * 86_400_000);
        harness
            .world
            .get_mut::<RandTasks>(player)
            .unwrap()
            .last_reward = later;
        record_reward(&mut harness.world, player);
        harness.world.resource_mut::<WallClock>().set(later);
        let on_that_day = reward_num(&harness.world, player);
        let day_after = UnixMillis(later.0 + 86_400_000);
        harness.world.resource_mut::<WallClock>().set(day_after);

        assert_eq!(on_that_day, 2);
        assert_eq!(reward_num(&harness.world, player), 0);
    }
}
