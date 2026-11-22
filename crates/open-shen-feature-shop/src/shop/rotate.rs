//! Rotating goods: the item a row sells this period, as official `getSellingItemId`.

use open_shen_player_core::basic::daily::DailyRules;
use open_shen_resources::{LocalTime, ShopGoodsRow};
use open_shen_types::{ItemId, UnixMillis};

use super::refresh::{RefreshCycle, periods_passed};

/// The row's window in the region's time zone; `None` on a side the row leaves open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Window {
    pub begin: Option<UnixMillis>,
    pub end: Option<UnixMillis>,
}

impl Window {
    pub fn of(row: &ShopGoodsRow, rules: DailyRules) -> Self {
        let instant = |time: LocalTime| time.in_zone(rules.timezone);
        Self {
            begin: row.begin_time.map(instant),
            end: row.end_time.map(instant),
        }
    }

    pub fn contains(self, at: UnixMillis) -> bool {
        self.begin.is_none_or(|begin| begin <= at) && self.end.is_none_or(|end| at <= end)
    }
}

/// `None` when official refuses: no window, outside it, a zero refresh param or an empty list.
pub fn selling_item(
    row: &ShopGoodsRow,
    rotate: &[ItemId],
    anchor: Option<UnixMillis>,
    now: UnixMillis,
    rules: DailyRules,
) -> Option<ItemId> {
    if row.rotate_id == 0 {
        return Some(row.item_id);
    }

    let window = Window::of(row, rules);
    let (Some(begin), Some(_)) = (window.begin, window.end) else {
        return None;
    };
    if !window.contains(now) || row.refresh_param == 0 || rotate.is_empty() {
        return None;
    }

    let cycle = RefreshCycle::of(row.refresh_type, row.refresh_param);
    let passed = periods_passed(cycle, anchor.unwrap_or(begin), now, rules);
    let index = match cycle {
        RefreshCycle::Daily(days) => passed / days,
        RefreshCycle::Weekly(_) | RefreshCycle::Monthly(_) => passed,
        RefreshCycle::None => return None,
    };
    rotate.get(index as usize % rotate.len()).copied()
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{LocalTime, ShopRefreshType};
    use open_shen_types::TimeZone;

    use super::*;

    const LIST: [ItemId; 3] = [ItemId(1020), ItemId(1032), ItemId(1014)];

    fn at(text: &str) -> UnixMillis {
        LocalTime::parse(text).unwrap().in_zone(TimeZone::default())
    }

    fn monthly() -> ShopGoodsRow {
        ShopGoodsRow {
            goods_id: 102005,
            begin_time: LocalTime::parse("2020-10-01 04:00:01"),
            end_time: LocalTime::parse("2035-01-01 00:00:00"),
            refresh_type: ShopRefreshType::Monthly,
            refresh_param: 1,
            rotate_id: 10201,
            ..ShopGoodsRow::default()
        }
    }

    fn selling(row: &ShopGoodsRow, anchor: Option<UnixMillis>, now: &str) -> Option<ItemId> {
        selling_item(row, &LIST, anchor, at(now), DailyRules::default())
    }

    #[test]
    fn the_selling_item_moves_one_step_per_period_from_the_anchor() {
        let row = monthly();

        assert_eq!(selling(&row, None, "2020-10-15 12:00:00"), Some(LIST[0]));
        assert_eq!(selling(&row, None, "2020-11-01 04:00:00"), Some(LIST[1]));
        assert_eq!(selling(&row, None, "2020-12-01 04:00:00"), Some(LIST[2]));
    }

    #[test]
    fn the_rotate_list_wraps_around() {
        let row = monthly();

        assert_eq!(selling(&row, None, "2021-01-01 04:00:00"), Some(LIST[0]));
        assert_eq!(selling(&row, None, "2026-11-21 12:00:00"), Some(LIST[1]));
    }

    #[test]
    fn the_configured_anchor_overrides_the_row_begin_time() {
        let row = monthly();
        let anchor = Some(at("2026-10-01 04:00:00"));

        assert_eq!(selling(&row, anchor, "2026-11-21 12:00:00"), Some(LIST[1]));
        assert_eq!(selling(&row, anchor, "2026-12-01 04:00:00"), Some(LIST[2]));
    }

    #[test]
    fn a_daily_rotation_divides_the_days_by_its_param() {
        let row = ShopGoodsRow {
            refresh_type: ShopRefreshType::Daily,
            refresh_param: 2,
            ..monthly()
        };

        assert_eq!(selling(&row, None, "2020-10-02 12:00:00"), Some(LIST[0]));
        assert_eq!(selling(&row, None, "2020-10-03 12:00:00"), Some(LIST[1]));
    }

    #[test]
    fn a_zero_refresh_param_sells_nothing() {
        let row = ShopGoodsRow {
            refresh_param: 0,
            ..monthly()
        };

        assert_eq!(selling(&row, None, "2026-11-21 12:00:00"), None);
    }

    #[test]
    fn a_rotating_row_outside_its_window_or_with_an_empty_list_sells_nothing() {
        let row = monthly();
        let now = at("2026-11-21 12:00:00");
        let rules = DailyRules::default();

        assert_eq!(selling(&row, None, "2020-09-30 12:00:00"), None);
        assert_eq!(selling_item(&row, &[], None, now, rules), None);
        let open = ShopGoodsRow {
            end_time: None,
            ..monthly()
        };
        assert_eq!(selling(&open, None, "2026-11-21 12:00:00"), None);
    }

    #[test]
    fn a_row_that_does_not_rotate_sells_its_own_item() {
        let row = ShopGoodsRow {
            item_id: ItemId(104003),
            rotate_id: 0,
            ..monthly()
        };

        assert_eq!(
            selling(&row, None, "2040-01-01 00:00:00"),
            Some(ItemId(104003))
        );
    }
}
