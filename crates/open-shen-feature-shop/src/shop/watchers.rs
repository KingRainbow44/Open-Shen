//! A purchase reported to the four official watchers of `PlayerBuyShopEvent`.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::table::{Cx, id_set};
use open_shen_player_watcher::{Step, WatcherConfig, report_with, report_with_cx};
use open_shen_resources::{MaterialType, WatcherTriggerType};
use open_shen_types::ItemId;

/// Official `PlayerBuyShopEvent`: `item` is the item sold after rotation, `count` the goods bought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ShopBuy {
    pub shop_type: u32,
    /// The `ShopExcelConfigData` row's own id, not its type.
    pub shop_id: u32,
    pub goods_id: u32,
    pub item: ItemId,
    /// The sold item's material row's type, `None` for an item that is not a material.
    pub material_type: Option<MaterialType>,
    pub count: u32,
}

pub(crate) fn report_buy(world: &mut World, player: Entity, buy: &ShopBuy) {
    let goods = WatcherTriggerType::BuyShopGoods;
    let goods_count = WatcherTriggerType::BuyShopGoodsCount;
    let item_id = WatcherTriggerType::BuyShopItemId;
    let goods_and = WatcherTriggerType::BuyShopGoodsAnd;
    report_with(world, player, goods, buy, buy_shop_goods);
    report_with(world, player, goods_count, buy, buy_shop_goods_count);
    report_with(world, player, item_id, buy, buy_shop_item_id);
    report_with_cx(world, player, goods_and, buy, buy_shop_goods_and);
}

/// Official `BuyShopGoodsWatcher`: p0 shop types, p1 material types; one per purchase.
fn buy_shop_goods(config: &WatcherConfig, buy: &ShopBuy) -> Option<Step> {
    shop_type_matches(config, buy).then_some(Step::Add(1))
}

/// Official `BuyShopGoodsCountWatcher`: the same params, counting the goods bought.
fn buy_shop_goods_count(config: &WatcherConfig, buy: &ShopBuy) -> Option<Step> {
    shop_type_matches(config, buy).then_some(Step::Add(buy.count))
}

/// An empty p1 takes any item; else the item is a material whose type code p1 lists.
fn shop_type_matches(config: &WatcherConfig, buy: &ShopBuy) -> bool {
    if !id_set(config, 0).contains(&buy.shop_type) {
        return false;
    }
    let types = id_set(config, 1);
    let code = buy.material_type.and_then(MaterialType::code);

    types.is_empty() || code.is_some_and(|code| types.contains(&code))
}

/// Official `BuyShopItemIdWatcher`: p0 shop types, p1 item ids; counts the goods bought.
fn buy_shop_item_id(config: &WatcherConfig, buy: &ShopBuy) -> Option<Step> {
    let listed_shop = id_set(config, 0).contains(&buy.shop_type);
    let listed_item = id_set(config, 1).contains(&buy.item.0);
    (listed_shop && listed_item).then_some(Step::Add(buy.count))
}

