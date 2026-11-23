//! Official `FleurFairActivity`'s dungeon sections, opened by the day execs of the activity.

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    ActivityDayExec, FleurFairDungeonRow, NewActivityActionType, NewActivityType, Table, TypeName,
};
use tracing::debug;

use crate::calendar::schedule_day_index;
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;

const OPEN_SECTION: TypeName<NewActivityActionType> =
    TypeName::Known(NewActivityActionType::FleurFairOpenDungeonSection);

/// Official `getLastestDungeonSectionId` of the player's opening fleur fair; 0 without one.
pub fn latest_dungeon_section(world: &World, player: Entity) -> u32 {
    let Some((activity, schedule)) = opening_of_type(world, player, NewActivityType::FleurFair)
    else {
        return 0;
    };
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let tables = world.resource::<GameData>().0.activity();
    let execs = tables.day_execs.get(activity.0);

    latest_section(execs, &tables.fleur_fair_dungeons, activity, day)
}

/// The highest section of `activity` with a row that an open section exec opened by `day`.
fn latest_section(
    execs: &[ActivityDayExec],
    sections: &Table<FleurFairDungeonRow>,
    activity: ActivityId,
    day: u32,
) -> u32 {
    let mut latest = 0;
    for exec in execs {
        if exec.exec_type != OPEN_SECTION || exec.open_day > day {
            continue;
        }
        let Some(section) = exec.param.first().and_then(|param| param.parse().ok()) else {
            debug!(
                "fleur fair {activity:?}: open section param {:?} is no id",
                exec.param
            );
            continue;
        };

        let known = sections
            .iter()
            .any(|row| row.activity_id == activity.0 && row.section_id == section);
        if known {
            latest = latest.max(section);
        } else {
            debug!("fleur fair {activity:?}: section {section} has no dungeon row");
        }
    }

    latest
}

#[cfg(test)]
mod tests {
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::{DAY_MS, FLEUR_FAIR, Harness, NOW, fleur_fair_execs, fleur_fair_sections};

    #[test]
    fn the_latest_section_is_the_highest_an_exec_opened_by_the_day() {
        let (execs, sections) = (fleur_fair_execs(), fleur_fair_sections());
        let latest = |day| latest_section(&execs, &sections, ActivityId(FLEUR_FAIR), day);

        assert_eq!([0, 1, 3, 4, 9].map(latest), [0, 1, 1, 2, 2]);
    }

    #[test]
    fn a_section_without_a_dungeon_row_or_a_bad_param_opens_nothing() {
        let sections = fleur_fair_sections();
        let exec = |param: &str| ActivityDayExec {
            activity_id: FLEUR_FAIR,
            open_day: 1,
            exec_type: OPEN_SECTION,
            param: vec![param.to_owned()],
        };
        let other_activity = ActivityId(FLEUR_FAIR + 1);

        let latest =
            |execs: &[ActivityDayExec], activity| latest_section(execs, &sections, activity, 9);

        assert_eq!(latest(&[exec("3"), exec("one")], ActivityId(FLEUR_FAIR)), 0);
        assert_eq!(latest(&[exec("1")], other_activity), 0);
    }

    #[test]
    fn the_players_section_follows_the_opening_schedules_day() {
        let mut harness = Harness::open(FLEUR_FAIR);
        let first_day = latest_dungeon_section(&harness.world, harness.player);

        harness.advance_to(UnixMillis(NOW.0 + 3 * DAY_MS));

        assert_eq!(first_day, 1);
        assert_eq!(latest_dungeon_section(&harness.world, harness.player), 2);
        let closed = Harness::new();
        assert_eq!(latest_dungeon_section(&closed.world, closed.player), 0);
    }
}
