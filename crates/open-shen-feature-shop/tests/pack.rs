use open_shen_feature_shop::shop::goods::pre_goods_ids;
use open_shen_feature_shop::shop::rotate::selling_item;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_resources::{
    Area, LocalTime, RecommendCondType, ResourcePack, ResourcesConfig, ShopPrecondition,
};
use open_shen_types::{RewardId, TimeZone};

fn real_pack() -> Option<ResourcePack> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let config = ResourcesConfig { path: pack.into() };

    Some(ResourcePack::load(&config, &[Area::Shop]).unwrap())
}

#[test]
fn every_7_2_rotating_goods_row_sells_one_of_its_list_in_november_2026() {
    let Some(data) = real_pack() else {
        return;
    };

    let tables = data.shop();
    let now = LocalTime::parse("2026-11-21 12:00:00")
        .unwrap()
        .in_zone(TimeZone::default());
    let rotating: Vec<_> = tables
        .goods
        .iter()
        .filter(|row| row.rotate_id != 0)
        .collect();

    assert_eq!(rotating.len(), 7);
    for row in rotating {
        let list = tables.rotate_list(row.rotate_id);
        let item = selling_item(row, &list, None, now, DailyRules::default());
        assert!(
            item.is_some_and(|item| list.contains(&item)),
            "goods {}",
            row.goods_id
        );
    }
}

#[test]
fn the_7_2_battle_pass_rewards_and_schedule_read_their_scrambled_keys() {
    let Some(data) = real_pack() else {
        return;
    };

    let tables = data.shop();
    let schedule = tables.battle_pass_schedules.get(7200).unwrap();
    let rows = tables.battle_pass_rewards.get(50);
    let top = rows
        .iter()
        .find(|row| row.index_id == schedule.level_reward_index_id)
        .unwrap();

    assert_eq!((schedule.mail_config_id, schedule.mail_day_count), (14, 39));
    assert_eq!(schedule.cycle_point_upper_limit, 10000);
    assert_eq!(top.free_reward_id_list, [RewardId(1001050)]);
    assert_eq!(
        top.paid_reward_id_list,
        [RewardId(1001150), RewardId(1010050)]
    );
}

#[test]
fn the_7_2_welkin_card_has_a_product_id() {
    let Some(data) = real_pack() else {
        return;
    };

    let product = data.shop().product_id(101);

    assert!(product.is_some_and(|id| !id.is_empty()));
}

#[test]
fn the_7_2_recommend_tab_lists_the_welkin_card_from_level_1() {
    let Some(data) = real_pack() else {
        return;
    };

    let row = data.shop().mall_recommends.get(1).unwrap();

    assert_eq!(row.config_id_vec, [101]);
    assert_eq!(row.cond_vec[0].cond_type, RecommendCondType::PlayerLevelGe);
    assert_eq!(row.cond_vec[0].param, "1");
}

#[test]
fn the_7_2_realm_depot_limits_city_discounts_and_single_limits_read_their_keys() {
    let Some(data) = real_pack() else {
        return;
    };

    let tables = data.shop();
    let depot = tables.goods.get(213202).unwrap();
    let grocery = tables.shops.get(1004).unwrap();
    let special = tables.special_keys.get(201013).unwrap();

    assert_eq!(depot.limit_strategy_list[0].limit_num, 20);
    assert_eq!(depot.precondition_param, 1);
    assert_eq!(
        (grocery.city_discount_level, grocery.scoin_discount_rate),
        (4, 90)
    );
    assert_eq!(special.single_limit, 300);
}

#[test]
fn the_7_2_souvenir_and_bargain_goods_wait_on_their_pre_goods() {
    let Some(data) = real_pack() else {
        return;
    };

    let goods = &data.shop().goods;
    let souvenir = goods.get(201013).unwrap();
    let bargain = goods.get(102506).unwrap();

    assert_eq!(souvenir.precondition, ShopPrecondition::Rest);
    let expected: Vec<u32> = (201001..=201012).collect();
    assert_eq!(pre_goods_ids(goods, souvenir), expected);
    assert_eq!(bargain.precondition, ShopPrecondition::Specify);
    assert_eq!(pre_goods_ids(goods, bargain), [102505]);
}