/// Official `BuyShopGoodsAndWatcher`: p0 the shop id, p1 goods ids, each marked once bought.
fn buy_shop_goods_and(cx: &Cx, config: &WatcherConfig, buy: &ShopBuy) -> Option<Step> {
    let listed = id_set(config, 1);
    let key = buy.goods_id;
    if config.param(0) != Some(buy.shop_id) || !listed.contains(&key) {
        return None;
    }
    let all_bought = listed
        .iter()
        .all(|id| *id == key || cx.vars.contains_key(id));
    let then = all_bought.then(|| cx.cur.saturating_add(1));
    Some(Step::Mark { key, then })
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::state::Vars;
    use open_shen_resources::TypeName;

    use super::*;

    const ARAVINAY: u32 = 516;
    const ARAVINAY_TYPE: u32 = 1086;
    const FIRST: u32 = 516_001;
    const SECOND: u32 = 516_002;
    const SEED: ItemId = ItemId(221_019);

    fn config(kind: WatcherTriggerType, p0: &str, p1: &str) -> WatcherConfig {
        WatcherConfig {
            trigger: TypeName::Known(kind),
            params: [p0, p1, "", "", ""].map(Box::from),
            progress: 1,
        }
    }

    fn buy(goods_id: u32, count: u32) -> ShopBuy {
        ShopBuy {
            shop_type: ARAVINAY_TYPE,
            shop_id: ARAVINAY,
            goods_id,
            item: SEED,
            material_type: Some(MaterialType::HomeSeed),
            count,
        }
    }

    fn and_step(vars: &Vars, config: &WatcherConfig, buy: &ShopBuy) -> Option<Step> {
        let world = World::new();
        let cx = Cx {
            world: &world,
            player: Entity::PLACEHOLDER,
            cur: 0,
            vars,
        };
        buy_shop_goods_and(&cx, config, buy)
    }

    #[test]
    fn buy_shop_goods_counts_one_per_purchase_in_a_listed_shop_type() {
        let listed = config(WatcherTriggerType::BuyShopGoods, "1002;1086", "");
        let other = config(WatcherTriggerType::BuyShopGoods, "1002", "");

        assert_eq!(buy_shop_goods(&listed, &buy(FIRST, 3)), Some(Step::Add(1)));
        assert_eq!(buy_shop_goods(&other, &buy(FIRST, 3)), None);
    }

    #[test]
    fn buy_shop_goods_count_adds_the_goods_bought() {
        let listed = config(WatcherTriggerType::BuyShopGoodsCount, "1086", "");

        assert_eq!(
            buy_shop_goods_count(&listed, &buy(FIRST, 3)),
            Some(Step::Add(3))
        );
    }

    #[test]
    fn a_row_naming_material_types_counts_only_a_material_of_a_listed_type() {
        let goods = config(WatcherTriggerType::BuyShopGoods, "1086", "33");
        let count = config(WatcherTriggerType::BuyShopGoodsCount, "1086", "31;42");
        let rod = ShopBuy {
            material_type: Some(MaterialType::FishRod),
            ..buy(FIRST, 1)
        };
        let weapon = ShopBuy {
            material_type: None,
            ..buy(FIRST, 1)
        };

        assert_eq!(buy_shop_goods(&goods, &rod), Some(Step::Add(1)));
        assert_eq!(buy_shop_goods(&goods, &buy(FIRST, 1)), None);
        assert_eq!(buy_shop_goods(&goods, &weapon), None);
        assert_eq!(
            buy_shop_goods_count(&count, &buy(FIRST, 2)),
            Some(Step::Add(2))
        );
    }

    #[test]
    fn a_row_naming_post_3_4_material_types_counts_them_by_their_7_2_codes() {
        let goods = config(WatcherTriggerType::BuyShopGoods, "1086", "53;57");
        let theme = ShopBuy {
            material_type: Some(MaterialType::MusicGameBookTheme),
            ..buy(FIRST, 1)
        };
        let unknown = ShopBuy {
            material_type: Some(MaterialType::Other),
            ..buy(FIRST, 1)
        };

        assert_eq!(buy_shop_goods(&goods, &theme), Some(Step::Add(1)));
        assert_eq!(buy_shop_goods(&goods, &unknown), None);
    }

    #[test]
    fn buy_shop_item_id_needs_the_shop_type_and_the_item() {
        let kind = WatcherTriggerType::BuyShopItemId;
        let listed = config(kind, "1086", "221019");
        let other_item = config(kind, "1086", "221020");
        let other_shop = config(kind, "2002", "221019");

        assert_eq!(
            buy_shop_item_id(&listed, &buy(FIRST, 2)),
            Some(Step::Add(2))
        );
        assert_eq!(buy_shop_item_id(&other_item, &buy(FIRST, 2)), None);
        assert_eq!(buy_shop_item_id(&other_shop, &buy(FIRST, 2)), None);
    }

    #[test]
    fn buy_shop_goods_and_adds_one_once_every_listed_goods_was_bought() {
        let kind = WatcherTriggerType::BuyShopGoodsAnd;
        let both = config(kind, "516", "516001,516002");
        let elsewhere = config(kind, "517", "516001,516002");
        let first_bought = Vars::from([(FIRST, 0)]);
        let mark_first = Step::Mark {
            key: FIRST,
            then: None,
        };
        let mark_second_and_add = Step::Mark {
            key: SECOND,
            then: Some(1),
        };

        let first = and_step(&Vars::new(), &both, &buy(FIRST, 1));
        let second = and_step(&first_bought, &both, &buy(SECOND, 1));
        assert_eq!(
            (first, second),
            (Some(mark_first), Some(mark_second_and_add))
        );
        assert_eq!(and_step(&first_bought, &both, &buy(516_003, 1)), None);
        assert_eq!(and_step(&first_bought, &elsewhere, &buy(SECOND, 1)), None);
    }
}
