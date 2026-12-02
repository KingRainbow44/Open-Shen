//! Shops and goods: refresh cycles, rotating goods, visibility, buying, sheets and the requests.

pub mod buy;
pub mod goods;
pub(crate) mod handlers;
pub mod refresh;
pub mod rotate;
pub mod sheets;
pub(crate) mod watchers;

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_types::UnixMillis;

/// Purchases by goods id; a record of goods the pack no longer has is kept.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ShopRecords {
    pub goods: BTreeMap<u32, GoodsRecord>,
}

/// Official `ShopGoodsRecord`: the count as of `last_buy`, before any cycle reset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GoodsRecord {
    pub bought: u32,
    pub last_buy: UnixMillis,
}

/// From `[game.shop]`; `rotate_anchor` replaces every rotating row's own begin time.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShopRules {
    pub rotate_anchor: Option<UnixMillis>,
    /// A client purchase completes at once and for free; off, it is refused with 661.
    pub free_recharge: bool,
}

/// The trust rank the realm depot reads; until the seam installs it the rank reads 0.
#[derive(Resource, Clone, Copy)]
pub struct HomeReads {
    pub level: fn(&World, Entity) -> u32,
}

impl Default for ShopRules {
    fn default() -> Self {
        Self {
            rotate_anchor: None,
            free_recharge: true,
        }
    }
}
