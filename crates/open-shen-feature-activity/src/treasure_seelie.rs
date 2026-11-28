//! Official `TreasureSeelieActivity`'s region groups and chests; its coins and orbs are not built.

use open_shen_ecs::prelude::*;
use open_shen_player_quest::intent::GroupUnload;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_resources::{
    ActivityTables, NewActivityType, TreasureSeelieRegionRow, WatcherTriggerType,
};
use open_shen_types::{ConfigId, GroupId};
use tracing::debug;

use crate::calendar::schedule_day_index;
use crate::cond::update_conds;
use crate::dungeon_context::opening_of_type;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::kind::ActivityKind;
use crate::proto::TreasureSeelieDetailBin;
use crate::record::{Activities, read_detail, write_detail};
use crate::vintage::{register, unregister};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: register_open_regions,
    on_settle: unregister_regions,
    on_login: register_open_regions,
    on_daily_refresh: register_open_regions,
    ..ActivityKind::base(NewActivityType::TreasureSeelie)
};

/// Official opens regions and loads their groups by server-only execs; `openDay` stands in.
fn register_open_regions(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(schedule) = schedule_of(world, player, activity) else {
        return;
    };
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let data = world.resource::<GameData>().0.clone();

    for group in region_groups(data.activity(), schedule, day) {
        register(world, player, group);
    }
}

/// Every region's group of the record's schedule, opened by now or not.
fn unregister_regions(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(schedule) = schedule_of(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let groups = region_groups(data.activity(), schedule, u32::MAX);
    unregister(world, player, groups, GroupUnload::Now);
}

/// Official `findRegionConfigByScheduleIdAndOpenDay` for each day up to `day`.
fn region_groups(tables: &ActivityTables, schedule: ActivityScheduleId, day: u32) -> Vec<GroupId> {
    let mut groups = Vec::new();
    for region in tables.treasure_seelie_regions.iter() {
        if region.schedule_id == schedule.0 && region.open_day <= day {
            groups.push(region.chest_group_id);
        }
    }

    groups
}

/// Official `onChestOpenEvent`: the active region's listed chests; all opened finish it.
pub fn on_chest_opened(world: &mut World, player: Entity, group_id: GroupId, config_id: ConfigId) {
    let opening = opening_of_type(world, player, NewActivityType::TreasureSeelie);
    let Some((activity, schedule)) = opening else {
        return;
    };
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let data = world.resource::<GameData>().0.clone();
    let mut detail =
        read_detail::<TreasureSeelieDetailBin>(world, player, activity).unwrap_or_default();
    let Some(region) = active_region(data.activity(), schedule, day, &detail) else {
        return debug!(
            "chest {config_id} of group {group_id}: no treasure seelie region is active"
        );
    };
    let listed = &region.chest_config_id_list;
    if region.chest_group_id != group_id || !listed.contains(&config_id) {
        return;
    }

    let saved = detail.regions.entry(region.id).or_default();
    if let Err(at) = saved.opened_chests.binary_search(&config_id.0) {
        saved.opened_chests.insert(at, config_id.0);
    }
    saved.is_done = listed
        .iter()
        .all(|chest| saved.opened_chests.contains(&chest.0));
    let done = saved.is_done;
    write_detail(world, player, activity, &detail);

    if done {
        let kind = WatcherTriggerType::TreasureSeelieDoneRegion;
        let finished = (activity, schedule, region.id);
        watcher::report_with(world, player, kind, &finished, done_region);
        update_conds(world, player);
    }
}

/// Official `getActiveRegion`: the earliest open region not yet done.
fn active_region<'a>(
    tables: &'a ActivityTables,
    schedule: ActivityScheduleId,
    day: u32,
    detail: &TreasureSeelieDetailBin,
) -> Option<&'a TreasureSeelieRegionRow> {
    let done = |region: &TreasureSeelieRegionRow| {
        let saved = detail.regions.get(&region.id);
        saved.is_some_and(|saved| saved.is_done)
    };

    tables
        .treasure_seelie_regions
        .iter()
        .filter(|region| region.schedule_id == schedule.0 && region.open_day <= day)
        .filter(|region| !done(region))
        .min_by_key(|region| region.open_day)
}

/// Official `TreasureSeelieDoneRegionWatcher`: p0 the activity, p1 the schedule, p2 the region.
fn done_region(
    config: &WatcherConfig,
    &(activity, schedule, region): &(ActivityId, ActivityScheduleId, u32),
) -> Option<Step> {
    let params = [activity.0, schedule.0, region];
    let matched = params
        .into_iter()
        .enumerate()
        .all(|(slot, value)| config.param(slot) == Some(value));

    matched.then_some(Step::Set(1))
}

fn schedule_of(world: &World, player: Entity, activity: ActivityId) -> Option<ActivityScheduleId> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    Some(record.schedule_id)
}

#[cfg(test)]
mod tests {
    use open_shen_player_quest::intent::{InitSuite, RegisterDynamicGroup};
    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_types::{SceneId, UnixMillis};

    use super::*;
    use crate::testing::*;

