//! Official `FindHilichurlActivity`: its daily levels, their assignments, conds and detail.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_quest::api;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{FindHilichurlDayContentInfo, FindHilichurlDetailInfo};
use open_shen_resources::{
    ActivityCondItem, ActivityCondRow, ActivityTables, NewActivityActionType, NewActivityCondType,
    NewActivityType, TypeName, WatcherTriggerType,
};
use open_shen_types::{GroupId, MainQuestId, UnixMillis};
use tracing::debug;

use crate::calendar::ActivityCalendar;
use crate::cond::{Notify, update_record_conds};
use crate::dungeon_context::opening_of_type;
use crate::ids::{ActivityCondId, ActivityId};
use crate::index::ActivityIndex;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::FindHilichurlDetailBin;
use crate::record::{Activities, read_detail, write_detail};
use crate::vintage::day_index;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_settle,
    on_daily_refresh: send_info,
    cond,
    on_exec,
    detail,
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

/// Official `onSettle` closes the content the close exec has not.
fn on_settle(world: &mut World, player: Entity, activity: ActivityId) {
    let detail = read_detail::<FindHilichurlDetailBin>(world, player, activity);
    if detail.is_some_and(|detail| !detail.is_content_closed) {
        close_content(world, player, activity);
    }
}

fn on_exec(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    action: NewActivityActionType,
) -> bool {
    if action != NewActivityActionType::CloseFindHilichurlStage {
        return false;
    }

    close_content(world, player, activity);
    true
}

/// Official `closeFindHilichurlContent`: closed, every assignment's quest cancelled, resent.
fn close_content(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<FindHilichurlDetailBin>(world, player, activity) else {
        return;
    };
    if detail.is_content_closed {
        debug!("find hilichurl {activity:?}: the content is already closed");
        return;
    }
    detail.is_content_closed = true;
    write_detail(world, player, activity, &detail);

    let data = world.resource::<GameData>().0.clone();
    for quest in assignment_quests(data.activity(), activity) {
        if let Err(retcode) = api::cancel_parent(world, player, quest) {
            debug!("find hilichurl {activity:?}: cancel of quest {quest} refused: {retcode:?}");
        }
    }

    send_info(world, player, activity);
}

/// Official `clearAllQuests`'s order: by day, then by each assignment's `index`.
fn assignment_quests(tables: &ActivityTables, activity: ActivityId) -> Vec<MainQuestId> {
    let Some(row) = tables.find_hilichurls.get(activity.0) else {
        return Vec::new();
    };
    let assignments = row.assignment_id_list.iter();
    let assignments = assignments.filter_map(|id| tables.find_hilichurl_assignments.get(*id));
    let mut assignments: Vec<_> = assignments.collect();
    assignments.sort_by_key(|assignment| (assignment.day_index, assignment.index));

    let quests = assignments.iter();
    quests
        .map(|assignment| MainQuestId(assignment.quest_id))
        .collect()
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

/// What official `toClient` reads beyond the saved detail and the excel rows.
struct DetailCx {
    day_index: u32,
    begin: UnixMillis,
    rules: DailyRules,
    end_quest_accepted: bool,
    /// The schedule's `PLAYER_LEVEL_GREATER` param, if it has one.
    level_greater: Option<u32>,
}

fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let saved = read_detail::<FindHilichurlDetailBin>(world, player, activity)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let end_quest = tables.find_hilichurls.get(activity.0)?.end_quest_id;
    let calendar = world.get_resource::<ActivityCalendar>();
    let entry = calendar.and_then(|calendar| calendar.schedule(record.schedule_id));
    let cx = DetailCx {
        day_index: day_index(world, player, activity),
        begin: record.begin,
        rules: *world.resource::<DailyRules>(),
        end_quest_accepted: api::parent_state(world, player, MainQuestId(end_quest)).is_some(),
        level_greater: entry.and_then(|entry| level_greater(&entry.open_conds)),
    };
    let conds = world.resource::<ActivityIndex>().activity_conds(activity);
    let content_days = content_duration(tables, conds);
    let info = detail_info(tables, activity, &saved, content_days, &cx)?;

    Some(Detail::FindHilichurlInfo(info))
}

