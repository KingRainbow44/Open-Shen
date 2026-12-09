//! Shops, the battle pass and recharge products.

pub mod battle_pass;
pub mod proto;
pub mod recharge;
pub mod save;
pub mod shop;
#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::event::PlayerEvent;
use open_shen_player_core::item::{claim_checked_use_op, claim_use_op};
use open_shen_proto::Command;
use open_shen_resources::ItemUseOp;

pub use battle_pass::{BattlePassWindows, RawSeasonEntry, apply_battle_pass_windows};
pub use recharge::{Product, grant_product};
pub use shop::sheets::{ScheduleReads, ScheduleWindow};
pub use shop::{HomeReads, ShopRules};

pub const PLUGIN: Plugin = Plugin { name: "feature-shop", api: 1, build };

/// The game's burst ranks, pinned to its table by a test.
const RANK_RECHARGE: LoginRank = LoginRank(2800);
const RANK_BATTLE_PASS: LoginRank = LoginRank(3000);

fn build(r: &mut Registrar) {
    r.add(open_shen_player_watcher::PLUGIN);
    r.persist(save::SHOP);
    r.persist(save::BATTLE_PASS);
    r.persist(save::RECHARGE);
    r.init_world(init);
    r.init_world(battle_pass::schedule::init);
    r.on_player(PlayerPhase::Spawned, battle_pass::schedule::on_spawned);
    r.on_player(PlayerPhase::Login, battle_pass::schedule::on_login);
    r.on_event(battle_pass::schedule::on_progressed);
    r.on_event::<PlayerEvent>(battle_pass::schedule::on_player_event);
    r.on_event::<PlayerEvent>(battle_pass::purchase::on_player_event);
    r.on_request(shop::handlers::on_get_shopmall_data);
    r.on_request(shop::handlers::on_get_shop);
    r.on_request(shop::handlers::on_get_shop_batch);
    r.on_request(shop::handlers::on_buy_goods);
    r.on_request(shop::handlers::on_batch_buy_goods);
    r.on_request(shop::handlers::on_mcoin_exchange_hcoin_buy_goods);
    r.on_request(shop::handlers::on_get_activity_shop_sheet_info);
    r.on_request(battle_pass::handlers::on_take_mission_point);
    r.on_request(battle_pass::handlers::on_take_reward);
    r.on_request(battle_pass::handlers::on_take_beyond_mission_point);
    r.on_request(battle_pass::handlers::on_take_beyond_reward);
    r.on_request(battle_pass::handlers::on_set_viewed);
    r.on_notify(battle_pass::handlers::on_set_reward_plan);
    r.on_request(battle_pass::handlers::on_get_product);
    r.on_request(battle_pass::handlers::on_buy_level);
    r.on_player(PlayerPhase::Login, recharge::on_login);
    r.on_event::<PlayerEvent>(recharge::on_player_event);
    r.on_notify(recharge::on_recharge);
    r.on_request(recharge::on_take_resin_card_daily_reward);
    r.login_notify(RANK_RECHARGE, recharge::notify_all);
    r.login_notify(RANK_BATTLE_PASS, battle_pass::handlers::notify_all);
}

/// Keeps the game preset's `[game.shop]` rules.
///
/// A world without one gets the row begin times.
fn init(world: &mut World, _: &WorldInit) {
    world.init_resource::<ShopRules>();
    claim_use_op(world, ItemUseOp::GainCardProduct);
    let hymn = ItemUseOp::UnlockPaidBattlePassNormal;
    claim_checked_use_op(world, hymn, battle_pass::purchase::check_hymn_item);
}

pub(crate) fn send_to<M: Command>(world: &mut World, player: Entity, message: M) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    send(world, Recipient::Player(uid), message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_ranks_match_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");

        for (name, rank) in [
            ("RANK_RECHARGE", RANK_RECHARGE),
            ("RANK_BATTLE_PASS", RANK_BATTLE_PASS),
        ] {
            let line = format!("pub const {name}: LoginRank = LoginRank({});", rank.0);
            assert!(burst.contains(&line), "{line}");
        }
    }
}
