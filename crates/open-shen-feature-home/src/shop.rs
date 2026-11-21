//! The owner's copy of the weekend merchant's refresh and spots; the goods live in the home.

use open_shen_ecs::prelude::*;
use open_shen_types::{SceneId, UnixMillis};

use crate::unlock::HomeModuleId;

/// Official `PlayerHomeLimitedShopBin`, written only by `on_refreshed`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct LimitedShopInfo {
    pub last_refresh: UnixMillis,
    pub djinn: Vec<DjinnSpot>,
}

/// Plain values 032 copies out of each `(module_id, DjinnSpot)` of 052's `HomeShopRefreshed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DjinnSpot {
    pub module: HomeModuleId,
    pub scene: SceneId,
    pub block: u32,
    pub index: u32,
}

/// 7.2's comp info has no shop part and official `notifyShopInfo` is empty, so nothing is sent.
pub fn on_refreshed(world: &mut World, owner: Entity, refresh: UnixMillis, djinn: Vec<DjinnSpot>) {
    let info = LimitedShopInfo {
        last_refresh: refresh,
        djinn,
    };
    world.entity_mut(owner).insert(info);
}

pub fn shop_info(world: &World, owner: Entity) -> LimitedShopInfo {
    world
        .get::<LimitedShopInfo>(owner)
        .cloned()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn a_refresh_stores_the_merchant_spots_for_the_owner() {
        let mut harness = Harness::new();
        let spot = DjinnSpot {
            module: HomeModuleId(FREE_MODULE),
            scene: SceneId(2001),
            block: 1,
            index: 3,
        };

        on_refreshed(&mut harness.world, harness.player, NOW, vec![spot]);

        let info = shop_info(&harness.world, harness.player);
        assert_eq!(
            info,
            LimitedShopInfo {
                last_refresh: NOW,
                djinn: vec![spot]
            }
        );
    }
}
