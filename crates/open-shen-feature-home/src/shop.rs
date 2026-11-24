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

/// 052's roll outside the home: a newer week drops every realm's spot, as `checkRefreshTime`.
pub fn on_spot_rolled(world: &mut World, owner: Entity, refresh: UnixMillis, spot: DjinnSpot) {
    let mut info = shop_info(world, owner);
    if refresh != info.last_refresh {
        info.djinn.clear();
    }
    info.last_refresh = refresh;
    let same_realm = info
        .djinn
        .iter_mut()
        .find(|held| held.module == spot.module);
    match same_realm {
        Some(held) => *held = spot,
        None => info.djinn.push(spot),
    }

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

    fn realm_spot(module: u32, block: u32) -> DjinnSpot {
        DjinnSpot {
            module: HomeModuleId(module),
            scene: SceneId(2000 + module),
            block,
            index: 0,
        }
    }

    #[test]
    fn a_spot_rolled_in_a_newer_week_replaces_every_realms_spot() {
        let mut harness = Harness::new();
        let old = vec![realm_spot(1, 1), realm_spot(2, 1)];
        on_refreshed(&mut harness.world, harness.player, NOW, old);
        let later = UnixMillis(NOW.0 + 1);

        on_spot_rolled(&mut harness.world, harness.player, later, realm_spot(1, 2));

        let info = shop_info(&harness.world, harness.player);
        assert_eq!(info.last_refresh, later);
        assert_eq!(info.djinn, [realm_spot(1, 2)]);
    }

    #[test]
    fn a_spot_rolled_in_the_same_week_replaces_only_its_realms_spot() {
        let mut harness = Harness::new();
        let old = vec![realm_spot(1, 1), realm_spot(2, 1)];
        on_refreshed(&mut harness.world, harness.player, NOW, old);

        on_spot_rolled(&mut harness.world, harness.player, NOW, realm_spot(2, 3));
        on_spot_rolled(&mut harness.world, harness.player, NOW, realm_spot(3, 1));

        let info = shop_info(&harness.world, harness.player);
        assert_eq!(info.last_refresh, NOW);
        assert_eq!(
            info.djinn,
            [realm_spot(1, 1), realm_spot(2, 3), realm_spot(3, 1)]
        );
    }
}
