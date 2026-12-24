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

/// Purchases by goods id, keeping a record of goods the pack no longer has.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ShopRecords {
    pub goods: BTreeMap<u32, GoodsRecord>,
}

/// The count as of `last_buy`, before any cycle reset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GoodsRecord {
    pub bought: u32,
    pub last_buy: UnixMillis,
}

/// From `[game.shop]`.
///
/// `rotate_anchor` replaces every rotating row's own begin time.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShopRules {
    pub rotate_anchor: Option<UnixMillis>,
    /// A client purchase completes at once and for free, and when off it is refused with 661.
    pub free_recharge: bool,
    /// The pack's battle pass seasons run while no calendar entry does.
    pub automatic_battle_pass: bool,
}

/// The trust rank the realm depot reads, which is 0 until the seam installs it.
#[derive(Resource, Clone, Copy)]
pub struct HomeReads {
    pub level: fn(&World, Entity) -> u32,
}

impl Default for ShopRules {
    fn default() -> Self {
        Self {
            rotate_anchor: None,
            free_recharge: true,
            automatic_battle_pass: true,
        }
    }
}
