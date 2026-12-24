//! Test-only shop tables over made-up items, and a `Harness` with one restored level 30 player.

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::basic::cond::{CondKind, register_cond};
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::set_prop;
use open_shen_player_core::intent::{SendMail, SendOverflowMail};
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_watcher::report;
use open_shen_proto::Packet;
use open_shen_proto::game::{ActionReasonType, ShopGoods};
use open_shen_resources::{
    ActivityShopOverallRow, ActivityShopSheetCond, ActivityShopSheetCondType, ActivityShopSheetRow,
    AvatarTables, BattlePassLevelRow, BattlePassMissionRefresh, BattlePassMissionRow,
    BattlePassRewardRow, BattlePassScheduleRow, CardProductType, ConstValueRow, ConstValues,
    DropTables, ItemTables, ItemUse, ItemUseOp, LimitStrategy, LocalTime, MaterialRow,
    MaterialType, MultiTable, OpenStateRow, ProductCardRow, ProductIdRow, ProductMcoinRow,
    ProductPlayRow, ProductPlayType, RecommendCond, RecommendCondType, ResourcePack, RewardPlan,
    RewardPlanOption, RewardRow, ShopGoodsRow, ShopPrecondition, ShopRefreshType, ShopRotateRow,
    ShopRow, ShopSpecialKeysRow, ShopTables, ShopmallEntranceRow, ShopmallRecommendRow, Table,
    TriggerConfig, TypeName, WatcherTables, WatcherTriggerType, WeaponRow, WeaponTables,
};
use open_shen_types::{
    ClientSeq, ItemCount, ItemId, ItemType, RewardId, TimeZone, Uid, UnixMillis,
};

use crate::battle_pass::{BattlePass, RawSeasonEntry, apply_battle_pass_windows};
use crate::shop::sheets::{ScheduleReads, ScheduleWindow};
use crate::shop::{GoodsRecord, HomeReads, ShopRecords};

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC, a Wednesday.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);

pub(crate) const PAIMON: u32 = 1001;
pub(crate) const CITY: u32 = 1002;
pub(crate) const CARD_SHOP: u32 = 2000;
pub(crate) const SELL_OUT_SHOP: u32 = 3000;
pub(crate) const RECOMMEND: u32 = 900;
/// `SHOP_TYPE_ACTIVITY_ASTER`, sold by an old and a current activity schedule.
pub(crate) const ACTIVITY_SHOP: u32 = 1037;
pub(crate) const ACTIVITY_SCHEDULE: u32 = 2_001_001;
pub(crate) const OLD_ACTIVITY_SCHEDULE: u32 = 2_001_000;
/// Opens on the schedule's first day.
pub(crate) const FIRST_SHEET: u32 = 1;
/// Opens on the schedule's third day.
pub(crate) const THIRD_DAY_SHEET: u32 = 2;
/// Opens on the schedule's eighth day, hidden before.
pub(crate) const LATER_SHEET: u32 = 3;
/// Opens on the schedule's eighth day, shown before.
pub(crate) const PREVIEW_SHEET: u32 = 4;
/// One gem each in the activity shop, on the first, later and preview sheets.
pub(crate) const ACTIVITY_GOODS: u32 = 300_001;
pub(crate) const LATER_GOODS: u32 = 300_002;
pub(crate) const PREVIEW_GOODS: u32 = 300_003;
const MCOIN_SHOP: u32 = 903;
pub(crate) const CITY_OPEN_STATE: u32 = 1002;
/// `SHOP_TYPE_HOME`, the realm depot.
pub(crate) const DEPOT: u32 = 1048;
pub(crate) const BATCH_LIMIT_IN_TESTS: u32 = 3;

pub(crate) const MORA: ItemId = ItemId(202);
pub(crate) const GEM: ItemId = ItemId(9001);
pub(crate) const LIMITED_ITEM: ItemId = ItemId(9101);
pub(crate) const CARD_A_ITEM: ItemId = ItemId(9102);
pub(crate) const CARD_B_ITEM: ItemId = ItemId(9103);
pub(crate) const ROTATE_LIST: [ItemId; 3] = [ItemId(9201), ItemId(9202), ItemId(9203)];