    fn open_chest(harness: &mut Harness, group_id: GroupId, config_id: ConfigId) {
        on_chest_opened(&mut harness.world, harness.player, group_id, config_id);
        harness.settle();
    }

    fn region_watchers(harness: &Harness) -> [u32; 2] {
        SEELIE_REGION_WATCHERS.map(|watcher_id| {
            let id = WatcherId::new(WatcherKind::Activity, watcher_id);
            let progress = watcher::progress(&harness.world, harness.player, id);
            progress.map_or(0, |progress| progress.cur)
        })
    }

    fn saved(harness: &Harness) -> TreasureSeelieDetailBin {
        let detail = read_detail(&harness.world, harness.player, ActivityId(SEELIE));
        detail.unwrap_or_default()
    }

    fn second_day(harness: &mut Harness) {
        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS + 3_600_000));
    }

    #[test]
    fn opening_every_chest_of_the_active_region_moves_its_mission_once() {
        let mut harness = open_seelie();
        let [first, second] = SEELIE_CHESTS[0];

        open_chest(&mut harness, SEELIE_GROUPS[0], first);
        assert_eq!(region_watchers(&harness), [0, 0]);
        open_chest(&mut harness, SEELIE_GROUPS[0], second);
        assert_eq!(region_watchers(&harness), [1, 0]);
        open_chest(&mut harness, SEELIE_GROUPS[0], second);

        assert_eq!(region_watchers(&harness), [1, 0]);
        harness.relog();
        let region = &saved(&harness).regions[&1];
        assert_eq!(region.opened_chests, [first.0, second.0]);
        assert!(region.is_done);
    }

    #[test]
    fn a_chest_of_another_region_or_group_moves_nothing() {
        let mut harness = open_seelie();
        second_day(&mut harness);
        let [first, second] = SEELIE_CHESTS[0];

        for chest in SEELIE_CHESTS[1] {
            open_chest(&mut harness, SEELIE_GROUPS[1], chest);
        }
        open_chest(&mut harness, SEELIE_GROUPS[0], ConfigId(72_034));
        open_chest(&mut harness, SEELIE_GROUPS[1], first);
        open_chest(&mut harness, GroupId(133_303_053), second);

        assert_eq!(region_watchers(&harness), [0, 0]);
        assert!(saved(&harness).regions.is_empty());
    }

    #[test]
    fn the_next_region_is_active_once_the_first_is_done() {
        let mut harness = open_seelie();
        second_day(&mut harness);
        for chest in SEELIE_CHESTS[0] {
            open_chest(&mut harness, SEELIE_GROUPS[0], chest);
        }

        for chest in SEELIE_CHESTS[1] {
            open_chest(&mut harness, SEELIE_GROUPS[1], chest);
        }

        assert_eq!(region_watchers(&harness), [1, 1]);
    }

    #[test]
    fn a_closed_treasure_seelie_counts_no_chest() {
        let mut harness = open_seelie();
        harness.apply_next(Vec::new());

        for chest in SEELIE_CHESTS[0] {
            open_chest(&mut harness, SEELIE_GROUPS[0], chest);
        }

        assert!(saved(&harness).regions.is_empty());
    }

    fn registered_groups(harness: &Harness) -> Vec<GroupId> {
        let registered = harness.caught().registered.iter();
        registered.map(|intent| intent.group_id).collect()
    }

    fn open_seelie() -> Harness {
        let mut harness = Harness::new();
        harness.apply_next(vec![month(SEELIE_SCHEDULE, SEELIE)]);
        harness.sent();
        harness
    }

    #[test]
    fn region_groups_keep_the_schedules_regions_open_by_the_day() {
        let tables = activity_tables();
        let schedule = ActivityScheduleId(SEELIE_SCHEDULE);

        assert_eq!(region_groups(&tables, schedule, 0), []);
        assert_eq!(region_groups(&tables, schedule, 1), [SEELIE_GROUPS[0]]);
        assert_eq!(region_groups(&tables, schedule, 2), SEELIE_GROUPS);
        assert_eq!(region_groups(&tables, ActivityScheduleId(1), 2), []);
    }

    #[test]
    fn the_open_regions_register_their_groups_until_settle() {
        let mut harness = open_seelie();

        let register = RegisterDynamicGroup {
            uid: UID,
            scene_id: SceneId(3),
            group_id: SEELIE_GROUPS[0],
            revise_level: 0,
            suite: InitSuite::Keep,
        };
        assert_eq!(harness.caught().registered, [register]);

        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS + 3_600_000));
        let [first, second] = SEELIE_GROUPS;
        assert_eq!(registered_groups(&harness), [first, first, second]);

        harness.world.resource_mut::<Caught>().registered.clear();
        harness.relog();
        assert_eq!(registered_groups(&harness), SEELIE_GROUPS);

        harness.apply_next(Vec::new());
        let unregistered = &harness.caught().unregistered;
        let groups: Vec<GroupId> = unregistered
            .iter()
            .flat_map(|intent| intent.groups.clone())
            .collect();
        assert_eq!(groups, SEELIE_GROUPS);
        assert!(
            unregistered
                .iter()
                .all(|intent| intent.unload == GroupUnload::Now)
        );
    }
}
