//! The treasure hunt V4 regions, on official 3.4's `TreasureSeelieActivity` twin (062).

use open_shen_ecs::prelude::*;
use open_shen_player_quest::intent::GroupUnload;
use open_shen_resources::{ActivityTables, NewActivityType, TreasureHuntV4RegionRow};
use open_shen_types::{ConfigId, GroupId};
use tracing::debug;

use crate::calendar::schedule_day_index;
use crate::cond::update_conds;
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::kind::ActivityKind;
use crate::proto::TreasureSeelieDetailBin;
use crate::record::{Activities, read_detail, write_detail};
use crate::vintage::{register, unregister};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: register_open_regions,
    on_settle: unregister_regions,
    on_login: register_open_regions,
    on_daily_refresh: register_open_regions,
    ..ActivityKind::base(NewActivityType::TreasureHuntV4)
};

/// The twin's open exec is server-only; `openDay` stands in (079 "Activity group loading execs").
fn register_open_regions(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(day) = record_day(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();

    for group in region_groups(data.activity(), day) {
        register(world, player, group);
    }
}

fn unregister_regions(world: &mut World, player: Entity, _: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let groups = region_groups(data.activity(), u32::MAX);
    unregister(world, player, groups, GroupUnload::Now);
}

fn region_groups(tables: &ActivityTables, day: u32) -> Vec<GroupId> {
    let regions = tables.treasure_hunt_v4_regions.iter();
    let open = regions.filter(|region| region.open_day <= day);
    open.map(|region| region.chest_group_id).collect()
}

/// The twin's `onChestOpenEvent`: the active region's listed chests; all opened finish it.
pub fn on_chest_opened(world: &mut World, player: Entity, group_id: GroupId, config_id: ConfigId) {
    let opening = opening_of_type(world, player, NewActivityType::TreasureHuntV4);
    let Some((activity, schedule)) = opening else {
        return;
    };
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let data = world.resource::<GameData>().0.clone();
    let mut detail =
        read_detail::<TreasureSeelieDetailBin>(world, player, activity).unwrap_or_default();
    let Some(region) = active_region(data.activity(), day, &detail) else {
        return debug!("chest {config_id} of group {group_id}: no treasure hunt region is active");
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
        update_conds(world, player);
    }
}

/// The twin's `getActiveRegion`: the earliest open region not yet done.
fn active_region<'a>(
    tables: &'a ActivityTables,
    day: u32,
    detail: &TreasureSeelieDetailBin,
) -> Option<&'a TreasureHuntV4RegionRow> {
    let done = |region: &TreasureHuntV4RegionRow| {
        let saved = detail.regions.get(&region.id);
        saved.is_some_and(|saved| saved.is_done)
    };

    tables
        .treasure_hunt_v4_regions
        .iter()
        .filter(|region| region.open_day <= day && !done(region))
        .min_by_key(|region| region.open_day)
}

/// `CondKind::TreasureHuntV4RegionDone`: the twin's `isRegionDoneByOpenDay` on region `params[0]`.
pub(crate) fn region_done(world: &World, player: Entity, [region, _]: [u32; 2]) -> bool {
    let opening = opening_of_type(world, player, NewActivityType::TreasureHuntV4);
    let Some((activity, _)) = opening else {
        return false;
    };
    let detail = read_detail::<TreasureSeelieDetailBin>(world, player, activity);
    let saved = detail
        .as_ref()
        .and_then(|detail| detail.regions.get(&region));

    saved.is_some_and(|saved| saved.is_done)
}