/// 100 Mora and 3 gems for 2 items, 5 a day, at most 4 a buy.
pub(crate) const LIMITED: u32 = 100_001;
pub(crate) const EXPIRED: u32 = 100_002;
/// Needs adventure rank 40.
pub(crate) const HIGH_LEVEL: u32 = 100_003;
/// Monthly from 2020-10-01, one a month for a gem.
pub(crate) const ROTATING: u32 = 100_004;
pub(crate) const CITY_GOODS: u32 = 100_005;
/// One gem each, unlimited.
pub(crate) const CARD_A: u32 = 200_001;
pub(crate) const CARD_B: u32 = 200_002;
/// One gem each, one and two to buy.
pub(crate) const SELL_OUT_A: u32 = 400_001;
pub(crate) const SELL_OUT_B: u32 = 400_002;
/// One `REALM_CURRENCY` each from trust rank 1, one a day, and three from `DEPOT_RAISED_AT`.
pub(crate) const DEPOT_GOODS: u32 = 500_001;
pub(crate) const REALM_CURRENCY: ItemId = ItemId(204);
pub(crate) const DEPOT_RAISED_AT: u32 = 10;
/// One gem each, with one of the three to buy, and `PICK_ONE_HIDDEN` shows from adventure rank 40.
pub(crate) const PICK_ONE_SHOP: u32 = 3001;
pub(crate) const PICK_ONE_A: u32 = 600_001;
pub(crate) const PICK_ONE_B: u32 = 600_002;
pub(crate) const PICK_ONE_HIDDEN: u32 = 600_003;
/// 1000 Mora in `CITY`, which takes 90 percent from its city's reputation level `DISCOUNT_LEVEL`.
pub(crate) const DISCOUNTED: u32 = 100_006;
pub(crate) const DISCOUNT_CITY: u32 = 1;
pub(crate) const DISCOUNT_LEVEL: u32 = 4;
/// One gem each: `REST_PRE` one to buy, `SPECIFY_GOODS` after it, `REST_GOODS` after both.
pub(crate) const REST_SHOP: u32 = 3002;
pub(crate) const REST_PRE: u32 = 700_001;
pub(crate) const SPECIFY_GOODS: u32 = 700_002;
pub(crate) const REST_GOODS: u32 = 700_003;
/// A card for 600 music game book coins, the price of every 7.2 `SHOP_TYPE_MUSIC_GAME_BOOK` goods.
pub(crate) const MUSIC_BOOK_SHOP: u32 = 2200;
pub(crate) const MUSIC_BOOK_GOODS: u32 = 700_004;
pub(crate) const MUSIC_BOOK_COIN: ItemId = ItemId(207);
/// A pose for one pose shop coin, the price of every 7.2 `SHOP_TYPE_NPC_WOLF_POSE` goods.
pub(crate) const POSE_SHOP: u32 = 2100;
pub(crate) const POSE_GOODS: u32 = 700_005;
pub(crate) const POSE_COIN: ItemId = ItemId(206);
/// A card for 160 Primogems, the price of a 7.2 `Intertwined Fate` in Paimon's Bargains.
pub(crate) const PRIMOGEM_SHOP: u32 = 2300;
pub(crate) const PRIMOGEM_GOODS: u32 = 700_006;
pub(crate) const PRIMOGEM_PRICE: u32 = 160;
const ROTATE_ID: u32 = 77;

pub(crate) const SCHEDULE: u32 = 7200;
pub(crate) const OLD_SCHEDULE: u32 = 7100;
/// Its `levelRewardIndexId` is plan 2, as 7.2's schedules 2000 to 2800.
pub(crate) const PLAN_2_SCHEDULE: u32 = 2000;
/// Carries a `Server/BattlePassRewardPlan.json` row: plan 2 on each of its options.
pub(crate) const PLANNED_SCHEDULE: u32 = 7300;
/// Value and flag of each planned option, as server-only rows run: values repeat, one is 0.
pub(crate) const PLANNED_OPTIONS: [(u32, bool); 3] = [(10, true), (10, true), (0, false)];
/// A `Server/BattlePassRewardPlan.json` row whose options default to plans 1 and 2.
pub(crate) const TWO_PLAN_SCHEDULE: u32 = 7400;
pub(crate) const MAIL_CONFIG: u32 = 14;
pub(crate) const OVER_LIMIT_MAIL: u32 = 6;
/// Levels 0 to 3, 1000 points each.
pub(crate) const MAX_LEVEL: u32 = 3;
pub(crate) const LEVEL_COST: u32 = 150;
pub(crate) const CYCLE_POINT_CAP: u32 = 1000;
pub(crate) const DAILY_MISSION: u32 = 1001;
/// 1500 points, one level and a half.
pub(crate) const SCHEDULE_MISSION: u32 = 1002;
pub(crate) const OLD_MISSION: u32 = 1003;
pub(crate) const CROSS_MISSION: u32 = 1004;
pub(crate) const CYCLE_MISSION: u32 = 1005;
pub(crate) const DISUSED_MISSION: u32 = 1006;
/// `TWO_PLAN_SCHEDULE`'s, with no `progress`: finished the moment its watcher is added.
pub(crate) const ZERO_MISSION: u32 = 1007;
/// Level 1: 10 gems free, one limited item and a gem paid. Level 2: 5 gems free.
pub(crate) const FREE_REWARD: RewardId = RewardId(50001);
pub(crate) const PAID_REWARD: RewardId = RewardId(50002);
pub(crate) const LEVEL_2_REWARD: RewardId = RewardId(50003);
/// Level 1 of reward plan 2: 20 gems free, 2 gems and the shared gem paid.
pub(crate) const PLAN_2: u32 = 2;
pub(crate) const PLAN_2_REWARD: RewardId = RewardId(50004);
pub(crate) const PLAN_2_PAID_REWARD: RewardId = RewardId(50005);
/// On the paid list of level 1 in both plans, as 7.2's `1010001`.
pub(crate) const SHARED_PAID_REWARD: RewardId = RewardId(50006);
pub(crate) const SEASON: u32 = 41;
/// The Gnostic Chorus reward of every schedule: 7 gems.
pub(crate) const EXTRA_REWARD: RewardId = RewardId(50007);
/// One level and a half.
pub(crate) const EXTRA_POINTS: u32 = 1500;
/// Level 2's paid reward: `SELECT_REWARD_CHEST` and `SELECT_ITEM_CHEST`, one each.
pub(crate) const CHEST_REWARD: RewardId = RewardId(50008);
/// Picks reward `PICK_A_REWARD` (one `CARD_A_ITEM`) or `PICK_B_REWARD` (two `CARD_B_ITEM`).
pub(crate) const SELECT_REWARD_CHEST: ItemId = ItemId(9301);
/// Picks one `CARD_A_ITEM`, `CARD_B_ITEM` or `PICK_WEAPON`.
pub(crate) const SELECT_ITEM_CHEST: ItemId = ItemId(9302);
pub(crate) const PICK_WEAPON: ItemId = ItemId(11101);
/// Runs the Welkin card `CARD` when used.
pub(crate) const WELKIN_ITEM: ItemId = ItemId(9303);
/// Unlocks the paid track when used.
pub(crate) const HYMN_ITEM: ItemId = ItemId(9304);
const PICK_A_REWARD: RewardId = RewardId(50009);
const PICK_B_REWARD: RewardId = RewardId(50010);

