//! Activity shops: their opening schedule, the sheets it lists and the sheet gate of their goods.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_proto::game::ActivityShopSheetInfo;
use open_shen_resources::{
    ActivityShopOverallRow, ActivityShopSheetCond, ActivityShopSheetCondType, ActivityShopSheetRow,
    ShopGoodsRow, ShopTables,
};
use open_shen_types::{Retcode, UnixMillis};

use super::buy::check_shop_open;

/// Official `getScheduleBeginTime` and `getScheduleEndTime` of one activity schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScheduleWindow {
    pub begin: UnixMillis,
    pub end: UnixMillis,
}

/// The activity calendar's schedule windows; until the seam installs them no activity shop opens.
#[derive(Resource, Clone, Copy)]
pub struct ScheduleReads {
    pub window: fn(&World, u32) -> Option<ScheduleWindow>,
}

/// Official `isActivityGoodsDisplaySatisfied` and `checkBuyActivityGoods` of one goods row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SheetGate {
    /// Not an activity shop's goods.
    Free,
    Hidden,
    /// Shown ahead of its sheet's opening, not sold yet.
    Preview,
    Open,
}

impl SheetGate {
    pub(crate) fn shows(self) -> bool {
        self != Self::Hidden
    }

    pub(crate) fn sells(self) -> bool {
        matches!(self, Self::Free | Self::Open)
    }
}

/// Official `isShopOpen`'s activity clause: an activity shop none of whose schedules is open.
pub(crate) fn activity_shop_closed(world: &World, shop_type: u32) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let shops = data.shop();
    is_activity_shop(shops, shop_type) && opening_schedule(world, shops, shop_type).is_none()
}

/// The gate of `row`'s `secondary_sheet_id` on its shop's opening schedule.
pub(crate) fn sheet_gate(world: &World, row: &ShopGoodsRow) -> SheetGate {
    let data = world.resource::<GameData>().0.clone();
    let shops = data.shop();
    if !is_activity_shop(shops, row.shop_type) {
        return SheetGate::Free;
    }

    let opening = opening_schedule(world, shops, row.shop_type);
    let sheet = shops.activity_shop_sheets.get(row.secondary_sheet_id);
    let (Some((_, window)), Some(sheet)) = (opening, sheet) else {
        return SheetGate::Hidden;
    };

    if sheet_valid(world, sheet, window) {
        SheetGate::Open
    } else if sheet.is_ahead_preview {
        SheetGate::Preview
    } else {
        SheetGate::Hidden
    }
}

/// Official `onGetActivityShopSheetInfoReq`; a closed activity shop is 706, as `isShopOpen` says.
pub(crate) fn sheet_infos(
    world: &World,
    player: Entity,
    shop_type: u32,
) -> Result<Vec<ActivityShopSheetInfo>, Retcode> {
    check_shop_open(world, player, shop_type)?;

    let data = world.resource::<GameData>().0.clone();
    let shops = data.shop();
    let Some((overall, window)) = opening_schedule(world, shops, shop_type) else {
        return Err(Retcode::FAIL);
    };

    let rules = *world.resource::<DailyRules>();
    let sheet = |&sheet_id: &u32| {
        let open_day = shops.activity_shop_sheets.get(sheet_id);
        let open_day = open_day.map_or(1, |row| row.open_day());
        ActivityShopSheetInfo {
            sheet_id,
            begin_time: begin_secs_by_open_day(open_day, window.begin, rules),
            end_time: secs(window.end),
            ..ActivityShopSheetInfo::default()
        }
    };

    Ok(overall.sheet_list.iter().map(sheet).collect())
}

fn is_activity_shop(shops: &ShopTables, shop_type: u32) -> bool {
    let mut overalls = shops.activity_shop_overalls.iter();
    overalls.any(|row| row.shop_type == shop_type)
}

