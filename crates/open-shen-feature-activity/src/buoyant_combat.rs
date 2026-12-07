//! One gallery a day, its start checks and the daily detail.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    BuoyantCombatDailyInfo, BuoyantCombatDetailInfo, BuoyantCombatGallerySettleInfo,
    BuoyantCombatSettleInfo, BuoyantCombatSettleNotify,
};
use open_shen_resources::{BuoyantCombatLevelRow, NewActivityType, WatcherTriggerType};
use open_shen_types::Retcode;
use tracing::debug;

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::BuoyantCombatDetailBin;
use crate::record::{Activities, read_detail, write_detail};
use crate::send_to;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_daily_refresh: send_info,
    detail,
    ..ActivityKind::base(NewActivityType::BuoyantCombat)
};

/// Whether a gallery start or settle is valid, before the world checks the seam runs.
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

/// The level count: params 2 and 3, lists of the same length.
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

/// The gallery of each level of `activity`, which the settle stops.
pub fn level_galleries(world: &World, activity: ActivityId) -> Vec<u32> {
    let data = world.resource::<GameData>().0.clone();
    let levels = data
        .activity()
        .buoyant_combat
        .levels_of(activity.0)
        .into_iter();

    levels.map(|level| level.gallery_id).collect()
}

/// The settle on the owner, after the seam's world check.
pub fn gallery_settled(
    world: &mut World,
    player: Entity,
    settle: &BuoyantCombatGallerySettleInfo,
    world_check: Result<(), Retcode>,
) {
    // Step 1: Report the score and drop a failed gallery check.
    let kind = WatcherTriggerType::GalleryBuoyantCombatReachScore;
    watcher::report_with(world, player, kind, settle, reach_score_step);

    let checked = world_check.and_then(|()| check_gallery(world, player, settle.gallery_id));
    if let Err(retcode) = checked {
        return debug!(
            "buoyant combat gallery {} settled: {retcode:?}",
            settle.gallery_id
        );
    }

    // Step 2: Find the activity and the day of the gallery.
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::BuoyantCombat) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().buoyant_combat;
    let Some(level) = tables.level_of_gallery(activity.0, settle.gallery_id) else {
        return;
    };

    let day_count = tables.levels_of(activity.0).len();
    if usize::try_from(level.day_index).map_or(true, |day| day == 0 || day > day_count) {
        return debug!(
            "buoyant combat level {}: day {} out of range",
            level.id, level.day_index
        );
    }

    // Step 3: Record the best score.
    let mut detail =
        read_detail::<BuoyantCombatDetailBin>(world, player, activity).unwrap_or_default();
    let (is_new_record, old_level, new_level) = record_best(&mut detail, level, settle.final_score);
    write_detail(world, player, activity, &detail);

    if new_level > old_level {
        let kind = WatcherTriggerType::BuoyantCombatReachNewScoreLevel;
        let levels = (old_level, new_level);
        watcher::report_with(world, player, kind, &levels, score_level_step);
    }

    let notify = BuoyantCombatSettleNotify {
        gallery_id: settle.gallery_id,
        settle_info: Some(BuoyantCombatSettleInfo {
            settle_info: Some(settle.clone()),
            is_new_record,
            ..BuoyantCombatSettleInfo::default()
        }),
        ..BuoyantCombatSettleNotify::default()
    };

    send_to(world, player, notify);
    send_info(world, player, activity);
}

/// Books a score, returning whether it is a record and the score level before and after.
fn record_best(
    detail: &mut BuoyantCombatDetailBin,
    level: &BuoyantCombatLevelRow,
    score: u32,
) -> (bool, u32, u32) {
    let best = detail.best_scores.entry(level.day_index).or_default();
    let old_level = level.score_level(*best);
    let is_new_record = score > *best;
    if is_new_record {
        *best = score;
    }

    (is_new_record, old_level, level.score_level(*best))
}

/// `param[0]` the gallery, `param[1]` a score.
fn reach_score_step(
    config: &WatcherConfig,
    settle: &BuoyantCombatGallerySettleInfo,
) -> Option<Step> {
    let gallery = config.param(0) == Some(settle.gallery_id);
    let reached = config
        .param(1)
        .is_some_and(|score| settle.final_score >= score);

    (gallery && reached).then_some(Step::Add(1))
}

/// `param[0]` a level the best rose to or past.
fn score_level_step(config: &WatcherConfig, &(old, new): &(u32, u32)) -> Option<Step> {
    let level = config.param(0)?;

    (old < level && level <= new).then_some(Step::Add(1))
}