/// 300 crystals, then 90 primogems a day for 30 days, at most 180 days ahead, 330 past it.
pub(crate) const CARD: u32 = 101;
pub(crate) const CARD_PRODUCT: &str = "card_product";
pub(crate) const MCOIN: u32 = 2;
pub(crate) const BP_NORMAL_PRODUCT: &str = "bp_normal_product";
pub(crate) const BP_EXTRA_PRODUCT: &str = "bp_extra_product";
pub(crate) const BP_UPGRADE_PRODUCT: &str = "bp_upgrade_product";
pub(crate) const BP_NORMAL_DISCOUNT_PRODUCT: &str = "bp_normal_discount_product";
pub(crate) const BP_EXTRA_DISCOUNT_PRODUCT: &str = "bp_extra_discount_product";
/// 2026-11-25 00:00 UTC, the mcoin purchase counts' const refresh time.
const MCOIN_REFRESH_S: u32 = 1_795_564_800;

pub(crate) fn at(text: &str) -> UnixMillis {
    LocalTime::parse(text).unwrap().in_zone(TimeZone::default())
}

fn local(text: &str) -> Option<LocalTime> {
    LocalTime::parse(text)
}

fn material(id: ItemId) -> MaterialRow {
    MaterialRow {
        id,
        item_type: ItemType::Material,
        stack_limit: 9999,
        ..MaterialRow::default()
    }
}

fn gems(count: u32) -> Vec<ItemCount> {
    vec![ItemCount { item: GEM, count }]
}

fn goods(goods_id: u32, shop_type: u32, item_id: ItemId) -> ShopGoodsRow {
    ShopGoodsRow {
        goods_id,
        shop_type,
        item_id,
        item_count: 1,
        cost_items: gems(1),
        begin_time: local("2019-12-01 00:00:00"),
        end_time: local("2035-01-01 00:00:00"),
        min_show_level: 1,
        min_player_level: 1,
        max_player_level: 99,
        ..ShopGoodsRow::default()
    }
}

fn pick_one(goods_id: u32, item_id: ItemId) -> ShopGoodsRow {
    ShopGoodsRow {
        buy_limit: 1,
        choose_one_group_id: 1,
        ..goods(goods_id, PICK_ONE_SHOP, item_id)
    }
}

fn sheet_goods(goods_id: u32, secondary_sheet_id: u32) -> ShopGoodsRow {
    ShopGoodsRow {
        secondary_sheet_id,
        ..goods(goods_id, ACTIVITY_SHOP, LIMITED_ITEM)
    }
}

