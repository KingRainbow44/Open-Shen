//! What a player sees of one goods row: visibility, the bought count this cycle, what is left.

use open_shen_player_core::basic::daily::DailyRules;
use open_shen_resources::{LimitStrategy, ShopGoodsRow, ShopPrecondition, Table};
use open_shen_types::{QuestId, UnixMillis};

use super::refresh::{self, RefreshCycle};
use super::rotate::Window;
use super::{GoodsRecord, ShopRecords};

/// The realm depot: the one shop whose limit strategies apply.
pub(crate) const SHOP_TYPE_HOME: u32 = 1048;

pub struct GoodsCtx<'a> {
    pub now: UnixMillis,
    pub player_level: u32,
    /// The trust rank, read only for the realm depot and a trust rank precondition, else 0.
    pub home_level: u32,
    /// Whether a pick-one goods was bought, false for any other.
    pub choose_one_bought: bool,
    /// The discount rate of the goods' shop.
    ///
    /// 0 is none.
    pub scoin_discount_rate: u32,
    pub rules: DailyRules,
    pub quest_finished: &'a dyn Fn(QuestId) -> bool,
    pub gcg_level_reached: &'a dyn Fn(u32) -> bool,
    pub treasure_hunt_region_done: &'a dyn Fn(u32) -> bool,
    /// Whether the activity goods are displayed, true outside activity shops.
    pub sheet_shown: bool,
    /// Every goods of `pre_goods_ids` bought out, read only for the bought-out preconditions.
    pub pre_goods_bought_out: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Hidden,
    /// Listed, but the level range or a quest precondition is not met yet.
    Shown,
    Buyable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remaining {
    Unlimited,
    Left(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoodsView {
    pub visible: Visibility,
    pub bought: u32,
    /// After the realm depot's limit strategies.
    ///
    /// 0 is unlimited.
    pub buy_limit: u32,
    /// The Mora price after the city reputation discount.
    pub scoin: u32,
    pub remaining: Remaining,
    pub next_refresh: Option<UnixMillis>,
}

pub fn goods_view(row: &ShopGoodsRow, record: Option<&GoodsRecord>, cx: &GoodsCtx) -> GoodsView {
    let bought = match row.choose_one_group_id {
        0 => bought_now(row, record, cx.now, cx.rules),
        _ => u32::from(cx.choose_one_bought),
    };

    let buy_limit = buy_limit(row, cx.home_level);
    let remaining = match buy_limit {
        _ if cx.choose_one_bought => Remaining::Left(0),
        0 => Remaining::Unlimited,
        limit => Remaining::Left(limit.saturating_sub(bought)),
    };

    let next_refresh = refresh::next_refresh(cycle(row), begin(row, cx.rules), cx.now, cx.rules);

    GoodsView {
        visible: visibility(row, cx),
        bought,
        buy_limit,
        scoin: discount_scoin(cx.scoin_discount_rate, row.cost_scoin),
        remaining,
        next_refresh,
    }
}

/// Display conditions, then the level range and precondition of a purchase.
fn visibility(row: &ShopGoodsRow, cx: &GoodsCtx) -> Visibility {
    let level = cx.player_level;
    let in_time = Window::of(row, cx.rules).contains(cx.now);
    if level < row.min_show_level || !cx.sheet_shown || !in_time {
        return Visibility::Hidden;
    }

    let Some(holds) = precondition_holds(row, cx) else {
        return Visibility::Hidden;
    };

    let in_range = (row.min_player_level..=row.max_player_level).contains(&level);

    if in_range && holds {
        Visibility::Buyable
    } else {
        Visibility::Shown
    }
}

/// The single limit: the row's, at most what a limited goods has left.
pub(crate) fn single_limit(single: u32, view: &GoodsView) -> u32 {
    // Unsigned subtraction: a count past the limit wraps and leaves the row's limit.
    let left = view.buy_limit.checked_sub(view.bought);
    match view.buy_limit {
        0 => single,
        _ => left.map_or(single, |left| left.min(single)),
    }
}

/// The discounted price, down to a multiple of 5, and a price cut to 5 or less stays whole.
fn discount_scoin(rate: u32, scoin: u32) -> u32 {
    if rate == 0 || rate > 99 {
        return scoin;
    }

    let discounted = u64::from(scoin) * u64::from(rate) / 100;
    let discounted = u32::try_from(discounted).expect("a rate under 100 lowers the price");
    if discounted <= 5 {
        return scoin;
    }

    discounted - discounted % 5
}

/// The row's limit, and a cond other than the trust rank always holds.
fn buy_limit(row: &ShopGoodsRow, home_level: u32) -> u32 {
    if row.shop_type != SHOP_TYPE_HOME {
        return row.buy_limit;
    }

    let holds = |strategy: &&LimitStrategy| {
        strategy.limit_cond_type != ShopPrecondition::HomeLevel
            || home_level >= strategy.limit_cond_param
    };

    let raised = row.limit_strategy_list.iter().filter(holds);

    raised
        .map(|strategy| strategy.limit_num)
        .fold(row.buy_limit, u32::max)
}

/// Whether a goods of `group` was bought this cycle, or `row` ever.
pub(crate) fn choose_one_bought<'a>(
    row: &ShopGoodsRow,
    group: impl IntoIterator<Item = &'a ShopGoodsRow>,
    records: Option<&ShopRecords>,
    now: UnixMillis,
    rules: DailyRules,
) -> bool {
    let record = |goods_id| records.and_then(|records| records.goods.get(&goods_id));
    let this_cycle =
        |goods: &ShopGoodsRow| bought_now(goods, record(goods.goods_id), now, rules) > 0;
    let ever = record(row.goods_id).is_some_and(|record| record.bought > 0);

    ever || group.into_iter().any(this_cycle)
}

/// The row's begin time, or the epoch for a row without one.
pub(crate) fn begin(row: &ShopGoodsRow, rules: DailyRules) -> UnixMillis {
    Window::of(row, rules).begin.unwrap_or_default()
}

pub(crate) fn cycle(row: &ShopGoodsRow) -> RefreshCycle {
    RefreshCycle::of(row.refresh_type, row.refresh_param)
}

/// The bought count, and a purchase before the row's begin counts none.
pub fn bought_now(
    row: &ShopGoodsRow,
    record: Option<&GoodsRecord>,
    now: UnixMillis,
    rules: DailyRules,
) -> u32 {
    let Some(record) = record else {
        return 0;
    };

    let begin = begin(row, rules);
    if record.last_buy < begin {
        return 0;
    }

    if refresh::still_counts(cycle(row), begin, record.last_buy, now, rules) {
        record.bought
    } else {
        0
    }
}

/// The pre goods ids of a shop type or a sheet, ascending.
pub fn pre_goods_ids(goods: &Table<ShopGoodsRow>, row: &ShopGoodsRow) -> Vec<u32> {
    let others = goods.iter();
    let mut ids: Vec<u32> = match row.precondition {
        ShopPrecondition::Specify => {
            let first = row.precondition_param_list.first();
            let parsed = first.and_then(|id| id.trim().parse().ok());
            parsed.into_iter().collect()
        }
        ShopPrecondition::Rest => others
            .filter(|goods| goods.shop_type == row.shop_type && goods.secondary_sheet_id == 0)
            .filter(|goods| goods.precondition != ShopPrecondition::Rest)
            .map(|goods| goods.goods_id)
            .collect(),
        ShopPrecondition::SheetRest if row.secondary_sheet_id != 0 => others
            .filter(|goods| goods.secondary_sheet_id == row.secondary_sheet_id)
            .filter(|goods| goods.precondition != ShopPrecondition::SheetRest)
            .map(|goods| goods.goods_id)
            .collect(),
        _ => Vec::new(),
    };

    ids.sort_unstable();

    ids
}

/// As `pre_goods_ids`, but `_SPECIFY` sends its scalar param.
pub(crate) fn shown_pre_goods_ids(goods: &Table<ShopGoodsRow>, row: &ShopGoodsRow) -> Vec<u32> {
    match row.precondition {
        ShopPrecondition::Specify => vec![row.precondition_param],
        _ => pre_goods_ids(goods, row),
    }
}

/// Whether the goods is at its limit, or bought once when unlimited.
pub(crate) fn bought_out(
    row: &ShopGoodsRow,
    record: Option<&GoodsRecord>,
    home_level: u32,
    now: UnixMillis,
    rules: DailyRules,
) -> bool {
    let bought = bought_now(row, record, now, rules);
    match buy_limit(row, home_level) {
        0 => bought != 0,
        limit => bought >= limit,
    }
}

/// The quest, trust rank, card game level and region preconditions of a goods.
fn precondition_holds(row: &ShopGoodsRow, cx: &GoodsCtx) -> Option<bool> {
    let list = row
        .precondition_param_list
        .first()
        .map_or("", String::as_str);
    let quests = || list.split(',').map(|id| id.trim().parse().map(QuestId));
    let finished = |quest: Result<QuestId, _>| quest.is_ok_and(cx.quest_finished);
    let level_reached = || list.trim().parse().is_ok_and(cx.gcg_level_reached);
    let region_done = || list.trim().parse().is_ok_and(cx.treasure_hunt_region_done);
    match row.precondition {
        ShopPrecondition::None => Some(true),
        ShopPrecondition::QuestFinish => Some(finished(list.trim().parse().map(QuestId))),
        ShopPrecondition::QuestFinishAll => Some(quests().all(finished)),
        ShopPrecondition::QuestFinishAny => Some(quests().any(finished)),
        ShopPrecondition::HomeLevel => Some(cx.home_level >= row.precondition_param),
        ShopPrecondition::GcgLevel => Some(level_reached()),
        ShopPrecondition::DoneTreasureHuntV4Region => Some(region_done()),
        ShopPrecondition::Specify | ShopPrecondition::Rest | ShopPrecondition::SheetRest => {
            Some(cx.pre_goods_bought_out)
        }
        ShopPrecondition::Other => None,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{LocalTime, ShopRefreshType};
    use open_shen_types::TimeZone;

    use super::*;

    const DONE: QuestId = QuestId(1200608);
    const DONE_REGION: u32 = 6;

    fn at(text: &str) -> UnixMillis {
        LocalTime::parse(text).unwrap().in_zone(TimeZone::default())
    }

    fn row() -> ShopGoodsRow {
        ShopGoodsRow {
            goods_id: 201001,
            begin_time: LocalTime::parse("2019-12-01 00:00:00"),
            end_time: LocalTime::parse("2035-01-01 00:00:00"),
            min_show_level: 1,
            min_player_level: 10,
            max_player_level: 99,
            buy_limit: 5,
            refresh_type: ShopRefreshType::Daily,
            refresh_param: 1,
            ..ShopGoodsRow::default()
        }
    }

    fn view(row: &ShopGoodsRow, record: Option<GoodsRecord>, level: u32, now: &str) -> GoodsView {
        home_view(row, record, level, 0, now)
    }

    fn home_view(
        row: &ShopGoodsRow,
        record: Option<GoodsRecord>,
        level: u32,
        home_level: u32,
        now: &str,
    ) -> GoodsView {
        let finished = |quest: QuestId| quest == DONE;
        let cx = GoodsCtx {
            now: at(now),
            player_level: level,
            home_level,
            choose_one_bought: false,
            scoin_discount_rate: 0,
            rules: DailyRules::default(),
            quest_finished: &finished,
            gcg_level_reached: &|level| level <= 3,
            treasure_hunt_region_done: &|region| region == DONE_REGION,
            sheet_shown: true,
            pre_goods_bought_out: false,
        };

        goods_view(row, record.as_ref(), &cx)
    }

    fn bought(count: u32, when: &str) -> Option<GoodsRecord> {
        Some(GoodsRecord { bought: count, last_buy: at(when) })
    }

    #[test]
    fn goods_outside_their_window_are_hidden() {
        let row = row();

        assert_eq!(
            view(&row, None, 30, "2019-11-30 12:00:00").visible,
            Visibility::Hidden
        );
        assert_eq!(
            view(&row, None, 30, "2035-01-01 00:00:01").visible,
            Visibility::Hidden
        );
        assert_eq!(
            view(&row, None, 30, "2026-11-21 12:00:00").visible,
            Visibility::Buyable
        );
    }

    #[test]
    fn goods_without_a_window_are_always_in_time() {
        let row = ShopGoodsRow { begin_time: None, end_time: None, ..row() };

        assert_eq!(
            view(&row, None, 30, "2050-01-01 00:00:00").visible,
            Visibility::Buyable
        );
    }

    #[test]
    fn goods_below_min_show_level_are_hidden() {
        let row = ShopGoodsRow { min_show_level: 20, ..row() };

        assert_eq!(
            view(&row, None, 19, "2026-11-21 12:00:00").visible,
            Visibility::Hidden
        );
    }

    #[test]
    fn goods_outside_the_level_range_are_shown_but_not_buyable() {
        let row = row();

        assert_eq!(
            view(&row, None, 9, "2026-11-21 12:00:00").visible,
            Visibility::Shown
        );
        let capped = ShopGoodsRow { max_player_level: 20, ..row };
        assert_eq!(
            view(&capped, None, 21, "2026-11-21 12:00:00").visible,
            Visibility::Shown
        );
    }

    #[test]
    fn bought_resets_after_a_cycle_boundary() {
        let row = row();
        let record = bought(3, "2026-11-21 10:00:00");

        let today = view(&row, record, 30, "2026-11-21 23:00:00");
        let tomorrow = view(&row, record, 30, "2026-11-22 04:00:00");

        assert_eq!((today.bought, today.remaining), (3, Remaining::Left(2)));
        assert_eq!(
            (tomorrow.bought, tomorrow.remaining),
            (0, Remaining::Left(5))
        );
        assert_eq!(today.next_refresh, Some(at("2026-11-22 04:00:00")));
    }

    #[test]
    fn a_purchase_before_the_row_begin_counts_none() {
        let row = ShopGoodsRow {
            refresh_type: ShopRefreshType::None,
            begin_time: LocalTime::parse("2026-11-01 00:00:00"),
            ..row()
        };

        let view = view(
            &row,
            bought(5, "2026-10-01 00:00:00"),
            30,
            "2026-11-21 12:00:00",
        );

        assert_eq!(view.bought, 0);
    }

    #[test]
    fn a_zero_buy_limit_is_unlimited() {
        let row = ShopGoodsRow { buy_limit: 0, ..row() };

        let view = view(
            &row,
            bought(40, "2026-11-21 10:00:00"),
            30,
            "2026-11-21 12:00:00",
        );

        assert_eq!(view.remaining, Remaining::Unlimited);
    }

    #[test]
    fn an_unknown_precondition_hides_the_goods() {
        let row = ShopGoodsRow { precondition: ShopPrecondition::Other, ..row() };

        assert_eq!(
            view(&row, None, 30, "2026-11-21 12:00:00").visible,
            Visibility::Hidden
        );
    }

    #[test]
    fn quest_finish_any_needs_one_of_the_quests() {
        let gated = |list: &str| ShopGoodsRow {
            precondition: ShopPrecondition::QuestFinishAny,
            precondition_param_list: vec![list.to_owned(), String::new()],
            ..row()
        };

        let one = view(&gated("1200608,7218505"), None, 30, "2026-11-21 12:00:00");
        let none = view(&gated("7218505"), None, 30, "2026-11-21 12:00:00");

        assert_eq!(one.visible, Visibility::Buyable);
        assert_eq!(none.visible, Visibility::Shown);
    }

    #[test]
    fn quest_finish_all_needs_every_quest() {
        let row = ShopGoodsRow {
            precondition: ShopPrecondition::QuestFinishAll,
            precondition_param_list: vec!["1200608,7218505".to_owned()],
            ..row()
        };

        assert_eq!(
            view(&row, None, 30, "2026-11-21 12:00:00").visible,
            Visibility::Shown
        );
    }

    #[test]
    fn quest_finish_needs_its_one_quest() {
        let row = ShopGoodsRow {
            precondition: ShopPrecondition::QuestFinish,
            precondition_param_list: vec!["1200608".to_owned(), String::new()],
            ..row()
        };

        assert_eq!(
            view(&row, None, 30, "2026-11-21 12:00:00").visible,
            Visibility::Buyable
        );
    }

    fn depot_row() -> ShopGoodsRow {
        let raised = LimitStrategy {
            limit_cond_type: ShopPrecondition::HomeLevel,
            limit_cond_param: 10,
            limit_num: 20,
        };
        ShopGoodsRow {
            shop_type: SHOP_TYPE_HOME,
            buy_limit: 3,
            limit_strategy_list: vec![raised],
            ..row()
        }
    }

    #[test]
    fn a_realm_depot_limit_is_raised_once_the_trust_rank_reaches_its_strategy() {
        let row = depot_row();
        let record = bought(4, "2026-11-21 10:00:00");

        let below = home_view(&row, None, 30, 9, "2026-11-21 12:00:00");
        let reached = home_view(&row, record, 30, 10, "2026-11-21 12:00:00");

        assert_eq!((below.buy_limit, below.remaining), (3, Remaining::Left(3)));
        assert_eq!(
            (reached.buy_limit, reached.remaining),
            (20, Remaining::Left(16))
        );
    }

    #[test]
    fn a_limit_strategy_outside_the_realm_depot_is_not_applied() {
        let row = ShopGoodsRow { shop_type: 1004, ..depot_row() };

        let view = home_view(&row, None, 30, 10, "2026-11-21 12:00:00");

        assert_eq!(view.buy_limit, 3);
    }

    #[test]
    fn a_strategy_with_no_trust_rank_cond_always_holds_and_a_lower_one_keeps_the_limit() {
        let strategy = |limit_cond_type, limit_num| LimitStrategy {
            limit_cond_type,
            limit_cond_param: 50,
            limit_num,
        };
        let row = ShopGoodsRow {
            limit_strategy_list: vec![
                strategy(ShopPrecondition::None, 7),
                strategy(ShopPrecondition::None, 1),
            ],
            ..depot_row()
        };

        let view = home_view(&row, None, 30, 0, "2026-11-21 12:00:00");

        assert_eq!(view.buy_limit, 7);
    }

    #[test]
    fn a_home_level_precondition_needs_the_trust_rank() {
        let row = ShopGoodsRow {
            precondition: ShopPrecondition::HomeLevel,
            precondition_param: 8,
            ..depot_row()
        };

        let below = home_view(&row, None, 30, 7, "2026-11-21 12:00:00");
        let reached = home_view(&row, None, 30, 8, "2026-11-21 12:00:00");

        assert_eq!(below.visible, Visibility::Shown);
        assert_eq!(reached.visible, Visibility::Buyable);
    }

    fn region_row(region: &str) -> ShopGoodsRow {
        ShopGoodsRow {
            precondition: ShopPrecondition::DoneTreasureHuntV4Region,
            precondition_param: 1,
            precondition_param_list: vec![region.to_owned(), String::new()],
            ..row()
        }
    }

    #[test]
    fn a_card_game_level_precondition_needs_its_level_reached() {
        let needs = |level: &str| ShopGoodsRow {
            precondition: ShopPrecondition::GcgLevel,
            precondition_param_list: vec![level.to_owned(), String::new()],
            ..row()
        };
        let shown = |row| view(&row, None, 30, "2026-11-21 12:00:00").visible;

        assert_eq!(shown(needs("3")), Visibility::Buyable);
        assert_eq!(shown(needs("4")), Visibility::Shown);
        assert_eq!(shown(needs("")), Visibility::Shown);
    }

    #[test]
    fn a_treasure_hunt_region_precondition_needs_its_named_region_done() {
        let done = view(&region_row("6"), None, 30, "2026-11-21 12:00:00");
        let open = view(&region_row("5"), None, 30, "2026-11-21 12:00:00");

        assert_eq!(done.visible, Visibility::Buyable);
        assert_eq!(open.visible, Visibility::Shown);
    }

    #[test]
    fn a_treasure_hunt_region_precondition_naming_no_region_is_never_met() {
        let blank = view(&region_row(""), None, 30, "2026-11-21 12:00:00");
        let garbled = view(&region_row("6a"), None, 30, "2026-11-21 12:00:00");

        assert_eq!(blank.visible, Visibility::Shown);
        assert_eq!(garbled.visible, Visibility::Shown);
    }

    fn pick_one(goods_id: u32) -> ShopGoodsRow {
        ShopGoodsRow {
            goods_id,
            buy_limit: 1,
            choose_one_group_id: 7,
            ..row()
        }
    }

    fn records(bought: &[(u32, &str)]) -> ShopRecords {
        let record = |&(goods_id, when): &(u32, &str)| (goods_id, bought_at(1, when));
        ShopRecords { goods: bought.iter().map(record).collect() }
    }

    fn bought_at(count: u32, when: &str) -> GoodsRecord {
        GoodsRecord { bought: count, last_buy: at(when) }
    }

    #[test]
    fn a_pick_one_goods_closes_while_another_of_its_group_is_bought_this_cycle() {
        let group = [pick_one(1), pick_one(2)];
        let records = records(&[(2, "2026-11-21 10:00:00")]);
        let closed = |now| {
            choose_one_bought(
                &group[0],
                &group,
                Some(&records),
                at(now),
                DailyRules::default(),
            )
        };

        assert!(closed("2026-11-21 12:00:00"));
        assert!(!closed("2026-11-22 12:00:00"));
    }

    #[test]
    fn a_pick_one_goods_once_bought_stays_closed_past_its_cycle() {
        let group = [pick_one(1), pick_one(2)];
        let records = records(&[(1, "2026-11-21 10:00:00")]);

        let closed = |goods: &ShopGoodsRow| {
            let now = at("2026-12-01 12:00:00");
            choose_one_bought(goods, &group, Some(&records), now, DailyRules::default())
        };

        assert!(closed(&group[0]));
        assert!(!closed(&group[1]));
    }

    #[test]
    fn a_closed_pick_one_goods_shows_one_bought_and_none_left() {
        let finished = |_: QuestId| false;
        let cx = |choose_one_bought| GoodsCtx {
            now: at("2026-11-21 12:00:00"),
            player_level: 30,
            home_level: 0,
            choose_one_bought,
            scoin_discount_rate: 0,
            rules: DailyRules::default(),
            quest_finished: &finished,
            gcg_level_reached: &|_| false,
            treasure_hunt_region_done: &|_| false,
            sheet_shown: true,
            pre_goods_bought_out: false,
        };

        let unlimited = ShopGoodsRow { buy_limit: 0, ..pick_one(1) };

        let open = goods_view(&unlimited, None, &cx(false));
        let closed = goods_view(&unlimited, None, &cx(true));

        assert_eq!((open.bought, open.remaining), (0, Remaining::Unlimited));
        assert_eq!((closed.bought, closed.remaining), (1, Remaining::Left(0)));
    }

    #[test]
    fn the_city_discount_takes_its_rate_and_rounds_down_to_a_multiple_of_5() {
        assert_eq!(discount_scoin(90, 1000), 900);
        assert_eq!(discount_scoin(90, 870), 780);
        assert_eq!(discount_scoin(90, 97), 85);
    }

    #[test]
    fn a_discount_to_5_mora_or_less_or_a_rate_of_0_or_past_99_charges_the_whole_price() {
        assert_eq!(discount_scoin(90, 6), 6);
        assert_eq!(discount_scoin(0, 1000), 1000);
        assert_eq!(discount_scoin(100, 1000), 1000);
    }

    #[test]
    fn a_single_limit_is_capped_by_what_a_limited_goods_has_left() {
        let row = row();
        let record = bought(3, "2026-11-21 10:00:00");

        let limited = view(&row, record, 30, "2026-11-21 12:00:00");
        let unlimited = view(
            &ShopGoodsRow { buy_limit: 0, ..row },
            record,
            30,
            "2026-11-21 12:00:00",
        );

        assert_eq!(single_limit(4, &limited), 2);
        assert_eq!(single_limit(1, &limited), 1);
        assert_eq!(single_limit(4, &unlimited), 4);
    }

    #[test]
    fn rest_goods_wait_on_their_shops_goods_outside_a_sheet_and_sheet_rest_on_their_sheets() {
        let goods = |goods_id, shop_type, secondary_sheet_id, precondition| ShopGoodsRow {
            goods_id,
            shop_type,
            secondary_sheet_id,
            precondition,
            ..row()
        };

        let rows = vec![
            goods(3, 1002, 0, ShopPrecondition::None),
            goods(1, 1002, 0, ShopPrecondition::QuestFinish),
            goods(2, 1002, 0, ShopPrecondition::Rest),
            goods(4, 1002, 5, ShopPrecondition::None),
            goods(5, 1003, 0, ShopPrecondition::None),
            goods(6, 1002, 5, ShopPrecondition::SheetRest),
            goods(7, 1002, 5, ShopPrecondition::Specify),
        ];
        let table = Table::from_rows("goods", rows.clone()).unwrap();

        assert_eq!(pre_goods_ids(&table, &rows[2]), [1, 3]);
        assert_eq!(pre_goods_ids(&table, &rows[5]), [4, 7]);
        assert!(pre_goods_ids(&table, &rows[0]).is_empty());
    }

    #[test]
    fn a_specify_goods_waits_on_the_goods_its_list_names_and_a_garbled_one_on_none() {
        let specify = |list: &str| ShopGoodsRow {
            precondition: ShopPrecondition::Specify,
            precondition_param_list: vec![list.to_owned(), String::new()],
            ..row()
        };
        let table = Table::from_rows("goods", vec![row()]).unwrap();

        assert_eq!(pre_goods_ids(&table, &specify("102505")), [102505]);
        assert!(pre_goods_ids(&table, &specify("")).is_empty());
    }

    #[test]
    fn a_specify_goods_shows_its_scalar_param_but_checks_its_list() {
        let specify = ShopGoodsRow {
            precondition: ShopPrecondition::Specify,
            precondition_param: 102504,
            precondition_param_list: vec!["102505".to_owned(), String::new()],
            ..row()
        };

        let rest = ShopGoodsRow {
            goods_id: 2,
            precondition: ShopPrecondition::Rest,
            ..row()
        };

        let table = Table::from_rows("goods", vec![row(), rest.clone()]).unwrap();

        assert_eq!(shown_pre_goods_ids(&table, &specify), [102504]);
        assert_eq!(pre_goods_ids(&table, &specify), [102505]);
        assert_eq!(shown_pre_goods_ids(&table, &rest), [201001]);
    }

    #[test]
    fn a_pre_goods_is_bought_out_at_its_limit_or_once_when_unlimited() {
        let out = |row: &ShopGoodsRow, count| {
            let record = bought(count, "2026-11-21 10:00:00");
            let now = at("2026-11-21 12:00:00");

            bought_out(row, record.as_ref(), 0, now, DailyRules::default())
        };

        let unlimited = ShopGoodsRow { buy_limit: 0, ..row() };

        assert!(!out(&row(), 4));
        assert!(out(&row(), 5));
        assert!(!out(&unlimited, 0));
        assert!(out(&unlimited, 1));
    }

    #[test]
    fn a_pre_goods_bought_in_a_past_cycle_is_not_bought_out() {
        let record = bought(5, "2026-11-20 10:00:00");
        let now = at("2026-11-21 12:00:00");

        assert!(!bought_out(
            &row(),
            record.as_ref(),
            0,
            now,
            DailyRules::default()
        ));
    }

    #[test]
    fn a_single_limit_past_an_overbought_limit_is_the_rows() {
        let overbought = view(
            &row(),
            bought(7, "2026-11-21 10:00:00"),
            30,
            "2026-11-21 12:00:00",
        );

        assert_eq!(single_limit(4, &overbought), 4);
    }
}
