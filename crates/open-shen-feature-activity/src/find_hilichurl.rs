//! Official `FindHilichurlActivity`, reduced to its daily levels and their conds.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_resources::{
    ActivityCondItem, NewActivityCondType, NewActivityType, TypeName, WatcherTriggerType,
};
use open_shen_types::GroupId;

use crate::cond::{Notify, update_record_conds};
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::FindHilichurlDetailBin;
use crate::record::{read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_settle: close_content,
    cond,
    ..ActivityKind::base(NewActivityType::FindHilichurl)
};

#[derive(Debug, PartialEq, Eq)]
pub enum LevelRefusal {
    ContentClosed,
    /// Every level is finished, or the activity lists none.
    NoLevel,
    /// The next level is another group's.
    OtherGroup(GroupId),
}

/// Official `findOpenningActivity<FindHilichurlActivity>`.
pub fn opening_find_hilichurl(world: &World, player: Entity) -> Option<ActivityId> {
    opening_of_type(world, player, NewActivityType::FindHilichurl).map(|(activity, _)| activity)
}

/// Official `tryFinishLevel`: the next day's level, open or not, finished from its own group.
pub fn finish_level(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    group: GroupId,
) -> Result<(), LevelRefusal> {
    let mut detail =
        read_detail::<FindHilichurlDetailBin>(world, player, activity).unwrap_or_default();
    if detail.is_content_closed {
        return Err(LevelRefusal::ContentClosed);
    }
    let next = next_level_group(world, activity, detail.finished_day_index + 1);
    let next = next.ok_or(LevelRefusal::NoLevel)?;
    if next != group {
        return Err(LevelRefusal::OtherGroup(next));
    }

    detail.finished_day_index += 1;
    write_detail(world, player, activity, &detail);

    let kind = WatcherTriggerType::FinishFindHilichurlLevel;
    let day_index = detail.finished_day_index;
    watcher::report_with(world, player, kind, &day_index, finish_level_step);

    update_record_conds(world, player, activity, Notify::Send);
    send_info(world, player, activity);

    Ok(())
}

/// Official `FindHilichurlFinishLevelWatcher`: `param[0]` the day index, 0 or empty for any.
fn finish_level_step(config: &WatcherConfig, day_index: &u32) -> Option<Step> {
    let day = config.param(0).unwrap_or(0);
    (day == 0 || day == *day_index).then_some(Step::Add(1))
}

/// Official `findLevelInfoByActivityIdAndDayIndex`.
fn next_level_group(world: &World, activity: ActivityId, day_index: u32) -> Option<GroupId> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let row = tables.find_hilichurls.get(activity.0)?;
    let levels = row.level_ids.iter();
    let mut levels = levels.filter_map(|id| tables.find_hilichurl_levels.get(*id));

    levels
        .find(|level| level.day_index == day_index)
        .map(|level| level.group_id)
}

fn close_content(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<FindHilichurlDetailBin>(world, player, activity) else {
        return;
    };
    detail.is_content_closed = true;

    write_detail(world, player, activity, &detail);
}

/// Official `checkCondIsMeet`'s two level conds; a cond with no param is false.
fn cond(
    world: &World,
    player: Entity,
    activity: ActivityId,
    item: &ActivityCondItem,
) -> Option<bool> {
    let finished = read_detail::<FindHilichurlDetailBin>(world, player, activity)
        .unwrap_or_default()
        .finished_day_index;
    let finished = i64::from(finished);
    let param = item.param(0);
    match item.cond_type {
        TypeName::Known(NewActivityCondType::FinishFindHilichurlLevelEqual) => {
            Some(param.is_some_and(|param| finished == param))
        }
        TypeName::Known(NewActivityCondType::FinishFindHilichurlLevelLess) => {
            Some(param.is_some_and(|param| finished < param))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::{WatcherId, WatcherKind};

    use super::*;
    use crate::record::CondState;
    use crate::testing::*;

    fn finish(harness: &mut Harness, group: GroupId) -> Result<(), LevelRefusal> {
        let (player, activity) = (harness.player, ActivityId(HILICHURL));
        let finished = finish_level(&mut harness.world, player, activity, group);
        harness.settle();
        finished
    }

    fn cur(harness: &Harness, watcher_id: u32) -> u32 {
        let id = WatcherId::new(WatcherKind::Activity, watcher_id);
        let progress = watcher::progress(&harness.world, harness.player, id);
        progress.map_or(0, |progress| progress.cur)
    }

    #[test]
    fn a_finished_level_moves_the_watchers_of_its_day_and_of_any_day() {
        let mut harness = Harness::open(HILICHURL);
        let [first, second] = HILICHURL_GROUPS;

        finish(&mut harness, first).unwrap();
        let after_first = (
            cur(&harness, HILICHURL_DAY_WATCHER),
            cur(&harness, HILICHURL_ANY_WATCHER),
        );
        assert_eq!(after_first, (0, 1));
        finish(&mut harness, second).unwrap();

        let after_second = (
            cur(&harness, HILICHURL_DAY_WATCHER),
            cur(&harness, HILICHURL_ANY_WATCHER),
        );
        assert_eq!(after_second, (1, 2));
    }

    #[test]
    fn a_level_finishes_from_its_group_and_updates_the_conds() {
        let mut harness = Harness::open(HILICHURL);
        let player = harness.player;
        assert_eq!(
            opening_find_hilichurl(&harness.world, player),
            Some(ActivityId(HILICHURL))
        );

        let [first, second] = HILICHURL_GROUPS;
        assert_eq!(
            finish(&mut harness, second),
            Err(LevelRefusal::OtherGroup(first))
        );
        assert_eq!(finish(&mut harness, first), Ok(()));
        assert_eq!(
            finish(&mut harness, first),
            Err(LevelRefusal::OtherGroup(second))
        );
        assert_eq!(finish(&mut harness, second), Ok(()));
        assert_eq!(finish(&mut harness, second), Err(LevelRefusal::NoLevel));

        let record = harness.record(HILICHURL);
        assert_eq!(record.conds_in(CondState::Met), [COND_HILICHURL_TWO]);
    }

    #[test]
    fn a_settled_find_hilichurl_refuses_its_levels() {
        let mut harness = Harness::open(HILICHURL);
        let player = harness.player;
        close_content(&mut harness.world, player, ActivityId(HILICHURL));

        let [first, _] = HILICHURL_GROUPS;
        assert_eq!(
            finish(&mut harness, first),
            Err(LevelRefusal::ContentClosed)
        );
    }
}