pub(crate) fn shop_tables() -> ShopTables {
    let shop = |shop_type, open_state| ShopRow {
        shop_id: shop_type,
        shop_type,
        open_state,
        ..ShopRow::default()
    };

    let shops = vec![
        shop(PAIMON, 0),
        ShopRow {
            city_id: DISCOUNT_CITY,
            city_discount_level: DISCOUNT_LEVEL,
            scoin_discount_rate: 90,
            ..shop(CITY, CITY_OPEN_STATE)
        },
        shop(CARD_SHOP, 0),
        shop(SELL_OUT_SHOP, 0),
        shop(RECOMMEND, 0),
        shop(ACTIVITY_SHOP, 0),
        shop(DEPOT, 0),
        shop(PICK_ONE_SHOP, 0),
        shop(REST_SHOP, 0),
        shop(MUSIC_BOOK_SHOP, 0),
        shop(POSE_SHOP, 0),
        shop(PRIMOGEM_SHOP, 0),
    ];
    let limited = ShopGoodsRow {
        item_count: 2,
        cost_items: gems(3),
        cost_scoin: 100,
        buy_limit: 5,
        refresh_type: ShopRefreshType::Daily,
        refresh_param: 1,
        ..goods(LIMITED, PAIMON, LIMITED_ITEM)
    };

    let expired = ShopGoodsRow {
        end_time: local("2026-01-01 00:00:00"),
        ..goods(EXPIRED, PAIMON, LIMITED_ITEM)
    };

    let high_level = ShopGoodsRow {
        min_player_level: 40,
        ..goods(HIGH_LEVEL, PAIMON, LIMITED_ITEM)
    };

    let rotating = ShopGoodsRow {
        begin_time: local("2020-10-01 04:00:01"),
        buy_limit: 1,
        refresh_type: ShopRefreshType::Monthly,
        refresh_param: 1,
        rotate_id: ROTATE_ID,
        ..goods(ROTATING, PAIMON, ItemId(0))
    };

    let raised = LimitStrategy {
        limit_cond_type: ShopPrecondition::HomeLevel,
        limit_cond_param: DEPOT_RAISED_AT,
        limit_num: 3,
    };

    let depot = ShopGoodsRow {
        buy_limit: 1,
        refresh_type: ShopRefreshType::Daily,
        refresh_param: 1,
        cost_items: vec![ItemCount { item: REALM_CURRENCY, count: 1 }],
        precondition: ShopPrecondition::HomeLevel,
        precondition_param: 1,
        limit_strategy_list: vec![raised],
        ..goods(DEPOT_GOODS, DEPOT, LIMITED_ITEM)
    };

    let goods_rows = vec![
        limited,
        expired,
        high_level,
        rotating,
        goods(CITY_GOODS, CITY, LIMITED_ITEM),
        ShopGoodsRow {
            cost_items: Vec::new(),
            cost_scoin: 1000,
            ..goods(DISCOUNTED, CITY, LIMITED_ITEM)
        },
        goods(CARD_A, CARD_SHOP, CARD_A_ITEM),
        goods(CARD_B, CARD_SHOP, CARD_B_ITEM),
        ShopGoodsRow {
            cost_items: Vec::new(),
            cost_hcoin: PRIMOGEM_PRICE,
            ..goods(PRIMOGEM_GOODS, PRIMOGEM_SHOP, CARD_A_ITEM)
        },
        ShopGoodsRow {
            buy_limit: 1,
            ..goods(SELL_OUT_A, SELL_OUT_SHOP, CARD_A_ITEM)
        },
        ShopGoodsRow {
            buy_limit: 2,
            ..goods(SELL_OUT_B, SELL_OUT_SHOP, CARD_B_ITEM)
        },
        sheet_goods(ACTIVITY_GOODS, FIRST_SHEET),
        sheet_goods(LATER_GOODS, LATER_SHEET),
        sheet_goods(PREVIEW_GOODS, PREVIEW_SHEET),
        depot,
        pick_one(PICK_ONE_A, CARD_A_ITEM),
        pick_one(PICK_ONE_B, CARD_B_ITEM),
        ShopGoodsRow {
            min_show_level: 40,
            ..pick_one(PICK_ONE_HIDDEN, LIMITED_ITEM)
        },
        ShopGoodsRow {
            buy_limit: 1,
            ..goods(REST_PRE, REST_SHOP, CARD_A_ITEM)
        },
        ShopGoodsRow {
            precondition: ShopPrecondition::Specify,
            precondition_param: REST_PRE,
            precondition_param_list: vec![REST_PRE.to_string(), String::new()],
            ..goods(SPECIFY_GOODS, REST_SHOP, CARD_B_ITEM)
        },
        ShopGoodsRow {
            precondition: ShopPrecondition::Rest,
            ..goods(REST_GOODS, REST_SHOP, LIMITED_ITEM)
        },
        ShopGoodsRow {
            cost_items: vec![ItemCount { item: MUSIC_BOOK_COIN, count: 600 }],
            ..goods(MUSIC_BOOK_GOODS, MUSIC_BOOK_SHOP, CARD_A_ITEM)
        },
        ShopGoodsRow {
            cost_items: vec![ItemCount { item: POSE_COIN, count: 1 }],
            ..goods(POSE_GOODS, POSE_SHOP, CARD_B_ITEM)
        },
    ];
    let rotates = ROTATE_LIST
        .iter()
        .enumerate()
        .map(|(order, &item_id)| ShopRotateRow {
            rotate_id: ROTATE_ID,
            item_id,
            rotate_order: order as u32 + 1,
        })
        .collect();
    let special_keys = ShopSpecialKeysRow { goods_id: LIMITED, single_limit: 4 };
    let entrances = [PAIMON, MCOIN_SHOP].map(|shop_type| ShopmallEntranceRow { shop_type });
    let level = |level: &str| RecommendCond {
        cond_type: RecommendCondType::PlayerLevelGe,
        param: level.to_owned(),
    };

    let recommends = vec![
        ShopmallRecommendRow {
            id: 1,
            cond_vec: vec![level("1"), RecommendCond::default()],
            goods_id_vec: vec![LIMITED],
            config_id_vec: vec![CARD],
        },
        ShopmallRecommendRow {
            id: 2,
            cond_vec: vec![level("40")],
            goods_id_vec: vec![CARD_A],
            config_id_vec: vec![MCOIN],
        },
    ];

    ShopTables {
        shops: Table::from_rows("shops", shops).unwrap(),
        goods: Table::from_rows("goods", goods_rows).unwrap(),
        mall_entrances: Table::from_rows("entrances", entrances.to_vec()).unwrap(),
        mall_recommends: Table::from_rows("recommends", recommends).unwrap(),
        special_keys: Table::from_rows("special keys", vec![special_keys]).unwrap(),
        rotates: MultiTable::from_rows("rotates", rotates),
        ..activity_shop_tables()
    }
}