/// Each day's level with its start and its best.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let saved = read_detail::<BuoyantCombatDetailBin>(world, player, activity).unwrap_or_default();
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
        best_score: saved
            .best_scores
            .get(&level.day_index)
            .copied()
            .unwrap_or(0),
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
        ActivityWatcherRow, BuoyantCombatLevelRow, BuoyantCombatRow, BuoyantCombatTables,
        DungeonTables, GalleryRow, NewActivityRow, ResourcePack, Table, TriggerConfig, TypeName,
    };
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    const BUOYANT: u32 = 5030;
    const FIRST_GALLERY: u32 = 8002;
    const LATE_GALLERY: u32 = 8001;
    /// Counts runs of `FIRST_GALLERY` scoring 250 or more.
    const SCORE_WATCHER: u32 = 1_503_004;
    /// Counts new bests raising a day's score level from below 2 to 2 or more.
    const LEVEL_WATCHER: u32 = 1_503_010;

    fn pack() -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: BUOYANT,
            activity_type: TypeName::Known(NewActivityType::BuoyantCombat),
            watchers: vec![SCORE_WATCHER, LEVEL_WATCHER],
            ..NewActivityRow::default()
        });

        let mut watchers: Vec<ActivityWatcherRow> = tables.watchers.iter().cloned().collect();
        let mut params: [Box<str>; 5] = Default::default();
        params[0] = FIRST_GALLERY.to_string().into();
        params[1] = "250".into();
        watchers.push(ActivityWatcherRow {
            id: SCORE_WATCHER,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::GalleryBuoyantCombatReachScore),
                params,
            },
            progress: 10,
            ..ActivityWatcherRow::default()
        });

        let mut params: [Box<str>; 5] = Default::default();
        params[0] = "2".into();
        watchers.push(ActivityWatcherRow {
            id: LEVEL_WATCHER,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::BuoyantCombatReachNewScoreLevel),
                params,
            },
            progress: 10,
            ..ActivityWatcherRow::default()
        });

        tables.watchers = Table::from_rows("watchers", watchers).unwrap();
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let level = |id, day_index, gallery_id| BuoyantCombatLevelRow {
            id,
            day_index,
            gallery_id,
            watcher_score: vec![100, 250, 400],
        };

        let listed = BuoyantCombatRow { activity_id: BUOYANT, level_id_list: vec![1, 2] };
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

    fn settle(harness: &mut Harness, gallery_id: u32, score: u32, check: Result<(), Retcode>) {
        let player = harness.player;
        let settle = BuoyantCombatGallerySettleInfo {
            gallery_id,
            final_score: score,
            ..BuoyantCombatGallerySettleInfo::default()
        };
        gallery_settled(&mut harness.world, player, &settle, check);
    }

    fn bests(harness: &Harness) -> Vec<u32> {
        let info = activity_info(&harness.world, harness.player, ActivityId(BUOYANT));
        let Some(Detail::BuoyantCombatInfo(detail)) = info.and_then(|info| info.detail) else {
            panic!("no buoyant combat detail");
        };

        detail
            .daily_info_list
            .iter()
            .map(|day| day.best_score)
            .collect()
    }

    #[test]
    fn a_settle_keeps_its_days_best_and_notifies_each_run() {
        let mut harness = Harness::open_in(BUOYANT, pack());

        settle(&mut harness, FIRST_GALLERY, 300, Ok(()));
        settle(&mut harness, FIRST_GALLERY, 200, Ok(()));

        let notifies = harness.sent_of::<BuoyantCombatSettleNotify>();
        let shown = |notify: &BuoyantCombatSettleNotify| {
            let info = notify.settle_info.clone().unwrap();
            (
                notify.gallery_id,
                info.settle_info.unwrap().final_score,
                info.is_new_record,
            )
        };

        let shown: Vec<_> = notifies.iter().map(shown).collect();
        assert_eq!(
            shown,
            [(FIRST_GALLERY, 300, true), (FIRST_GALLERY, 200, false)]
        );
        assert_eq!(bests(&harness), [300, 0]);
        assert_eq!(harness.watcher_cur(SCORE_WATCHER), 1);
    }

    #[test]
    fn a_new_best_rising_past_a_score_level_moves_its_watcher() {
        let mut harness = Harness::open_in(BUOYANT, pack());
        for score in [120, 260, 200, 300, 500] {
            settle(&mut harness, FIRST_GALLERY, score, Ok(()));
        }
        assert_eq!(harness.watcher_cur(LEVEL_WATCHER), 1);
    }

    #[test]
    fn a_settle_before_its_day_or_outside_the_own_world_keeps_nothing_but_counts_the_score() {
        let mut harness = Harness::open_in(BUOYANT, pack());

        settle(&mut harness, LATE_GALLERY, 300, Ok(()));
        settle(
            &mut harness,
            FIRST_GALLERY,
            300,
            Err(Retcode::NOT_IN_SELF_SCENE),
        );

        assert!(harness.sent_of::<BuoyantCombatSettleNotify>().is_empty());
        assert_eq!(bests(&harness), [0, 0]);
        assert_eq!(harness.watcher_cur(SCORE_WATCHER), 1);
    }
}
