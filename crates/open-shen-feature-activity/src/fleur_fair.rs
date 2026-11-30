//! Official `FleurFairActivity`: the dungeon unlock, its sections, the minigames and the detail.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::fleur_fair_minigame_info::Detail as MinigameDetail;
use open_shen_proto::game::{
    FleurFairActivityDetailInfo, FleurFairBalloonInfo, FleurFairChapterInfo,
    FleurFairDungeonSectionInfo, FleurFairFallInfo, FleurFairMinigameInfo, FleurFairMusicGameInfo,
};
use open_shen_resources::{
    ActivityDayExec, FleurFairChapterRow, FleurFairDungeonRow, FleurFairMiniGameRow,
    NewActivityActionType, NewActivityType, Table, TypeName,
};
use open_shen_types::{DungeonId, Retcode};
use tracing::debug;

use crate::calendar::schedule_day_index;
use crate::dungeon_context::opening_of_type;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::FleurFairDetailBin;
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    detail,
    ..ActivityKind::base(NewActivityType::FleurFair)
};

const UNLOCK: TypeName<NewActivityActionType> =
    TypeName::Known(NewActivityActionType::UnlockFleurFairDungeon);
const OPEN_SECTION: TypeName<NewActivityActionType> =
    TypeName::Known(NewActivityActionType::FleurFairOpenDungeonSection);

const BALLOON: &str = "FLEUR_FAIR_MINI_GAME_BALLOON";
const FALL: &str = "FLEUR_FAIR_MINI_GAME_FALL";
const MUSIC: &str = "FLEUR_FAIR_MINI_GAME_MUSIC";

/// A fleur fair exec official's `execAction` override runs; the content close is the base's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FleurFairExec {
    UnlockDungeon,
    OpenSection(u32),
    OpenMinigame(u32),
}

/// The gallery minigames whose settle keeps a best score.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScoredMinigame {
    Balloon,
    Fall,
}

impl ScoredMinigame {
    const fn type_name(self) -> &'static str {
        match self {
            Self::Balloon => BALLOON,
            Self::Fall => FALL,
        }
    }
}

/// Official `unlockDungeon`, `openDungeonSection` and `openMinigame`, each resending the info.
pub(crate) fn run_exec(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    exec: FleurFairExec,
) {
    let Some(mut saved) = read_detail::<FleurFairDetailBin>(world, player, activity) else {
        return debug!("fleur fair {activity:?}: no record for {exec:?}");
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();

    match exec {
        FleurFairExec::UnlockDungeon => saved.dungeon_unlocked = true,
        FleurFairExec::OpenSection(section) => {
            if !saved.dungeon_unlocked {
                debug!("fleur fair {activity:?}: section {section} opens on a locked dungeon");
            }
            if section_row(&tables.fleur_fair_dungeons, activity, section).is_none() {
                return debug!("fleur fair {activity:?}: section {section} has no dungeon row");
            }
            insert_sorted(&mut saved.open_sections, section);
        }
        FleurFairExec::OpenMinigame(minigame) => {
            if tables.fleur_fair_minigames.get(minigame).is_none() {
                return debug!("fleur fair {activity:?}: minigame {minigame} has no row");
            }
            insert_sorted(&mut saved.open_minigames, minigame);
        }
    }

    write_detail(world, player, activity, &saved);
    send_info(world, player, activity);
}

/// Official `getLastestDungeonSectionId` of the player's opening fleur fair; 0 without one.
pub fn latest_dungeon_section(world: &World, player: Entity) -> u32 {
    let Some((activity, schedule)) = opening_of_type(world, player, NewActivityType::FleurFair)
    else {
        return 0;
    };
    let Some(state) = state(world, player, activity, schedule) else {
        return 0;
    };

    state.open_sections.last().copied().unwrap_or(0)
}

/// Official `checkEnterDungeon`: the unlock, then the latest open section's dungeon.
pub(crate) fn check_enter_dungeon(
    world: &World,
    player: Entity,
    activity: ActivityId,
    schedule: ActivityScheduleId,
    dungeon_id: DungeonId,
) -> Result<(), Retcode> {
    let state = state(world, player, activity, schedule).ok_or(Retcode::FAIL)?;
    if !state.dungeon_unlocked {
        return Err(Retcode::FLEUR_FAIR_DUNGEON_LOCKED);
    }

    let latest = state.open_sections.last().copied().unwrap_or(0);
    let sections = &world
        .resource::<GameData>()
        .0
        .activity()
        .fleur_fair_dungeons;
    let row = section_row(sections, activity, latest).ok_or(Retcode::FAIL)?;
    if row.dungeon_id != dungeon_id {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// Official `onGalleryBalloonSettleEvent` and `onGalleryFallSettleEvent` for the single owner.
pub fn minigame_settled(
    world: &mut World,
    player: Entity,
    minigame: ScoredMinigame,
    gallery_id: u32,
    score: u32,
) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::FleurFair) else {
        return;
    };
    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
    else {
        return;
    };
    if record.content_closed {
        return debug!("fleur fair {activity:?}: content closed, gallery {gallery_id} not kept");
    }
    let begin = record.begin;

    let data = world.resource::<GameData>().0.clone();
    let minigames = &data.activity().fleur_fair_minigames;
    let row = minigames
        .iter()
        .find(|row| row.mini_game_type == minigame.type_name() && row.config_id == gallery_id);
    let Some(row) = row else {
        return debug!("fleur fair {activity:?}: no {minigame:?} minigame on gallery {gallery_id}");
    };
    let open_time = begin_secs_by_open_day(row.open_day, begin, *world.resource::<DailyRules>());
    let now_secs = world.resource::<WallClock>().now().0 / 1000;
    if now_secs < u64::from(open_time) {
        return debug!(
            "fleur fair {activity:?}: minigame {} is not open yet",
            row.id
        );
    }

    let mut saved = read_detail::<FleurFairDetailBin>(world, player, activity).unwrap_or_default();
    let best = saved.best_scores.entry(row.id).or_default();
    if score > *best {
        *best = score;
        write_detail(world, player, activity, &saved);
    }
    send_info(world, player, activity);
}

/// The saved state joined with the sections and unlock the day execs ran by today.
fn state(
    world: &World,
    player: Entity,
    activity: ActivityId,
    schedule: ActivityScheduleId,
) -> Option<FleurFairDetailBin> {
    let mut state = read_detail::<FleurFairDetailBin>(world, player, activity)?;
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let tables = world.resource::<GameData>().0.activity();
    let execs = tables.day_execs.get(activity.0);

    let unlocked = execs
        .iter()
        .any(|exec| exec.exec_type == UNLOCK && exec.open_day <= day);
    state.dungeon_unlocked |= unlocked;
    for section in sections_by_day(execs, &tables.fleur_fair_dungeons, activity, day) {
        insert_sorted(&mut state.open_sections, section);
    }

    Some(state)
}

fn section_row<'a>(
    sections: &'a Table<FleurFairDungeonRow>,
    activity: ActivityId,
    section: u32,
) -> Option<&'a FleurFairDungeonRow> {
    sections
        .iter()
        .find(|row| row.activity_id == activity.0 && row.section_id == section)
}