fn activity_shop_tables() -> ShopTables {
    let overall = |schedule_id, sheet_list: &[u32]| ActivityShopOverallRow {
        schedule_id,
        shop_type: ACTIVITY_SHOP,
        sheet_list: sheet_list.to_vec(),
    };

    let overalls = vec![
        overall(OLD_ACTIVITY_SCHEDULE, &[FIRST_SHEET]),
        overall(ACTIVITY_SCHEDULE, &[FIRST_SHEET, THIRD_DAY_SHEET]),
    ];
    let sheet = |id, open_day, is_ahead_preview| {
        let opens = ActivityShopSheetCond {
            cond_type: ActivityShopSheetCondType::TimeEqualGreater,
            param: vec![open_day],
        };
        ActivityShopSheetRow {
            id,
            cond: vec![opens, ActivityShopSheetCond::default()],
            is_ahead_preview,
        }
    };

    let sheets = vec![
        ActivityShopSheetRow {
            id: FIRST_SHEET,
            cond: vec![ActivityShopSheetCond::default()],
            is_ahead_preview: true,
        },
        sheet(THIRD_DAY_SHEET, 3, true),
        sheet(LATER_SHEET, 8, false),
        sheet(PREVIEW_SHEET, 8, true),
    ];

    ShopTables {
        activity_shop_overalls: Table::from_rows("activity shops", overalls).unwrap(),
        activity_shop_sheets: Table::from_rows("activity sheets", sheets).unwrap(),
        ..battle_pass_tables()
    }
}

fn mission(
    id: u32,
    refresh_type: BattlePassMissionRefresh,
    schedule_id: u32,
) -> BattlePassMissionRow {
    BattlePassMissionRow {
        id,
        add_point: 500,
        progress: 1,
        trigger_config: TriggerConfig {
            trigger: TypeName::Known(WatcherTriggerType::GachaNum),
            params: Default::default(),
        },
        refresh_type,
        schedule_id,
        ..BattlePassMissionRow::default()
    }
}

