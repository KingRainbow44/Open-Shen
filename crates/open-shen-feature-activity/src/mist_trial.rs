//! What 053's mist trial calls read of official `MistTrialActivity`; no kind of its own.

use open_shen_ecs::prelude::*;
use open_shen_resources::{ActivityMistTrialLevelRow, NewActivityType, ResourcePack};
use open_shen_types::DungeonId;

use crate::ids::ActivityScheduleId;
use crate::record::Activities;

/// Official `findOpenningActivity<MistTrialActivity>`: an opening `MISTTRIAL` record's schedule.
pub fn opening_schedule(world: &World, player: Entity) -> Option<ActivityScheduleId> {
    let activities = world.get::<Activities>(player)?;
    let data = world.resource::<GameData>().0.clone();
    let now = world.resource::<WallClock>().now();
    let is_mist_trial = |id: u32| {
        data.activity()
            .activities
            .get(id)
            .is_some_and(|row| row.activity_type.known() == Some(NewActivityType::Misttrial))
    };

    activities
        .iter()
        .find(|(id, record)| record.is_opening(now) && is_mist_trial(id.0))
        .map(|(_, record)| record.schedule_id)
}

/// Official `findLevelIdByScheduleIdAndDungeonId`, then the level row by its id.
pub fn level(
    data: &ResourcePack,
    schedule: ActivityScheduleId,
    dungeon: DungeonId,
) -> Option<&ActivityMistTrialLevelRow> {
    data.activity()
        .mist_trial_levels
        .iter()
        .find(|row| row.schedule_id == schedule.0 && row.dungeon_id == dungeon)
}

#[cfg(test)]
mod tests {
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::{
        BANNER, BEGIN, DAY_MS, Harness, MIST_TRIAL, MIST_TRIAL_DUNGEON, MIST_TRIAL_LEVEL, entry,
    };

    #[test]
    fn opening_schedule_finds_an_opening_mist_trial_record_only() {
        let mut harness = Harness::open(BANNER);
        assert_eq!(opening_schedule(&harness.world, harness.player), None);

        let later = UnixMillis(BEGIN.0 + 40 * DAY_MS);
        let closed = entry(2, MIST_TRIAL, later, UnixMillis(later.0 + DAY_MS));
        harness.apply_next(vec![closed]);
        assert_eq!(opening_schedule(&harness.world, harness.player), None);

        let open = entry(3, MIST_TRIAL, BEGIN, UnixMillis(BEGIN.0 + 30 * DAY_MS));
        harness.apply_next(vec![open]);
        assert_eq!(
            opening_schedule(&harness.world, harness.player),
            Some(ActivityScheduleId(3))
        );
    }

    #[test]
    fn level_reads_the_row_of_the_schedule_and_dungeon() {
        let harness = Harness::new();
        let data = harness.world.resource::<GameData>().0.clone();

        let found = level(&data, ActivityScheduleId(1), MIST_TRIAL_DUNGEON);
        let other_schedule = level(&data, ActivityScheduleId(3), MIST_TRIAL_DUNGEON);
        let other_dungeon = level(&data, ActivityScheduleId(1), DungeonId(9999));

        assert_eq!(found.map(|row| row.id), Some(MIST_TRIAL_LEVEL));
        assert!(other_schedule.is_none());
        assert!(other_dungeon.is_none());
    }
}