fn insert_sorted(ids: &mut Vec<u32>, id: u32) {
    if let Err(at) = ids.binary_search(&id) {
        ids.insert(at, id);
    }
}

/// The sections of `activity` with a row that an open section exec opened by `day`.
fn sections_by_day(
    execs: &[ActivityDayExec],
    sections: &Table<FleurFairDungeonRow>,
    activity: ActivityId,
    day: u32,
) -> BTreeSet<u32> {
    let mut opened = BTreeSet::new();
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

        if section_row(sections, activity, section).is_some() {
            opened.insert(section);
        } else {
            debug!("fleur fair {activity:?}: section {section} has no dungeon row");
        }
    }

    opened
}

/// Official `toClient`; music records are not built.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let state = state(world, player, activity, record.schedule_id)?;
    let rules = *world.resource::<DailyRules>();
    let open_time = |open_day| begin_secs_by_open_day(open_day, record.begin, rules);
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();

    let chapter_info = |chapter: &FleurFairChapterRow| FleurFairChapterInfo {
        chapter_id: chapter.chapter_id,
        open_time: open_time(chapter.open_day),
        ..FleurFairChapterInfo::default()
    };
    let chapter_info_list = tables
        .fleur_fair_chapters
        .iter()
        .map(chapter_info)
        .collect();

    let minigame_info_map = tables
        .fleur_fair_minigames
        .iter()
        .map(|row| (row.id, minigame_info(row, &state, open_time(row.open_day))))
        .collect();

    let section_info = |row: &FleurFairDungeonRow| FleurFairDungeonSectionInfo {
        section_id: row.section_id,
        open_time: open_time(row.open_day),
        is_open: state.open_sections.contains(&row.section_id),
        ..FleurFairDungeonSectionInfo::default()
    };
    let dungeon_section_info_map = tables
        .fleur_fair_dungeons
        .iter()
        .filter(|row| row.activity_id == activity.0)
        .map(|row| (row.section_id, section_info(row)))
        .collect();

    let preview = tables.fleur_fair_previews.get(activity.0);
    let content_close_time = preview.map_or(0, |preview| open_time(preview.activity_stay_time));

    Some(Detail::FleurFairInfo(FleurFairActivityDetailInfo {
        chapter_info_list,
        is_content_closed: record.content_closed,
        content_close_time,
        minigame_info_map,
        dungeon_section_info_map,
        is_dungeon_unlocked: state.dungeon_unlocked,
        ..FleurFairActivityDetailInfo::default()
    }))
}