/// Official `toClient`; `None` for an activity with no level, as official fails it.
fn detail_info(
    tables: &ActivityTables,
    activity: ActivityId,
    saved: &FindHilichurlDetailBin,
    content_days: Option<u32>,
    cx: &DetailCx,
) -> Option<FindHilichurlDetailInfo> {
    let days = level_days(tables, activity);
    if days.is_empty() {
        return None;
    }
    let open_time = |day| begin_secs_by_open_day(day, cx.begin, cx.rules);
    let day_content = |day| FindHilichurlDayContentInfo {
        start_time: open_time(day),
        ..FindHilichurlDayContentInfo::default()
    };

    Some(FindHilichurlDetailInfo {
        day_index: cx.day_index,
        player_day_index: (saved.finished_day_index + 1).min(cx.day_index),
        day_content_info_list: days.into_iter().map(day_content).collect(),
        is_content_closed: saved.is_content_closed,
        content_close_time: content_days.map_or(0, open_time),
        is_end_quest_accept: cx.end_quest_accepted,
        min_open_player_level: cx.level_greater.map_or(0, |level| level + 1),
        ..FindHilichurlDetailInfo::default()
    })
}

/// Official `level_info_map`'s keys: the days of the activity's levels and assignments.
fn level_days(tables: &ActivityTables, activity: ActivityId) -> Vec<u32> {
    let Some(row) = tables.find_hilichurls.get(activity.0) else {
        return Vec::new();
    };
    let levels = row.level_ids.iter();
    let levels = levels.filter_map(|id| tables.find_hilichurl_levels.get(*id));
    let assignments = row.assignment_id_list.iter();
    let assignments = assignments.filter_map(|id| tables.find_hilichurl_assignments.get(*id));

    let mut days: Vec<u32> = levels.map(|level| level.day_index).collect();
    days.extend(assignments.map(|assignment| assignment.day_index));
    days.sort_unstable();
    days.dedup();

    days
}

/// The `DAYS_GREAT_EQUAL` day of the cond whose meet closes the stage, official `content_duration`.
fn content_duration(tables: &ActivityTables, conds: &[ActivityCondId]) -> Option<u32> {
    let close = TypeName::Known(NewActivityActionType::CloseFindHilichurlStage);
    let days = TypeName::Known(NewActivityCondType::DaysGreatEqual);
    let mut rows = conds.iter().filter_map(|cond| tables.conds.get(cond.0));
    let closing = |row: &&ActivityCondRow| row.meet_exec.iter().any(|exec| exec.exec_type == close);
    let row = rows.find(closing)?;
    let item = row.items.iter().find(|item| item.cond_type == days)?;

    u32::try_from(item.param(0)?).ok()
}

fn level_greater(open_conds: &[ActivityCondItem]) -> Option<u32> {
    let level = TypeName::Known(NewActivityCondType::PlayerLevelGreater);
    let item = open_conds.iter().find(|item| item.cond_type == level)?;

    u32::try_from(item.param(0)?).ok()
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

    fn saved(harness: &Harness) -> FindHilichurlDetailBin {
        let activity = ActivityId(HILICHURL);
        read_detail(&harness.world, harness.player, activity).unwrap()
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

    #[test]
    fn the_close_exec_closes_the_content_on_its_day() {
        let mut harness = Harness::open(HILICHURL);
        assert!(!saved(&harness).is_content_closed);

        let close_day = u64::from(HILICHURL_CLOSE_DAY);
        harness.advance_to(UnixMillis(BEGIN.0 + (close_day - 1) * DAY_MS + 3_600_000));

        assert!(saved(&harness).is_content_closed);
    }

    #[test]
    fn the_assignment_quests_go_by_day_then_index() {
        let tables = activity_tables();

        let quests = assignment_quests(&tables, ActivityId(HILICHURL));

        assert_eq!(quests, HILICHURL_ASSIGNMENT_QUESTS.map(MainQuestId));
    }

    #[test]
    fn the_detail_lists_each_day_from_its_open_time() {
        let tables = activity_tables();
        let conds = [COND_HILICHURL_TWO, COND_HILICHURL_CLOSE].map(ActivityCondId);
        let saved = FindHilichurlDetailBin {
            finished_day_index: 1,
            ..FindHilichurlDetailBin::default()
        };
        let cx = DetailCx {
            day_index: 1,
            begin: BEGIN,
            rules: DailyRules::default(),
            end_quest_accepted: true,
            level_greater: Some(19),
        };
        let content_days = content_duration(&tables, &conds);
        let open_time = |day| begin_secs_by_open_day(day, BEGIN, cx.rules);

        let info = detail_info(&tables, ActivityId(HILICHURL), &saved, content_days, &cx);

        let info = info.unwrap();
        let starts: Vec<_> = info
            .day_content_info_list
            .iter()
            .map(|day| day.start_time)
            .collect();
        assert_eq!(starts, [open_time(1), open_time(2)]);
        assert_eq!((info.day_index, info.player_day_index), (1, 1));
        assert_eq!(info.content_close_time, open_time(HILICHURL_CLOSE_DAY));
        assert_eq!(info.min_open_player_level, 20);
        assert!(info.is_end_quest_accept && !info.is_content_closed);
    }
}
