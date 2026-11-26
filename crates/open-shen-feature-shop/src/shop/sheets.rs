//! Activity shop sheets: the sheets of an activity shop's opening schedule, with their times.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, last_boundary, next_boundary};
use open_shen_proto::game::ActivityShopSheetInfo;
use open_shen_resources::ActivityShopOverallRow;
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

/// Official `onGetActivityShopSheetInfoReq`; a closed activity shop is 706, as `isShopOpen` says.
pub(crate) fn sheet_infos(
    world: &World,
    player: Entity,
    shop_type: u32,
) -> Result<Vec<ActivityShopSheetInfo>, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let shops = data.shop();
    let mut schedules = shops
        .activity_shop_overalls
        .iter()
        .filter(|row| row.shop_type == shop_type)
        .peekable();
    let is_activity_shop = schedules.peek().is_some();
    let opening = schedules.find_map(|row| opening(world, row));
    if is_activity_shop && opening.is_none() {
        return Err(Retcode::SHOP_NOT_OPEN);
    }

    check_shop_open(world, player, shop_type)?;
    let Some((overall, window)) = opening else {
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

/// Official `BaseActivity::getBeginTimeByOpenDay`: the begin on day 1, else that day's reset.
fn begin_secs_by_open_day(open_day: u32, begin: UnixMillis, rules: DailyRules) -> u32 {
    if open_day <= 1 {
        return secs(begin);
    }
    let first = last_boundary(begin, rules);
    secs((1..open_day).fold(first, |at, _| next_boundary(at, rules)))
}

fn secs(at: UnixMillis) -> u32 {
    u32::try_from(at.as_secs()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::testing::*;

    #[derive(Resource, Default)]
    struct Windows(BTreeMap<u32, ScheduleWindow>);

    fn window(world: &World, schedule: u32) -> Option<ScheduleWindow> {
        world.resource::<Windows>().0.get(&schedule).copied()
    }

    fn with_windows(windows: &[(u32, &str, &str)]) -> Harness {
        let mut harness = Harness::new();
        let windows = windows.iter().map(|&(schedule, begin, end)| {
            let window = ScheduleWindow {
                begin: at(begin),
                end: at(end),
            };
            (schedule, window)
        });
        harness.world.insert_resource(Windows(windows.collect()));
        harness.world.insert_resource(ScheduleReads { window });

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
