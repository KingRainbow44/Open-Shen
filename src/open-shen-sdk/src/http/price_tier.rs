//! `listPriceTier`'s tiers, from the `priceTier` of the recharge products the mall lists.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use open_shen_resources::{Area, LoadError, ResourcePack, ResourcesConfig};
use serde_json::{Value, json};
use tracing::warn;

/// `Tier_N` in US cents: `N * 100 - 1` for 1 to 50, 9999 for 60, `None` for any other id.
pub(crate) fn tier_cents(tier_id: &str) -> Option<u32> {
    let digits = tier_id.strip_prefix("Tier_")?;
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

/// One per distinct id, cheapest first, unpriced ids skipped; the client drops an object `t_price`.
pub(crate) fn tier_list<'a>(tier_ids: impl IntoIterator<Item = &'a str>) -> Value {
    let distinct: BTreeSet<&str> = tier_ids.into_iter().collect();
    let mut priced = BTreeMap::new();
    for tier_id in distinct {
        match tier_cents(tier_id) {
            Some(cents) => {
                priced.insert(cents, tier_id);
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

/// Blocking: reads `Area::Shop` only, for the mcoin and card products.
pub(crate) fn load_tiers(pack_path: PathBuf) -> Result<Value, LoadError> {
    let config = ResourcesConfig { path: pack_path };
    let pack = ResourcePack::load(&config, &[Area::Shop])?;
    let shop = pack.shop();
    let mcoin = shop
        .mcoin_products
        .iter()
        .map(|row| row.price_tier.as_str());
    let card = shop.card_products.iter().map(|row| row.price_tier.as_str());
    Ok(tier_list(mcoin.chain(card)))
}

#[cfg(test)]
mod tests {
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
        for tier_id in mcoin.chain(card) {
            assert!(tier_cents(tier_id).is_some(), "{tier_id} has no price");
        }

        let tiers = load_tiers(config.path).unwrap();
        let ids: Vec<_> = tiers
            .as_array()
            .unwrap()
            .iter()
            .map(|tier| tier["tier_id"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids,
            [
                "Tier_1", "Tier_5", "Tier_15", "Tier_30", "Tier_50", "Tier_60"
            ]
        );
    }
}
