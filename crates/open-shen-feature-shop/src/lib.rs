//! Shops, the battle pass and recharge products.

pub mod proto;
pub mod shop;
#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;

pub use shop::ShopRules;

pub const PLUGIN: Plugin = Plugin {
    name: "feature-shop",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_player_watcher::PLUGIN);
    r.init_world(init);
    r.on_request(shop::handlers::on_get_shopmall_data);
    r.on_request(shop::handlers::on_get_shop);
    r.on_request(shop::handlers::on_buy_goods);
    r.on_request(shop::handlers::on_batch_buy_goods);
    r.on_request(shop::handlers::on_get_activity_shop_sheet_info);
}

/// The game replaces `ShopRules` with the configured one after every plugin's init.
fn init(world: &mut World, _: &WorldInit) {
    world.insert_resource(ShopRules::default());
}