fn battle_pass_tables() -> ShopTables {
    let schedule = |id, level_reward_index_id| BattlePassScheduleRow {
        id,
        begin: None,
        end: None,
        buy_level_cost_coin_num: LEVEL_COST,
        cycle_list: vec![7, 7, 7],
        level_reward_index_id,
        mail_config_id: MAIL_CONFIG,
        mail_day_count: 3,
        cycle_point_upper_limit: CYCLE_POINT_CAP,
        extra_paid_reward_id: EXTRA_REWARD,
        extra_paid_add_point: EXTRA_POINTS,
        over_limit_mail_id: OVER_LIMIT_MAIL,
        reward_plan: None,
    };

    let tier = |option_value, option_flag| RewardPlanOption {
        option_value,
        option_flag,
        battle_pass_plan: PLAN_2,
    };

    let planned = BattlePassScheduleRow {
        reward_plan: Some(RewardPlan {
            plan: PLAN_2,
            options: PLANNED_OPTIONS
                .map(|(value, flag)| tier(value, flag))
                .to_vec(),
        }),
        ..schedule(PLANNED_SCHEDULE, 1)
    };

    let two_plans = BattlePassScheduleRow {
        reward_plan: Some(RewardPlan {
            plan: 1,
            options: vec![
                RewardPlanOption { battle_pass_plan: 1, ..tier(1, false) },
                tier(2, false),
            ],
        }),
        ..schedule(TWO_PLAN_SCHEDULE, 1)
    };

    let levels = (0..=MAX_LEVEL).map(|level| BattlePassLevelRow {
        level,
        level_up_need_point: 1000,
        band: level.div_ceil(10),
    });

    use BattlePassMissionRefresh::{Cycle, CycleCrossSchedule, Daily, Schedule};
    let missions = vec![
        mission(DAILY_MISSION, Daily, 0),
        BattlePassMissionRow {
            add_point: 1500,
            ..mission(SCHEDULE_MISSION, Schedule, SCHEDULE)
        },
        mission(OLD_MISSION, Schedule, OLD_SCHEDULE),
        mission(CROSS_MISSION, CycleCrossSchedule, 0),
        mission(CYCLE_MISSION, Cycle, SCHEDULE),
        BattlePassMissionRow {
            is_disuse: true,
            ..mission(DISUSED_MISSION, Schedule, SCHEDULE)
        },
        BattlePassMissionRow {
            progress: 0,
            ..mission(ZERO_MISSION, Schedule, TWO_PLAN_SCHEDULE)
        },
    ];
    let reward = |index_id, level, free: &[RewardId], paid: &[RewardId]| BattlePassRewardRow {
        index_id,
        level,
        free_reward_id_list: free.to_vec(),
        paid_reward_id_list: paid.to_vec(),
    };

    let rewards = vec![
        reward(1, 1, &[FREE_REWARD], &[PAID_REWARD, SHARED_PAID_REWARD]),
        reward(1, 2, &[LEVEL_2_REWARD], &[CHEST_REWARD]),
        reward(
            PLAN_2,
            1,
            &[PLAN_2_REWARD],
            &[PLAN_2_PAID_REWARD, SHARED_PAID_REWARD],
        ),
    ];

    let card = ProductCardRow {
        config_id: CARD,
        card_product_type: CardProductType::Hcoin,
        price_tier: "Tier_5".to_owned(),
        mcoin_base: 300,
        hcoin_per_day: 90,
        days: 30,
        total_limit_days: 180,
        replace_mcoin_num: 330,
    };

    let mcoin = ProductMcoinRow {
        config_id: MCOIN,
        price_tier: "Tier_1".to_owned(),
        mcoin_num: 300,
        mcoin_first: 300,
        mcoin_non_first: 30,
    };

    let product = |config_id, product_id: &str, is_internal| ProductIdRow {
        config_id,
        product_id: product_id.to_owned(),
        is_internal,
    };

    let product_ids = vec![
        product(CARD, "internal_card", true),
        product(CARD, CARD_PRODUCT, false),
        product(MCOIN, "mcoin_product", false),
        product(201, BP_NORMAL_PRODUCT, false),
        product(202, BP_EXTRA_PRODUCT, false),
        product(203, BP_UPGRADE_PRODUCT, false),
        product(204, BP_NORMAL_DISCOUNT_PRODUCT, false),
        product(205, BP_EXTRA_DISCOUNT_PRODUCT, false),
    ];
    let play = |config_id, play_type, price_tier: &str| ProductPlayRow {
        config_id,
        play_type,
        price_tier: price_tier.to_owned(),
    };

    let plays = vec![
        play(201, ProductPlayType::BattlePassNormal, "Tier_10"),
        play(202, ProductPlayType::BattlePassExtra, "Tier_20"),
        play(203, ProductPlayType::BattlePassUpgrade, "Tier_12"),
        play(204, ProductPlayType::BattlePassNormalDiscount, "Tier_bp_5"),
        play(205, ProductPlayType::BattlePassExtraDiscount, "Tier_bp_15"),
    ];

    ShopTables {
        card_products: Table::from_rows("cards", vec![card]).unwrap(),
        mcoin_products: Table::from_rows("mcoin", vec![mcoin]).unwrap(),
        product_ids: MultiTable::from_rows("product ids", product_ids),
        play_products: Table::from_rows("play products", plays).unwrap(),
        battle_pass_schedules: Table::from_rows(
            "schedules",
            vec![
                schedule(SCHEDULE, 1),
                schedule(OLD_SCHEDULE, 1),
                schedule(PLAN_2_SCHEDULE, PLAN_2),
                planned,
                two_plans,
            ],
        )
        .unwrap(),
        battle_pass_levels: Table::from_rows("levels", levels.collect()).unwrap(),
        battle_pass_missions: Table::from_rows("missions", missions).unwrap(),
        battle_pass_rewards: MultiTable::from_rows("rewards", rewards),
        ..ShopTables::default()
    }
}

fn drop_tables() -> DropTables {
    let row = |reward_id, item, count| RewardRow {
        reward_id,
        reward_item_list: vec![ItemCount { item, count }],
    };
    let rows = vec![
        row(FREE_REWARD, GEM, 10),
        row(PAID_REWARD, LIMITED_ITEM, 1),
        row(LEVEL_2_REWARD, GEM, 5),
        row(PLAN_2_REWARD, GEM, 20),
        row(PLAN_2_PAID_REWARD, GEM, 2),
        row(SHARED_PAID_REWARD, GEM, 1),
        row(EXTRA_REWARD, GEM, 7),
        row(PICK_A_REWARD, CARD_A_ITEM, 1),
        row(PICK_B_REWARD, CARD_B_ITEM, 2),
        RewardRow {
            reward_id: CHEST_REWARD,
            reward_item_list: [SELECT_REWARD_CHEST, SELECT_ITEM_CHEST]
                .map(|item| ItemCount { item, count: 1 })
                .to_vec(),
        },
    ];

    DropTables {
        rewards: Table::from_rows("rewards", rows).unwrap(),
        ..DropTables::default()
    }
}

