//! Rewards checked against the bag then granted, with city and tribe exp split off.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::{ActionReasonType, ItemParam};
use open_shen_resources::formula::reward;
use open_shen_types::{ItemCount, Retcode, RewardId};
use tracing::warn;

use crate::natlan::tribal::{self, TribeId};
use crate::{CityId, city::reputation};

/// A checked reward: bag lines, city and tribe exp lines, and every line for the reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RewardPlan {
    pub reward: RewardId,
    pub bag: Vec<ItemCount>,
    pub city_exp: Vec<(CityId, u32)>,
    pub tribe_exp: Vec<(TribeId, u32)>,
    pub shown: Vec<ItemCount>,
    pub reason: ActionReason,
}

impl Default for RewardPlan {
    fn default() -> Self {
        Self {
            reward: RewardId(0),
            bag: Vec::new(),
            city_exp: Vec::new(),
            tribe_exp: Vec::new(),
            shown: Vec::new(),
            reason: ActionReason::new(ActionReasonType::default()),
        }
    }
}

impl RewardPlan {
    pub fn item_list(&self) -> Vec<ItemParam> {
        self.shown
            .iter()
            .map(|line| ItemParam {
                item_id: line.item.0,
                count: line.count,
                ..ItemParam::default()
            })
            .collect()
    }
}

/// Checks the reward against the bag.
///
/// Player-core stores no city or tribe exp item, so those lines are split off for `pay`.
pub(crate) fn check(
    world: &mut World,
    player: Entity,
    reward_id: RewardId,
    reason: impl Into<ActionReason>,
) -> Result<RewardPlan, Retcode> {
    let plan = split(world, reward_id, reason.into())?;
    if !plan.bag.is_empty() {
        item::check_grant(world, player, &plan.bag, plan.reason).map_err(|code| Retcode(code.0))?;
    }

    Ok(plan)
}

/// Grants the reward without the bag check.
///
/// An unknown reward pays nothing.
pub(crate) fn grant(
    world: &mut World,
    player: Entity,
    reward_id: RewardId,
    reason: impl Into<ActionReason>,
) -> Vec<ItemCount> {
    let Ok(plan) = split(world, reward_id, reason.into()) else {
        return Vec::new();
    };
    pay(world, player, &plan);

    plan.shown
}

fn split(world: &World, reward_id: RewardId, reason: ActionReason) -> Result<RewardPlan, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let shown = reward::items(&data, reward_id).map_err(|error| {
        warn!("reward {}: {error}", reward_id.0);
        Retcode::NOT_FOUND_CONFIG
    })?;

    let mut plan = RewardPlan {
        reward: reward_id,
        shown: shown.clone(),
        reason,
        ..RewardPlan::default()
    };
    for line in shown {
        if let Some(city) = reputation::city_of_exp_item(&data, line.item) {
            plan.city_exp.push((city, line.count));
        } else if let Some(tribe) = tribal::tribe_of_exp_item(&data, line.item) {
            plan.tribe_exp.push((tribe, line.count));
        } else {
            plan.bag.push(line);
        }
    }

    Ok(plan)
}

/// Pays a checked plan.
///
/// Nothing is paid when the reward's item limit refuses it.
pub(crate) fn pay(world: &mut World, player: Entity, plan: &RewardPlan) {
    if !item::check_and_record_reward(world, player, plan.reward, plan.reason.item_limit) {
        return;
    }

    if !plan.bag.is_empty() {
        item::grant(world, player, &plan.bag, plan.reason);
    }
    for &(city, exp) in &plan.city_exp {
        reputation::add_exp(world, player, city, exp);
    }
    for &(tribe, exp) in &plan.tribe_exp {
        tribal::add_exp(world, player, tribe, exp);
    }
}
