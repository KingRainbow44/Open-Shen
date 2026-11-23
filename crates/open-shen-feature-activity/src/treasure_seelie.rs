//! Official `TreasureSeelieActivity`'s region groups; its coins, chests and orbs are not built.

use open_shen_ecs::prelude::*;
use open_shen_player_quest::intent::GroupUnload;
use open_shen_resources::{ActivityTables, NewActivityType};
use open_shen_types::GroupId;

use crate::calendar::schedule_day_index;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::kind::ActivityKind;
use crate::record::Activities;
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

fn schedule_of(world: &World, player: Entity, activity: ActivityId) -> Option<ActivityScheduleId> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    Some(record.schedule_id)
}

#[cfg(test)]
mod tests {
    use open_shen_player_quest::intent::{InitSuite, RegisterDynamicGroup};
    use open_shen_types::{SceneId, UnixMillis};

    use super::*;
    use crate::testing::*;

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