fn item_tables() -> ItemTables {
    let mut ids = vec![GEM, LIMITED_ITEM, CARD_A_ITEM, CARD_B_ITEM];
    ids.extend(ROTATE_LIST);
    let batch = ConstValueRow {
        name: "CONST_VALUE_BATCH_BUY_GOODS_COUNT_LIMIT".to_owned(),
        value: vec![BATCH_LIMIT_IN_TESTS.to_string()],
    };

    // Slot 2 is the Genesis Crystal to Primogem ratio.
    let mut product_param = vec![String::new(), String::new(), "1".to_owned(), String::new()];
    product_param.push(MCOIN_REFRESH_S.to_string());
    let product = ConstValueRow {
        name: "CONST_VALUE_PRODUCT_PARAM".to_owned(),
        value: product_param,
    };

    let const_values = ConstValues::from_rows("const values", vec![batch, product]).unwrap();
    let chest = |id, use_op, picks: String| MaterialRow {
        material_type: MaterialType::SelectableChest,
        item_use: vec![ItemUse { use_op, use_param: vec![picks] }],
        max_use_count: 1,
        ..material(id)
    };

    let mut materials: Vec<MaterialRow> = ids.into_iter().map(material).collect();
    materials.push(chest(
        SELECT_REWARD_CHEST,
        ItemUseOp::GrantSelectReward,
        format!("{},{}", PICK_A_REWARD.0, PICK_B_REWARD.0),
    ));
    materials.push(chest(
        SELECT_ITEM_CHEST,
        ItemUseOp::AddSelectItem,
        format!("{},{},{}", CARD_A_ITEM.0, CARD_B_ITEM.0, PICK_WEAPON.0),
    ));

    materials.push(MaterialRow {
        item_use: vec![ItemUse {
            use_op: ItemUseOp::GainCardProduct,
            use_param: Vec::new(),
        }],
        max_use_count: 1,
        ..material(WELKIN_ITEM)
    });
    materials.push(MaterialRow {
        item_use: vec![ItemUse {
            use_op: ItemUseOp::UnlockPaidBattlePassNormal,
            use_param: Vec::new(),
        }],
        max_use_count: 1,
        ..material(HYMN_ITEM)
    });

    ItemTables {
        materials: Table::from_rows("materials", materials).unwrap(),
        const_values,
        ..ItemTables::default()
    }
}

fn avatar_tables(closed: &[u32]) -> AvatarTables {
    let rows = closed
        .iter()
        .map(|&id| OpenStateRow { id, ..OpenStateRow::default() });
    AvatarTables {
        open_states: Table::from_rows("open states", rows.collect()).unwrap(),
        ..AvatarTables::default()
    }
}

fn weapon_tables() -> WeaponTables {
    let weapon = WeaponRow { id: PICK_WEAPON, ..WeaponRow::default() };
    WeaponTables {
        weapons: Table::from_rows("weapons", vec![weapon]).unwrap(),
        ..WeaponTables::default()
    }
}

pub(crate) fn test_pack(closed: &[u32]) -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(avatar_tables(closed));
    pack.set_item(item_tables());
    pack.set_weapon(weapon_tables());
    pack.set_shop(shop_tables());
    pack.set_watcher(WatcherTables::default());
    pack.set_drops(drop_tables());

    pack
}

/// Catches the battle pass mails, which the mail feature would otherwise send.
#[derive(Resource, Default)]
pub(crate) struct Mails(pub Vec<SendMail>);

#[derive(Resource, Default)]
pub(crate) struct OverflowMails(pub Vec<SendOverflowMail>);

const MAIL_CATCHER: Plugin = Plugin {
    name: "test-mail-catcher",
    api: 1,
    build: |r| {
        r.init_world(|world, _| {
            world.insert_resource(Mails::default());
            world.insert_resource(OverflowMails::default());
        });
        r.on_intent::<SendMail>(|world, mail| world.resource_mut::<Mails>().0.push(mail));
        r.on_intent::<SendOverflowMail>(|world, mail| {
            world.resource_mut::<OverflowMails>().0.push(mail);
        });
    },
};

pub(crate) struct Harness {
    registry: Arc<Registry>,
    pub world: World,
    react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A spawned level 30 player, its login notifies dropped.
    pub(crate) fn new() -> Self {
        let mut registrar = Registrar::new();
        registrar.add(crate::PLUGIN);
        registrar.add(MAIL_CATCHER);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(test_pack(&[])),
            now: NOW,
        };

        let parts = registry.new_world(&init, &|_| {});
        let mut harness = Self {
            registry,
            world: parts.world,
            react: parts.react,
            player: Entity::PLACEHOLDER,
        };

        harness.player = harness
            .registry
            .restore_player(
                &mut harness.world,
                UID,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        set_prop(
            &mut harness.world,
            harness.player,
            PlayerProp::PlayerLevel,
            30,
        );
        let player = harness.player;
        harness
            .registry
            .run_player_hooks(&mut harness.world, PlayerPhase::Login, player);
        harness.settle();
        harness.sent();

        harness
    }

