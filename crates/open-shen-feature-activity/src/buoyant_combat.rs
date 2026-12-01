//! Official `BuoyantCombatActivity`: one gallery a day, its start checks and the daily detail.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{BuoyantCombatDailyInfo, BuoyantCombatDetailInfo};
use open_shen_resources::NewActivityType;
use open_shen_types::Retcode;

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::record::Activities;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_daily_refresh: send_info,
    detail,
    ..ActivityKind::base(NewActivityType::BuoyantCombat)
};

/// Official `isGalleryStartOrSettleValid` before its world checks, which the seam runs.
pub fn check_gallery(world: &World, player: Entity, gallery_id: u32) -> Result<(), Retcode> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::BuoyantCombat)
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let record = record.filter(|record| !record.content_closed);
    let record = record.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().buoyant_combat;
    let level = tables.level_of_gallery(activity.0, gallery_id);
    let level = level.ok_or(Retcode::NOT_FOUND_CONFIG)?;

    let rules = *world.resource::<DailyRules>();
    let opens = u64::from(begin_secs_by_open_day(level.day_index, record.begin, rules));
    if world.resource::<WallClock>().now().as_secs() < opens {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// Official `BuoyantCombatParam`'s level count: params 2 and 3, lists of the same length.
pub fn difficulty_levels(world: &World, gallery_id: u32) -> usize {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.dungeon().galleries.get(gallery_id) else {
        return 0;
    };
    let list = |slot: usize| -> Option<Vec<u32>> {
        let param = row.param.get(slot)?;
        let items = param.split(',').map(|item| item.trim().parse().ok());
        items.collect()
    };

    match (list(2), list(3)) {
        (Some(scores), Some(levels)) if scores.len() == levels.len() => scores.len(),
        _ => 0,
    }
}

/// The gallery of each level of `activity`, which official's settle stops.
pub fn level_galleries(world: &World, activity: ActivityId) -> Vec<u32> {
    let data = world.resource::<GameData>().0.clone();
    let levels = data
        .activity()
        .buoyant_combat
        .levels_of(activity.0)
        .into_iter();
    levels.map(|level| level.gallery_id).collect()
}

/// Official `toClient`: each day's level with its start; no best is kept until a gallery settles.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let rules = *world.resource::<DailyRules>();
    let data = world.resource::<GameData>().0.clone();
    let levels = data
        .activity()
        .buoyant_combat
        .levels_of(activity.0)
        .into_iter();
    let daily = levels.map(|level| BuoyantCombatDailyInfo {
        start_time: begin_secs_by_open_day(level.day_index, record.begin, rules),
        best_score: 0,
        ..BuoyantCombatDailyInfo::default()
    });

    Some(Detail::BuoyantCombatInfo(BuoyantCombatDetailInfo {
        daily_info_list: daily.collect(),
        ..BuoyantCombatDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        BuoyantCombatLevelRow, BuoyantCombatRow, BuoyantCombatTables, DungeonTables, GalleryRow,
        NewActivityRow, ResourcePack, Table, TypeName,
    };
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    const BUOYANT: u32 = 5030;
    const FIRST_GALLERY: u32 = 8002;
    const LATE_GALLERY: u32 = 8001;

    fn pack() -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: BUOYANT,
            activity_type: TypeName::Known(NewActivityType::BuoyantCombat),
            ..NewActivityRow::default()
        });
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let level = |id, day_index, gallery_id| BuoyantCombatLevelRow {
            id,
            day_index,
            gallery_id,
        };
        let listed = BuoyantCombatRow {
            activity_id: BUOYANT,
            level_id_list: vec![1, 2],
        };
        tables.buoyant_combat = BuoyantCombatTables {
            activities: Table::from_rows("buoyant", vec![listed]).unwrap(),
            levels: Table::from_rows(
                "buoyant levels",
                vec![level(1, 3, LATE_GALLERY), level(2, 1, FIRST_GALLERY)],
            )
            .unwrap(),
        };

        let mut pack = test_pack();
        pack.set_activity(tables);
        let gallery = |id, param: [&str; 4]| GalleryRow {
            id,
            param: param.map(str::to_owned).to_vec(),
            ..GalleryRow::default()
        };
        let galleries = vec![
            gallery(FIRST_GALLERY, ["1:2", "3:4", "44,64,84", "1,2,3"]),
            gallery(LATE_GALLERY, ["", "", "44,64", "1"]),
        ];
        pack.set_dungeon(DungeonTables {
            galleries: Table::from_rows("galleries", galleries).unwrap(),
            ..DungeonTables::default()
        });
        pack
    }

    #[test]
    fn a_gallery_starts_from_its_level_day_with_the_activity_open() {
        let closed = Harness::new();
        let refused = check_gallery(&closed.world, closed.player, FIRST_GALLERY);
        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));

        let mut harness = Harness::open_in(BUOYANT, pack());
        let check =
            |harness: &Harness, gallery| check_gallery(&harness.world, harness.player, gallery);
        assert_eq!(check(&harness, FIRST_GALLERY), Ok(()));
        assert_eq!(check(&harness, LATE_GALLERY), Err(Retcode::FAIL));
        assert_eq!(check(&harness, 404), Err(Retcode::NOT_FOUND_CONFIG));
        harness.advance_to(UnixMillis(BEGIN.0 + 3 * DAY_MS));
        assert_eq!(check(&harness, LATE_GALLERY), Ok(()));

        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        let record = activities.records.get_mut(&ActivityId(BUOYANT)).unwrap();
        record.content_closed = true;
        assert_eq!(check(&harness, FIRST_GALLERY), Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn a_gallerys_levels_are_its_two_matching_param_lists() {
        let harness = Harness::open_in(BUOYANT, pack());
        let world = &harness.world;

        assert_eq!(difficulty_levels(world, FIRST_GALLERY), 3);
        assert_eq!(difficulty_levels(world, LATE_GALLERY), 0);
        assert_eq!(difficulty_levels(world, 404), 0);
        assert_eq!(
            level_galleries(world, ActivityId(BUOYANT)),
            [FIRST_GALLERY, LATE_GALLERY]
        );
    }

    #[test]
    fn the_detail_lists_each_days_level_with_its_start() {
        let harness = Harness::open_in(BUOYANT, pack());

        let info = activity_info(&harness.world, harness.player, ActivityId(BUOYANT));
        let Some(Detail::BuoyantCombatInfo(detail)) = info.and_then(|info| info.detail) else {
            panic!("no buoyant combat detail");
        };
        let starts: Vec<u32> = detail
            .daily_info_list
            .iter()
            .map(|day| day.start_time)
            .collect();
        let rules = *harness.world.resource::<DailyRules>();
        let day = |open_day| begin_secs_by_open_day(open_day, BEGIN, rules);
        assert_eq!(starts, [day(1), day(3)]);
    }
}