/// Official `FleurFairMinigame::toClient` with each type's `toDetailClient`.
fn minigame_info(
    row: &FleurFairMiniGameRow,
    state: &FleurFairDetailBin,
    open_time: u32,
) -> FleurFairMinigameInfo {
    let best_score = state.best_scores.get(&row.id).copied().unwrap_or(0);
    let detail = match row.mini_game_type.as_str() {
        BALLOON => Some(MinigameDetail::BalloonInfo(FleurFairBalloonInfo {
            best_score,
            ..FleurFairBalloonInfo::default()
        })),
        FALL => Some(MinigameDetail::FallInfo(FleurFairFallInfo {
            best_score,
            ..FleurFairFallInfo::default()
        })),
        MUSIC => Some(MinigameDetail::MusicInfo(FleurFairMusicGameInfo::default())),
        _ => None,
    };

    FleurFairMinigameInfo {
        minigame_id: row.id,
        open_time,
        is_open: state.open_minigames.contains(&row.id),
        detail,
        ..FleurFairMinigameInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::MultiTable;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::dungeon_context::check_enter_activity_dungeon;
    use crate::testing::{
        BEGIN, DAY_MS, FLEUR_FAIR, FLEUR_FAIR_DUNGEON, FLEUR_FAIR_LATE_DUNGEON, Harness, NOW,
        activity_tables, fleur_fair_execs, fleur_fair_sections, test_pack,
    };

    /// No day exec, so only the cond execs a test runs open anything.
    fn without_day_execs() -> Harness {
        let mut pack = test_pack();
        let mut tables = activity_tables();
        tables.day_execs = MultiTable::default();
        pack.set_activity(tables);

        Harness::open_in(FLEUR_FAIR, pack)
    }

    fn exec(harness: &mut Harness, exec: FleurFairExec) {
        let player = harness.player;
        run_exec(&mut harness.world, player, ActivityId(FLEUR_FAIR), exec);
        harness.settle();
    }

    fn settled(harness: &mut Harness, minigame: ScoredMinigame, gallery_id: u32, score: u32) {
        let player = harness.player;
        minigame_settled(&mut harness.world, player, minigame, gallery_id, score);
        harness.settle();
    }

    fn saved(harness: &Harness) -> FleurFairDetailBin {
        let activity = ActivityId(FLEUR_FAIR);
        read_detail(&harness.world, harness.player, activity).unwrap()
    }

    fn info(harness: &Harness) -> FleurFairActivityDetailInfo {
        let activity = ActivityId(FLEUR_FAIR);
        match detail(&harness.world, harness.player, activity) {
            Some(Detail::FleurFairInfo(info)) => info,
            other => panic!("no fleur fair detail: {other:?}"),
        }
    }

    fn day_secs(day: u32) -> u32 {
        begin_secs_by_open_day(day, BEGIN, DailyRules::default())
    }

    #[test]
    fn the_latest_section_is_the_highest_an_exec_opened_by_the_day() {
        let (execs, sections) = (fleur_fair_execs(), fleur_fair_sections());
        let latest = |day| {
            let opened = sections_by_day(&execs, &sections, ActivityId(FLEUR_FAIR), day);
            opened.last().copied().unwrap_or(0)
        };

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

        let opened =
            |execs: &[ActivityDayExec], activity| sections_by_day(execs, &sections, activity, 9);

        assert!(opened(&[exec("9"), exec("one")], ActivityId(FLEUR_FAIR)).is_empty());
        assert!(opened(&[exec("1")], other_activity).is_empty());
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

    #[test]
    fn the_execs_unlock_open_sections_and_minigames_and_resend_the_info() {
        let mut harness = without_day_execs();
        let before = saved(&harness);

        exec(&mut harness, FleurFairExec::UnlockDungeon);
        exec(&mut harness, FleurFairExec::OpenSection(2));
        exec(&mut harness, FleurFairExec::OpenMinigame(1001));
        let sent = harness.sent_of::<ActivityInfoNotify>().len();
        harness.relog();

        assert_eq!(before, FleurFairDetailBin::default());
        assert_eq!(sent, 3);
        let after = saved(&harness);
        assert!(after.dungeon_unlocked);
        assert_eq!(
            (after.open_sections, after.open_minigames),
            (vec![2], vec![1001])
        );
        assert_eq!(latest_dungeon_section(&harness.world, harness.player), 2);
    }

    #[test]
    fn a_section_or_minigame_without_a_row_opens_nothing() {
        let mut harness = without_day_execs();

        exec(&mut harness, FleurFairExec::OpenSection(9));
        exec(&mut harness, FleurFairExec::OpenMinigame(9));

        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        assert_eq!(saved(&harness), FleurFairDetailBin::default());
        let mut closed = Harness::new();
        exec(&mut closed, FleurFairExec::UnlockDungeon);
        assert!(closed.sent_of::<ActivityInfoNotify>().is_empty());
    }

    #[test]
    fn the_entry_needs_the_unlock_and_the_latest_sections_dungeon() {
        let mut harness = without_day_execs();
        let check = |harness: &Harness, dungeon| {
            check_enter_activity_dungeon(&harness.world, harness.player, dungeon)
        };
        let locked = check(&harness, FLEUR_FAIR_DUNGEON);

        exec(&mut harness, FleurFairExec::UnlockDungeon);
        let no_section = check(&harness, FLEUR_FAIR_DUNGEON);
        exec(&mut harness, FleurFairExec::OpenSection(1));
        let first = [FLEUR_FAIR_DUNGEON, FLEUR_FAIR_LATE_DUNGEON].map(|id| check(&harness, id));
        exec(&mut harness, FleurFairExec::OpenSection(3));
        let late = [FLEUR_FAIR_DUNGEON, FLEUR_FAIR_LATE_DUNGEON].map(|id| check(&harness, id));

        assert_eq!(locked, Err(Retcode::FLEUR_FAIR_DUNGEON_LOCKED));
        assert_eq!(no_section, Err(Retcode::FAIL));
        assert_eq!(first, [Ok(()), Err(Retcode::FAIL)]);
        assert_eq!(late, [Err(Retcode::FAIL), Ok(())]);
    }

    #[test]
    fn the_detail_lists_chapters_minigames_and_sections_with_their_open_times() {
        let mut harness = Harness::open(FLEUR_FAIR);

        exec(&mut harness, FleurFairExec::OpenMinigame(1001));
        settled(&mut harness, ScoredMinigame::Balloon, 1001, 640);
        let info = info(&harness);

        let chapters: Vec<_> = info
            .chapter_info_list
            .iter()
            .map(|chapter| (chapter.chapter_id, chapter.open_time))
            .collect();
        assert_eq!(chapters, [(1, day_secs(1)), (2, day_secs(4))]);
        assert!(!info.is_content_closed && info.is_dungeon_unlocked);
        assert_eq!(info.content_close_time, day_secs(18));
        let balloon = &info.minigame_info_map[&1001];
        assert_eq!((balloon.open_time, balloon.is_open), (day_secs(1), true));
        let best = FleurFairBalloonInfo {
            best_score: 640,
            ..FleurFairBalloonInfo::default()
        };
        assert_eq!(balloon.detail, Some(MinigameDetail::BalloonInfo(best)));
        let late = &info.minigame_info_map[&1002];
        assert_eq!((late.open_time, late.is_open), (day_secs(4), false));
        let fall = &info.minigame_info_map[&2001].detail;
        assert!(matches!(fall, Some(MinigameDetail::FallInfo(_))));
        let music = &info.minigame_info_map[&3001].detail;
        assert!(matches!(music, Some(MinigameDetail::MusicInfo(_))));
        let sections: Vec<_> = (1..=3)
            .map(|id| {
                let section = &info.dungeon_section_info_map[&id];
                (section.section_id, section.open_time, section.is_open)
            })
            .collect();
        let expected = [
            (1, day_secs(1), true),
            (2, day_secs(4), false),
            (3, day_secs(7), false),
        ];
        assert_eq!(sections, expected);
    }

    #[test]
    fn a_single_owner_balloon_settle_keeps_the_best_score_of_its_minigame() {
        let mut harness = Harness::open(FLEUR_FAIR);

        settled(&mut harness, ScoredMinigame::Balloon, 1001, 500);
        settled(&mut harness, ScoredMinigame::Balloon, 1001, 300);
        settled(&mut harness, ScoredMinigame::Fall, 1001, 900);
        settled(&mut harness, ScoredMinigame::Balloon, 1003, 900);
        let sent = harness.sent_of::<ActivityInfoNotify>().len();

        assert_eq!(saved(&harness).best_scores, [(1001, 500)].into());
        assert_eq!(sent, 2);
        let mut closed = Harness::open(FLEUR_FAIR);
        let mut activities = closed.world.get_mut::<Activities>(closed.player).unwrap();
        let record = activities.records.get_mut(&ActivityId(FLEUR_FAIR)).unwrap();
        record.content_closed = true;
        settled(&mut closed, ScoredMinigame::Balloon, 1001, 500);
        assert!(saved(&closed).best_scores.is_empty());
    }
}
