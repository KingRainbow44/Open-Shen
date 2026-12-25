//! The popups that tell what a Mystery Cache just did to the run.

use open_shen_ecs::prelude::*;
use open_shen_proto::Command;
use open_shen_proto::game::role_combat_chance_result::Detail;
use open_shen_proto::game::{
    AvatarAvailableCountResult, AvatarResult, CoinResult, MarkAvatarResult,
    RoleCombatBonusRebateNotify, RoleCombatChanceEffect, RoleCombatChanceEffectNotify,
    RoleCombatChanceResult, RoleCombatChanceResultNotify,
};
use open_shen_types::AvatarId;

use crate::handlers::run;
use crate::run::cast::CastSource;
use crate::wire::guid_of;

/// What one effect of a cache just did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CacheResult {
    pub(crate) chance: u32,
    pub(crate) effect: u32,
    pub(crate) change: CacheChange,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CacheChange {
    /// What the run gets, or loses below 0.
    Coin(i64),
    Joined(Vec<CastSource>),
    /// Back to the Alternate Cast.
    Recalled(Vec<CastSource>),
    /// Members with vigor again.
    Restored(Vec<CastSource>),
    Marked(Vec<AvatarId>),
}

impl CacheChange {
    pub(crate) fn coin(&self) -> i64 {
        match self {
            Self::Coin(coin) => *coin,
            _ => 0,
        }
    }

    fn is_gain(&self) -> bool {
        match self {
            Self::Coin(coin) => *coin > 0,
            Self::Recalled(_) => false,
            Self::Joined(_) | Self::Restored(_) | Self::Marked(_) => true,
        }
    }
}

/// The effects of the run's own caches, sent at login and with each new cache.
///
/// The client looks a popup's title up in this list, so it has to come first.
pub(crate) fn notify_effects(world: &mut World, player: Entity) {
    let tables = world.resource::<GameData>().0.clone();
    let effect_list: Vec<_> = run(world, player)
        .into_iter()
        .flat_map(|run| &run.chances)
        .filter_map(|chance| tables.role_combat().chances.get(*chance))
        .flat_map(|chance| {
            chance
                .effect_ids
                .iter()
                .map(|effect| RoleCombatChanceEffect {
                    chance_id: chance.id,
                    effect_id: *effect,
                    ..RoleCombatChanceEffect::default()
                })
        })
        .collect();
    if effect_list.is_empty() {
        return;
    }

    let notify = RoleCombatChanceEffectNotify {
        effect_list,
        ..RoleCombatChanceEffectNotify::default()
    };
    send_to(world, player, notify);
}

/// One popup for each result. The client leaves out the ones without a coin or a character.
pub(crate) fn notify_results(world: &mut World, player: Entity, results: &[CacheResult]) {
    if results.is_empty() {
        return;
    }

    let notify = RoleCombatChanceResultNotify {
        result_list: results
            .iter()
            .map(|result| RoleCombatChanceResult {
                chance_id: result.chance,
                effect_id: result.effect,
                is_add: result.change.is_gain(),
                detail: Some(detail(world, player, &result.change)),
                ..RoleCombatChanceResult::default()
            })
            .collect(),
        ..RoleCombatChanceResultNotify::default()
    };
    send_to(world, player, notify);
}

/// "External Audience Support received": what `supporter` gave back of an event's cost.
pub(crate) fn notify_rebate(world: &mut World, player: Entity, supporter: CastSource, coin: u32) {
    let Some(guid) = guid_of(world, player, supporter) else {
        return;
    };

    let notify = RoleCombatBonusRebateNotify {
        avatar_guid: guid.0,
        coin,
        ..RoleCombatBonusRebateNotify::default()
    };
    send_to(world, player, notify);
}

fn detail(world: &World, player: Entity, change: &CacheChange) -> Detail {
    let guids = |sources: &[CastSource]| -> Vec<u64> {
        sources
            .iter()
            .filter_map(|source| guid_of(world, player, *source))
            .map(|guid| guid.0)
            .collect()
    };

    match change {
        CacheChange::Coin(coin) => Detail::CoinResult(CoinResult {
            coin: u32::try_from(coin.unsigned_abs()).unwrap_or(u32::MAX),
            ..CoinResult::default()
        }),
        CacheChange::Joined(sources) | CacheChange::Recalled(sources) => {
            Detail::AvatarResult(AvatarResult {
                avatar_guid_list: guids(sources),
                ..AvatarResult::default()
            })
        }
        CacheChange::Restored(sources) => {
            Detail::AvatarAvailableCountResult(AvatarAvailableCountResult {
                avatar_guid_list: guids(sources),
                ..AvatarAvailableCountResult::default()
            })
        }
        CacheChange::Marked(avatars) => Detail::MarkAvatarResult(MarkAvatarResult {
            avatar_id_list: avatars.iter().map(|avatar| avatar.0).collect(),
            ..MarkAvatarResult::default()
        }),
    }
}

fn send_to<C: Command>(world: &mut World, player: Entity, notify: C) {
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        send(world, Recipient::Player(uid), notify);
    }
}
