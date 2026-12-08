//! The owner's Serenitea Pot, player side: realms, formulas, trust rewards, currency, crafting.

pub mod blueprint;
pub mod enter;
pub mod make;
mod persist;
pub mod proto;
pub mod shop;
pub mod snapshot;
#[cfg(test)]
mod testing;
pub mod unlock;
pub mod watchers;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_proto::Command;
use open_shen_types::UnixMillis;

pub use enter::{EnterHome, EnterTarget};
pub use snapshot::trust::{AddHomeExp, HomeExpReason};
pub use snapshot::{ArrangementFacts, HomeSnapshot};
pub use unlock::{FriendEnterHomeOptionChanged, HomeCreated, HomeUnlocksChanged};

/// The pot's currency jar, rewards and friends' homes.
pub const OPEN_STATE: OpenStateId = OpenStateId(1500);
/// The first realm choice and entering the own home.
pub const OPEN_STATE_ENTER: OpenStateId = OpenStateId(1502);
/// The open state after which companionship exp starts accruing.
pub const OPEN_STATE_AVATAR: OpenStateId = OpenStateId(1503);

/// The game's `RANK_HOME` and `RANK_HOME_DATA`.
///
/// A test pins them to the game's burst table.
const RANK_HOME: LoginRank = LoginRank(5300);
const RANK_HOME_DATA: LoginRank = LoginRank(5350);

pub const PLUGIN: Plugin = Plugin { name: "feature-home", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.persist(persist::HOME);
    r.persist(persist::MAKE_COPY);
    r.init_world(unlock::claim_ops);
    r.init_world(|world, _| watchers::install_refreshes(world));
    r.on_player(PlayerPhase::Spawned, on_spawned);
    r.on_player(PlayerPhase::Leaving, blueprint::on_leaving);
    r.on_event::<PlayerEvent>(on_player_event);
    r.on_event::<WallClockRewound>(snapshot::resource::on_clock_rewound);
    r.on_event::<WallClockRewound>(make::on_clock_rewound);
    r.on_request(unlock::on_choose_module);
    r.on_request(unlock::on_module_seen);
    r.on_request(unlock::on_set_friend_option);
    r.on_request(snapshot::resource::on_take_coin);
    r.on_request(snapshot::resource::on_take_fetter);
    r.on_request(snapshot::trust::on_level_reward);
    r.on_request(make::on_make);
    r.on_request(make::on_start);
    r.on_request(make::on_take);
    r.on_request(make::on_take_all);
    r.on_request(make::on_cancel);
    r.on_request(make::on_slot_unlock);
    r.on_request(snapshot::companion::on_talk);
    r.on_request(snapshot::companion::on_reward_get);
    r.on_request(shop::wood::on_info);
    r.on_request(shop::wood::on_exchange);
    r.on_request(blueprint::on_slot_info);
    r.on_request(blueprint::on_set_friend_option);
    r.on_notify(unlock::on_get_comp_info);
    r.on_notify(snapshot::on_get_arrange_count);
    r.on_notify(enter::on_try_enter);
    r.on_notify(blueprint::on_set_option);
    r.on_notify(blueprint::on_delete);
    r.on_notify(blueprint::on_search);
    r.on_notify(blueprint::on_save);
    r.login_notify(RANK_HOME, unlock::notify_comp_info);
    r.login_notify(RANK_HOME_DATA, notify_all);
}

/// The currency timer and the craft finish check.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    snapshot::resource::start_open(world, player);
    snapshot::resource::refresh(world, player);
    make::check_finish(world, player);
}

/// Sends the realm info after the basic and comfort info, in this order.
fn notify_all(world: &mut World, player: Entity) {
    snapshot::notify_arrange_counts(world, player);
    unlock::notify_all_formulas(world, player);
    unlock::notify_all_suites(world, player);
    snapshot::resource::notify(world, player);
    snapshot::companion::notify_all(world, player);
    unlock::notify_all_bgms(world, player);
}

fn on_player_event(world: &mut World, event: &PlayerEvent) {
    match event.kind {
        PlayerEventKind::OpenStateChanged { id, value } if value != 0 => {
            snapshot::resource::on_open_state(world, event.player, id);
        }
        PlayerEventKind::ItemUsed { item, .. } => unlock::on_item_used(world, event.player, item),
        PlayerEventKind::DailyRefresh { .. } => make::on_daily_refresh(world, event.player),
        PlayerEventKind::ItemsObtained { ref items, .. } => {
            let coin = items
                .iter()
                .filter(|line| line.item_id == snapshot::resource::REALM_CURRENCY);
            let count = coin.map(|line| line.count).sum();

            if count > 0 {
                watchers::coin_obtained(world, event.player, count);
            }
        }
        _ => {}
    }
}

pub(crate) fn part_mut<T>(world: &mut World, player: Entity) -> Mut<'_, T>
where
    T: Component<Mutability = bevy_ecs::component::Mutable> + Default,
{
    if world.get::<T>(player).is_none() {
        world.entity_mut(player).insert(T::default());
    }
    world.get_mut::<T>(player).expect("inserted above")
}

pub(crate) fn send_to<M: Command>(world: &mut World, player: Entity, message: M) {
    if let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        send(world, Recipient::Player(uid), message);
    }
}

/// Times are unix seconds.
///
/// Past 2106 they pin at the top.
pub(crate) fn now_secs(world: &World) -> u32 {
    secs(world.resource::<WallClock>().now())
}

pub(crate) fn secs(at: UnixMillis) -> u32 {
    u32::try_from(at.0 / 1000).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_ranks_match_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");

        for (name, rank) in [("RANK_HOME", RANK_HOME), ("RANK_HOME_DATA", RANK_HOME_DATA)] {
            let line = format!("pub const {name}: LoginRank = LoginRank({});", rank.0);
            assert!(burst.contains(&line), "{line}");
        }
    }
}