    pub(crate) fn login(&mut self) {
        let player = self.player;
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Login, player);
        self.settle();
    }

    /// Extracts the player's save and restores it, so every watcher comes back dormant.
    pub(crate) fn relog(&mut self) {
        let envelope = self.registry.extract_player(&mut self.world, UID).unwrap();
        self.player = self
            .registry
            .restore_player(&mut self.world, UID, &envelope, WorldRole::Owner)
            .unwrap();
        self.login();
        self.sent();
    }

    pub(crate) fn ctx(&self) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: ClientSeq(7),
            sent_ms: None,
        }
    }

    /// Gives the pack closed rows for `ids`.
    ///
    /// A state without a row reads as open.
    pub(crate) fn close_open_state(&mut self, id: u32) {
        self.world.resource_mut::<GameData>().0 = Arc::new(test_pack(&[id]));
    }

    /// The goods as `GetShopReq` shows them, which is what a client sends back.
    pub(crate) fn client_goods(&self, goods_id: u32) -> ShopGoods {
        let data = self.world.resource::<GameData>().0.clone();
        let row = data.shop().goods.get(goods_id).unwrap();

        crate::shop::handlers::goods_proto(&self.world, self.player, row).unwrap()
    }

    pub(crate) fn record(&self, goods_id: u32) -> Option<GoodsRecord> {
        let records = self.world.get::<ShopRecords>(self.player)?;
        records.goods.get(&goods_id).copied()
    }

    pub(crate) fn give(&mut self, item_id: ItemId, count: u32) {
        let line = ItemCount { item: item_id, count };
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut self.world, self.player, &[line], reason);
        self.settle();
        self.sent();
    }

    pub(crate) fn count(&self, item_id: ItemId) -> u32 {
        item::count(&self.world, self.player, item_id)
    }

    pub(crate) fn set_now(&mut self, now: UnixMillis) {
        self.world.resource_mut::<WallClock>().set(now);
    }

    pub(crate) fn settle(&mut self) {
        let report = settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
        assert!(report.tripped.is_none());
    }

    pub(crate) fn sent(&mut self) -> Vec<Packet> {
        self.world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| outbound.packet)
            .collect()
    }

    pub(crate) fn sent_of<M: TryFrom<Packet>>(&mut self) -> Vec<M> {
        self.sent()
            .into_iter()
            .filter_map(|packet| M::try_from(packet).ok())
            .collect()
    }

    /// Dates the pack's battle pass rows, the others left without a date.
    pub(crate) fn date_seasons(&mut self, dates: &[(u32, &str, &str)]) {
        let mut tables = shop_tables();
        let rows = tables.battle_pass_schedules.iter().map(|row| {
            let dated = dates.iter().find(|(id, ..)| *id == row.id);

            BattlePassScheduleRow {
                begin: dated.and_then(|(_, begin, _)| LocalTime::parse(begin)),
                end: dated.and_then(|(.., end)| LocalTime::parse(end)),
                ..row.clone()
            }
        });
        tables.battle_pass_schedules = Table::from_rows("schedules", rows.collect()).unwrap();

        let mut pack = test_pack(&[]);
        pack.set_shop(tables);
        self.world.resource_mut::<GameData>().0 = Arc::new(pack);
    }

    /// Runs `id` from Monday 2026-11-16 04:00 for six weeks.
    pub(crate) fn open_season(&mut self, id: u32, schedule_id: u32) {
        let entry = RawSeasonEntry {
            id,
            ref_id: schedule_id,
            begin: at("2026-11-16 04:00:00"),
            end: at("2026-12-28 04:00:00"),
            conditions: Vec::new(),
            payload: Vec::new(),
        };
        apply_battle_pass_windows(&mut self.world, u64::from(id), [entry]);
        self.settle();
    }

    pub(crate) fn pass(&self) -> BattlePass {
        self.world
            .get::<BattlePass>(self.player)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn pass_mut(&mut self) -> Mut<'_, BattlePass> {
        self.world.get_mut::<BattlePass>(self.player).unwrap()
    }

    /// Moves every mission on the test trigger by one.
    pub(crate) fn progress_missions(&mut self) {
        report(
            &mut self.world,
            self.player,
            WatcherTriggerType::GachaNum,
            0,
            1,
        );
        self.settle();
    }

    pub(crate) fn mails(&self) -> &[SendMail] {
        &self.world.resource::<Mails>().0
    }

    pub(crate) fn overflow_mails(&self) -> &[SendOverflowMail] {
        &self.world.resource::<OverflowMails>().0
    }

    /// Installs `ScheduleReads` over these schedule windows, each `(schedule, begin, end)`.
    pub(crate) fn open_schedules(&mut self, windows: &[(u32, &str, &str)]) {
        let windows = windows.iter().map(|&(schedule, begin, end)| {
            let window = ScheduleWindow { begin: at(begin), end: at(end) };
            (schedule, window)
        });
        self.world.insert_resource(Windows(windows.collect()));
        self.world.insert_resource(ScheduleReads {
            window: |world, schedule| world.resource::<Windows>().0.get(&schedule).copied(),
        });
    }

    /// Registers a `CityReputationLevel` evaluator holding `DISCOUNT_CITY` at `level`.
    pub(crate) fn set_city_reputation(&mut self, level: u32) {
        if !self.world.contains_resource::<CityLevel>() {
            register_cond(
                &mut self.world,
                CondKind::CityReputationLevel,
                city_level_at_least,
            );
        }
        self.world.insert_resource(CityLevel(level));
    }

    /// Installs `HomeReads` answering `level` for every player.
    pub(crate) fn set_home_level(&mut self, level: u32) {
        self.world.insert_resource(TrustRank(level));
        self.world
            .insert_resource(HomeReads { level: |world, _| world.resource::<TrustRank>().0 });
    }
}

#[derive(Resource, Default)]
struct Windows(BTreeMap<u32, ScheduleWindow>);

#[derive(Resource)]
struct TrustRank(u32);

#[derive(Resource)]
struct CityLevel(u32);

fn city_level_at_least(world: &World, _: Entity, [city, level]: [u32; 2]) -> bool {
    city == DISCOUNT_CITY && world.resource::<CityLevel>().0 >= level
}
