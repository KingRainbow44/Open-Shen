//! The `GCG_FESTIVAL` kind (Heated Battle Mode): whether its match can run yet.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::GCGFestivalDetailInfo;
use open_shen_proto::game::activity_info::Detail;
use open_shen_resources::NewActivityType;

use crate::calendar::schedule_day_index;
use crate::dungeon_context::opening_of_type;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::kind::ActivityKind;

pub(crate) const KIND: ActivityKind = ActivityKind {
    detail,
    ..ActivityKind::base(NewActivityType::GcgFestival)
};

/// The opening record's schedule once its festival row reaches `openDay`, if its match can run.
pub fn open_mode_schedule(world: &World, player: Entity) -> Option<ActivityScheduleId> {
    let (_, schedule) = opening_of_type(world, player, NewActivityType::GcgFestival)?;
    let gcg = world.resource::<GameData>().0.gcg();
    let row = gcg.festivals.get(schedule.0)?;
    let day = schedule_day_index(world, schedule)?;
    let has_match = gcg.matches.get(row.match_id).is_some();

    // Official opens any mode; one multi cannot run would only fail its match button.
    (day >= row.open_day && row.mode_type.is_built() && has_match).then_some(schedule)
}

fn detail(world: &World, player: Entity, _: ActivityId) -> Option<Detail> {
    let open = open_mode_schedule(world, player).is_some();

    Some(Detail::GcgFestivalInfo(GCGFestivalDetailInfo {
        is_gcg_festival_mode_open: open,
        ..GCGFestivalDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        GcgFestivalMode, GcgFestivalRow, GcgMatchRow, GcgTables, ResourcePack, Table,
    };
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    fn festival_pack(open_day: u32, mode_type: GcgFestivalMode) -> ResourcePack {
        festival_pack_with_matches(
            open_day,
            mode_type,
            vec![GcgMatchRow {
                id: 101,
                ..GcgMatchRow::default()
            }],
        )
    }

    fn festival_pack_with_matches(
        open_day: u32,
        mode_type: GcgFestivalMode,
        matches: Vec<GcgMatchRow>,
    ) -> ResourcePack {
        let mut pack = test_pack();
        let row = GcgFestivalRow {
            id: 1,
            match_id: 101,
            mode_type,
            open_day,
            close_day: 10,
        };
        pack.set_gcg(GcgTables {
            festivals: Table::from_rows("festivals", vec![row]).unwrap(),
            matches: Table::from_rows("matches", matches).unwrap(),
            ..GcgTables::default()
        });

        pack
    }

    fn mode_open(harness: &Harness) -> Option<bool> {
        let info = activity_info(&harness.world, harness.player, ActivityId(GCG_FESTIVAL))?;
        match info.detail? {
            Detail::GcgFestivalInfo(festival) => Some(festival.is_gcg_festival_mode_open),
            _ => None,
        }
    }

    #[test]
    fn a_schedule_naming_a_festival_row_opens_its_mode_from_the_first_day() {
        let harness = Harness::open_in(GCG_FESTIVAL, festival_pack(1, GcgFestivalMode::Paimon));

        let schedule = open_mode_schedule(&harness.world, harness.player);

        assert_eq!(schedule, Some(ActivityScheduleId(1)));
        assert_eq!(mode_open(&harness), Some(true));
    }

    #[test]
    fn the_mode_stays_closed_until_its_open_day() {
        let mut harness = Harness::open_in(GCG_FESTIVAL, festival_pack(2, GcgFestivalMode::Paimon));

        let before = mode_open(&harness);
        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS));

        assert_eq!(before, Some(false));
        assert_eq!(mode_open(&harness), Some(true));
    }

    #[test]
    fn practice_and_reinforcements_schedules_open_their_modes() {
        for mode_type in [GcgFestivalMode::CostReduction, GcgFestivalMode::Fast] {
            let harness = Harness::open_in(GCG_FESTIVAL, festival_pack(1, mode_type));

            assert_eq!(mode_open(&harness), Some(true), "{mode_type:?}");
        }
    }

    #[test]
    fn the_pick_schedules_open_their_modes() {
        for mode_type in [GcgFestivalMode::Pick, GcgFestivalMode::RushPick] {
            let harness = Harness::open_in(GCG_FESTIVAL, festival_pack(1, mode_type));

            assert_eq!(mode_open(&harness), Some(true), "{mode_type:?}");
        }
    }

    #[test]
    fn the_automatic_artistry_schedule_opens_its_mode() {
        let harness = Harness::open_in(GCG_FESTIVAL, festival_pack(1, GcgFestivalMode::Abc));

        assert_eq!(mode_open(&harness), Some(true));
    }

    #[test]
    fn a_mode_whose_rules_are_not_built_stays_closed() {
        let pack = festival_pack(1, GcgFestivalMode::Unknown);
        let harness = Harness::open_in(GCG_FESTIVAL, pack);

        let schedule = open_mode_schedule(&harness.world, harness.player);

        assert_eq!(schedule, None);
        assert_eq!(mode_open(&harness), Some(false));
    }

    #[test]
    fn a_built_mode_whose_match_has_no_row_stays_closed() {
        let pack = festival_pack_with_matches(1, GcgFestivalMode::Fast, Vec::new());
        let harness = Harness::open_in(GCG_FESTIVAL, pack);

        let schedule = open_mode_schedule(&harness.world, harness.player);

        assert_eq!(schedule, None);
        assert_eq!(mode_open(&harness), Some(false));
    }

    #[test]
    fn a_schedule_no_festival_row_names_keeps_the_mode_closed() {
        let mut pack = test_pack();
        pack.set_gcg(GcgTables::default());
        let harness = Harness::open_in(GCG_FESTIVAL, pack);

        let schedule = open_mode_schedule(&harness.world, harness.player);

        assert_eq!(schedule, None);
        assert_eq!(mode_open(&harness), Some(false));
    }
}
