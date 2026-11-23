//! Official `ChannellerSlabActivity`'s camp groups; camp rotation, buffs and tokens are not built.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_quest::intent::GroupUnload;
use open_shen_resources::{NewActivityType, SlabTables};
use open_shen_types::GroupId;

use crate::calendar::schedule_day_index;
use crate::ids::ActivityId;
use crate::kind::ActivityKind;
use crate::record::Activities;
use crate::vintage::{register, unregister};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: register_open_camps,
    on_settle: unregister_camps,
    on_login: register_open_camps,
    on_daily_refresh: register_open_camps,
    ..ActivityKind::base(NewActivityType::ChannelerSlab)
};

/// Official opens stages by server-only execs; the stage's chapter `openDay` stands in.
fn register_open_camps(world: &mut World, player: Entity, activity: ActivityId) {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let Some(schedule) = record.map(|record| record.schedule_id) else {
        return;
    };
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let data = world.resource::<GameData>().0.clone();

    for group in active_camp_groups(&data.activity().slab, day) {
        register(world, player, group);
    }
}

/// Every stage's active camp, open or not, since the schedule may already be gone.
fn unregister_camps(world: &mut World, player: Entity, _: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let groups = active_camp_groups(&data.activity().slab, u32::MAX);
    unregister(world, player, groups, GroupUnload::Now);
}

/// Official `getStageActiveCampGroups` before any camp is done: each round's lowest camp id.
fn active_camp_groups(slab: &SlabTables, day: u32) -> Vec<GroupId> {
    let mut first_camps = BTreeMap::new();
    for camp in slab.camps.iter() {
        let chapter = slab.chapters.get(camp.stage_id);
        let is_open = chapter.is_some_and(|chapter| chapter.open_day <= day);
        if camp.wave_id != 0 && is_open {
            let round = (camp.stage_id, camp.wave_id);
            first_camps.entry(round).or_insert(camp.group_id);
        }
    }

    first_camps.into_values().collect()
}

#[cfg(test)]
mod tests {
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::*;

    fn registered_groups(harness: &Harness) -> Vec<GroupId> {
        let registered = harness.caught().registered.iter();
        registered.map(|intent| intent.group_id).collect()
    }

    #[test]
    fn active_camp_groups_take_each_open_rounds_first_camp() {
        let tables = activity_tables();
        let slab = &tables.slab;

        assert_eq!(active_camp_groups(slab, 0), []);
        assert_eq!(active_camp_groups(slab, 1), [FIRST_CAMP_GROUP]);
        assert_eq!(active_camp_groups(slab, 3), [FIRST_CAMP_GROUP, CAMP_GROUP]);
    }

    #[test]
    fn the_open_stages_register_their_first_camps_until_settle() {
        let mut harness = Harness::open(SLAB);
        assert_eq!(registered_groups(&harness), [FIRST_CAMP_GROUP]);

        harness.advance_to(UnixMillis(BEGIN.0 + 2 * DAY_MS + 3_600_000));
        let groups = registered_groups(&harness);
        assert_eq!(groups.last(), Some(&CAMP_GROUP));
        assert!(!groups.contains(&SECOND_CAMP_GROUP));

        harness.world.resource_mut::<Caught>().registered.clear();
        harness.relog();
        assert_eq!(registered_groups(&harness), [FIRST_CAMP_GROUP, CAMP_GROUP]);

        harness.apply_next(Vec::new());
        let unregistered = &harness.caught().unregistered;
        let groups: Vec<GroupId> = unregistered
            .iter()
            .flat_map(|intent| intent.groups.clone())
            .collect();
        assert_eq!(groups, [FIRST_CAMP_GROUP, CAMP_GROUP]);
    }
}
