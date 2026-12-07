//! `listPriceTier`'s tiers, from the `priceTier` of the recharge and battle pass products.

use std::collections::BTreeSet;

use open_shen_resources::ResourcePack;
use serde_json::{Value, json};
use tracing::warn;

/// `Tier_N` and `Tier_bp_N` in US cents: `N * 100 - 1` for 1 to 50, 9999 for 60, else `None`.
pub(crate) fn tier_cents(tier_id: &str) -> Option<u32> {
    let digits = tier_id.strip_prefix("Tier_")?;
    let digits = digits.strip_prefix("bp_").unwrap_or(digits);
    if digits.starts_with(['0', '+']) {
        return None;
    }

    let tier: u32 = digits.parse().ok()?;
    match tier {
        1..=50 => Some(tier * 100 - 1),
        60 => Some(9999),
        _ => None,
    }
}

/// One per distinct id, cheapest first, unpriced ids skipped.
///
/// The client drops an object `t_price`.
pub(crate) fn tier_list<'a>(tier_ids: impl IntoIterator<Item = &'a str>) -> Value {
    let distinct: BTreeSet<&str> = tier_ids.into_iter().collect();
    let mut priced = BTreeSet::new();
    for tier_id in distinct {
        match tier_cents(tier_id) {
            Some(cents) => {
                priced.insert((cents, tier_id));
            }
            None => {
                warn!("price tier {tier_id:?} has no USD price, so its products are not listed")
            }
        }
    }

    let tiers = priced
        .into_iter()
        .map(|(cents, tier_id)| {
            json!({
                "tier_id": tier_id,
                "t_price": [{
                    "price": cents.to_string(),
                    "currency": "USD",
                    "symbol": "$",
                    "country": "US",
                }],
            })
        })
        .collect();

    Value::Array(tiers)
}

/// The mcoin, card and battle pass products' tiers.
///
/// The pack must hold `Area::Shop`.
pub(crate) fn pack_tiers(pack: &ResourcePack) -> Value {
    let shop = pack.shop();
    let mcoin = shop
        .mcoin_products
        .iter()
        .map(|row| row.price_tier.as_str());
    let card = shop.card_products.iter().map(|row| row.price_tier.as_str());
    let play = shop
        .battle_pass_products()
        .map(|row| row.price_tier.as_str());

    tier_list(mcoin.chain(card).chain(play))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{Area, ResourcesConfig};
    use serde_json::json;

    use super::*;

    #[test]
    fn tier_cents_follows_the_usd_ladder() {
        assert_eq!(tier_cents("Tier_1"), Some(99));
        assert_eq!(tier_cents("Tier_30"), Some(2999));
        assert_eq!(tier_cents("Tier_50"), Some(4999));
        assert_eq!(tier_cents("Tier_60"), Some(9999));
        let unpriced_ids = [
            "Tier_0", "Tier_51", "Tier_59", "Tier_61", "Tier_x", "5", "", "Tier_05", "Tier_+5",
        ];
        for unpriced in unpriced_ids {
            assert_eq!(tier_cents(unpriced), None, "{unpriced}");
        }
    }

    #[test]
    fn a_battle_pass_discount_tier_follows_the_same_ladder() {
        assert_eq!(tier_cents("Tier_bp_5"), Some(499));
        assert_eq!(tier_cents("Tier_bp_15"), Some(1499));
        let unpriced_ids = [
            "Tier_bp_",
            "Tier_bp_05",
            "Tier_bp_61",
            "Tier_ugcbp_5",
            "Tier_bp5",
        ];
        for unpriced in unpriced_ids {
            assert_eq!(tier_cents(unpriced), None, "{unpriced}");
        }
    }

    #[test]
    fn two_tiers_of_one_price_are_both_listed() {
        let tiers = tier_list(["Tier_bp_5", "Tier_5"]);
        let ids: Vec<_> = tiers
            .as_array()
            .unwrap()
            .iter()
            .map(|tier| tier["tier_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["Tier_5", "Tier_bp_5"]);
    }

    #[test]
    fn a_tier_entry_carries_its_price_in_cents() {
        let expected = json!([{
            "tier_id": "Tier_5",
            "t_price": [{ "price": "499", "currency": "USD", "symbol": "$", "country": "US" }],
        }]);
        assert_eq!(tier_list(["Tier_5"]), expected);
    }

    #[test]
    fn tiers_are_distinct_cheapest_first_and_unpriced_ones_are_skipped() {
        let tiers = tier_list(["Tier_60", "Tier_5", "Tier_99", "Tier_5", "Tier_15"]);
        let ids: Vec<_> = tiers
            .as_array()
            .unwrap()
            .iter()
            .map(|tier| tier["tier_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["Tier_5", "Tier_15", "Tier_60"]);
    }

    #[test]
    fn every_product_tier_of_the_test_pack_has_a_price() {
        let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };
        let config = ResourcesConfig { path: pack.into() };
        let shop_pack = ResourcePack::load(&config, &[Area::Shop]).unwrap();
        let shop = shop_pack.shop();
        let mcoin = shop.mcoin_products.iter().map(|row| &row.price_tier);
        let card = shop.card_products.iter().map(|row| &row.price_tier);
        let play = shop.battle_pass_products().map(|row| &row.price_tier);
        for tier_id in mcoin.chain(card).chain(play) {
            assert!(tier_cents(tier_id).is_some(), "{tier_id} has no price");
        }

        let tiers = pack_tiers(&shop_pack);
        let ids: Vec<_> = tiers
            .as_array()
            .unwrap()
            .iter()
            .map(|tier| tier["tier_id"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids,
            [
                "Tier_1",
                "Tier_5",
                "Tier_bp_5",
                "Tier_10",
                "Tier_12",
                "Tier_15",
                "Tier_bp_15",
                "Tier_20",
                "Tier_30",
                "Tier_50",
                "Tier_60"
            ]
        );
    }
}