fn record_day(world: &World, player: Entity, activity: ActivityId) -> Option<u32> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    Some(schedule_day_index(world, record.schedule_id).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::cond::{self, CondKey, CondKind};
    use open_shen_player_quest::intent::{InitSuite, RegisterDynamicGroup};
    use open_shen_types::{SceneId, UnixMillis};

    use super::*;
    use crate::testing::*;

    fn open_hunt() -> Harness {
        let mut harness = Harness::new();
        harness.apply_next(vec![month(HUNT_V4_SCHEDULE, HUNT_V4)]);
        harness.sent();
        harness
    }

    fn second_day(harness: &mut Harness) {
        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS + 3_600_000));
    }

    fn open_chest(harness: &mut Harness, group_id: GroupId, config_id: ConfigId) {
        on_chest_opened(&mut harness.world, harness.player, group_id, config_id);
        harness.settle();
    }

    fn done(harness: &Harness, region: u32) -> bool {
        let key = CondKey {
            kind: CondKind::TreasureHuntV4RegionDone,
            params: [region, 0],
        };
        cond::eval(&harness.world, harness.player, key)
    }

    fn saved(harness: &Harness) -> TreasureSeelieDetailBin {
        let detail = read_detail(&harness.world, harness.player, ActivityId(HUNT_V4));
        detail.unwrap_or_default()
    }

    #[test]
    fn opening_every_listed_chest_of_the_active_region_finishes_it() {
        let mut harness = open_hunt();
        let [first, second] = HUNT_V4_CHESTS[0];

        open_chest(&mut harness, HUNT_V4_GROUPS[0], first);
        assert!(!done(&harness, 1));
        open_chest(&mut harness, HUNT_V4_GROUPS[0], second);

        assert!(done(&harness, 1));
        harness.relog();
        let region = &saved(&harness).regions[&1];
        assert_eq!(region.opened_chests, [second.0, first.0]);
        assert!(region.is_done);
        assert!(!done(&harness, 2));
    }

    #[test]
    fn a_chest_of_an_unopened_region_or_another_group_finishes_nothing() {
        let mut harness = open_hunt();
        let [first, second] = HUNT_V4_CHESTS[0];

        for chest in HUNT_V4_CHESTS[1] {
            open_chest(&mut harness, HUNT_V4_GROUPS[1], chest);
        }
        open_chest(&mut harness, HUNT_V4_GROUPS[0], ConfigId(713_017));
        open_chest(&mut harness, HUNT_V4_GROUPS[1], first);
        open_chest(&mut harness, GroupId(133_303_053), second);

        assert!(saved(&harness).regions.is_empty());
        assert!(!done(&harness, 1) && !done(&harness, 2));
    }

    #[test]
    fn the_next_region_is_active_once_the_first_is_done() {
        let mut harness = open_hunt();
        second_day(&mut harness);
        for chest in HUNT_V4_CHESTS[0] {
            open_chest(&mut harness, HUNT_V4_GROUPS[0], chest);
        }

        for chest in HUNT_V4_CHESTS[1] {
            open_chest(&mut harness, HUNT_V4_GROUPS[1], chest);
        }

        assert!(done(&harness, 1) && done(&harness, 2));
    }

    #[test]
    fn a_closed_treasure_hunt_reads_no_region_done() {
        let mut harness = open_hunt();
        for chest in HUNT_V4_CHESTS[0] {
            open_chest(&mut harness, HUNT_V4_GROUPS[0], chest);
        }

        harness.apply_next(Vec::new());

        assert!(!done(&harness, 1));
        for chest in HUNT_V4_CHESTS[1] {
            open_chest(&mut harness, HUNT_V4_GROUPS[1], chest);
        }
        assert!(!saved(&harness).regions.contains_key(&2));
    }

    #[test]
    fn region_groups_follow_the_open_day() {
        let tables = activity_tables();

        assert_eq!(region_groups(&tables, 0), []);
        assert_eq!(region_groups(&tables, 1), [HUNT_V4_GROUPS[0]]);
        assert_eq!(region_groups(&tables, 2), HUNT_V4_GROUPS);
    }

    #[test]
    fn the_open_regions_register_their_groups_until_settle() {
        let mut harness = open_hunt();

        let register = RegisterDynamicGroup {
            uid: UID,
            scene_id: SceneId(3),
            group_id: HUNT_V4_GROUPS[0],
            revise_level: 0,
            suite: InitSuite::Keep,
        };
        assert_eq!(harness.caught().registered, [register]);

        harness.apply_next(Vec::new());
        let unregistered = &harness.caught().unregistered;
        let groups: Vec<GroupId> = unregistered
            .iter()
            .flat_map(|intent| intent.groups.clone())
            .collect();
        assert_eq!(groups, HUNT_V4_GROUPS);
        assert!(
            unregistered
                .iter()
                .all(|intent| intent.unload == GroupUnload::Now)
        );
    }
}