/// Official `findOpeningActivityScheduleId`: the shop's first schedule open now.
fn opening_schedule<'data>(
    world: &World,
    shops: &'data ShopTables,
    shop_type: u32,
) -> Option<(&'data ActivityShopOverallRow, ScheduleWindow)> {
    let overalls = shops.activity_shop_overalls.iter();
    let mut schedules = overalls.filter(|row| row.shop_type == shop_type);
    schedules.find_map(|row| opening(world, row))
}

/// Official `findOpeningActivityScheduleId`'s test: `isScheduleBeginning` with no end offset.
fn opening<'row>(
    world: &World,
    row: &'row ActivityShopOverallRow,
) -> Option<(&'row ActivityShopOverallRow, ScheduleWindow)> {
    let reads = world.get_resource::<ScheduleReads>()?;
    let window = (reads.window)(world, row.schedule_id)?;
    let now = world.resource::<WallClock>().now();
    (window.begin <= now && now < window.end).then_some((row, window))
}

/// Official `isActivitySheetValid`: every cond holds, as no row names a `condComb`.
fn sheet_valid(world: &World, sheet: &ActivityShopSheetRow, window: ScheduleWindow) -> bool {
    let rules = *world.resource::<DailyRules>();
    let now = secs(world.resource::<WallClock>().now());
    let holds = |cond: &ActivityShopSheetCond| match cond.cond_type {
        ActivityShopSheetCondType::None => true,
        ActivityShopSheetCondType::TimeEqualGreater => cond
            .param
            .first()
            .is_some_and(|&day| now >= begin_secs_by_open_day(day, window.begin, rules)),
        // No 7.2 sheet has a 3.4 quest or sea lamp cond; its one alchemy phase cond stays shut.
        ActivityShopSheetCondType::Other => false,
    };
    sheet.cond.iter().all(holds)
}

fn secs(at: UnixMillis) -> u32 {
    u32::try_from(at.as_secs()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn with_windows(windows: &[(u32, &str, &str)]) -> Harness {
        let mut harness = Harness::new();
        harness.open_schedules(windows);
        harness
    }

    fn secs(text: &str) -> u32 {
        u32::try_from(at(text).as_secs()).unwrap()
    }

    #[test]
    fn an_opening_activity_shop_lists_its_sheets_from_their_open_day_to_the_schedule_end() {
        let harness = with_windows(&[
            (
                OLD_ACTIVITY_SCHEDULE,
                "2026-10-01 10:00:00",
                "2026-10-15 04:00:00",
            ),
            (
                ACTIVITY_SCHEDULE,
                "2026-11-16 10:00:00",
                "2026-11-30 04:00:00",
            ),
        ]);

        let sheets = sheet_infos(&harness.world, harness.player, ACTIVITY_SHOP).unwrap();

        let end = secs("2026-11-30 04:00:00");
        let listed: Vec<_> = sheets
            .iter()
            .map(|sheet| (sheet.sheet_id, sheet.begin_time, sheet.end_time))
            .collect();
        let first = (FIRST_SHEET, secs("2026-11-16 10:00:00"), end);
        let third_day = (THIRD_DAY_SHEET, secs("2026-11-18 04:00:00"), end);
        assert_eq!(listed, [first, third_day]);
    }

    #[test]
    fn an_activity_shop_with_no_opening_schedule_is_not_open() {
        let ended = with_windows(&[(
            ACTIVITY_SCHEDULE,
            "2026-11-01 10:00:00",
            "2026-11-15 04:00:00",
        )]);
        let unread = Harness::new();

        for harness in [ended, unread] {
            let answer = sheet_infos(&harness.world, harness.player, ACTIVITY_SHOP);
            assert_eq!(answer, Err(Retcode::SHOP_NOT_OPEN));
        }
    }

    #[test]
    fn a_shop_that_sells_for_no_activity_schedule_has_no_sheets() {
        let harness = with_windows(&[(
            ACTIVITY_SCHEDULE,
            "2026-11-16 10:00:00",
            "2026-11-30 04:00:00",
        )]);

        let answer = sheet_infos(&harness.world, harness.player, PAIMON);

        assert_eq!(answer, Err(Retcode::FAIL));
    }
}
