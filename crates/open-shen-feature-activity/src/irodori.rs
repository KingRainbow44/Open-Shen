//! Official `IrodoriActivity`'s flower themes, poetry and chess entry; their requests lack 7.2 ids.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_quest::vars::{VarOp, VarWrite, write_quest_vars};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    IrodoriActivityDetailInfo, IrodoriFlowerData, IrodoriPoetryData, IrodoriPoetryThemeData,
};
use open_shen_resources::{
    IrodoriPoetryEntityType, IrodoriPoetryRow, IrodoriPoetryTables, NewActivityType,
    WatcherTriggerType,
};
use open_shen_types::{DungeonId, Retcode};

use crate::dungeon_context::{ActivityDungeon, DungeonStart, opening_of_type};
use crate::event::{IrodoriFlowerThemeFinished, IrodoriPoetryFilled, IrodoriPoetryMinReached};
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{IrodoriDetailBin, IrodoriPoetryThemeBin};
use crate::record::{read_detail, write_detail};
use crate::vintage::day_index;

pub(crate) const KIND: ActivityKind = ActivityKind {
    detail,
    ..ActivityKind::base(NewActivityType::Irodori)
};

/// Official `enterChessDungeon` for the console; the level open check and card points cap are not made.
pub fn start_irodori_chess(
    world: &World,
    player: Entity,
    level_id: u32,
    is_hard_map: bool,
    card_ids: BTreeSet<u32>,
) -> Result<DungeonStart, Retcode> {
    opening_of_type(world, player, NewActivityType::Irodori).ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = &world.resource::<GameData>().0;
    let tables = &data.activity().irodori_chess;
    let level = tables.levels.get(level_id).ok_or(Retcode::FAIL)?;
    let map_id = if is_hard_map {
        level.hard_map_id
    } else {
        level.normal_map_id
    };
    let map = tables.maps.get(map_id).ok_or(Retcode::FAIL)?;

    Ok(DungeonStart {
        dungeon_id: DungeonId(map.dungeon_id),
        context: ActivityDungeon::IrodoriChess {
            level_id,
            is_hard_map,
            card_ids,
        },
        revise_level: None,
    })
}

/// Official `onChessDungeonSettle`: `Some(is_new_record)`, `None` with the Irodori closed.
pub fn chess_dungeon_settled(
    world: &mut World,
    player: Entity,
    level_id: u32,
    is_hard_map: bool,
    settle_score: u32,
) -> Option<bool> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::Irodori)?;
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    let level = detail.chess_levels.entry(level_id).or_default();
    let best = if is_hard_map {
        &mut level.hard_best_score
    } else {
        &mut level.normal_best_score
    };
    if settle_score <= *best {
        return Some(false);
    }

    *best = settle_score;
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
    Some(true)
}

/// Official GM `IRODORI FLOWER_FINISH`; `FAIL` for a theme with no row, where official is silent.
pub fn finish_flower_theme_by_gm(
    world: &mut World,
    player: Entity,
    theme_id: u32,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Irodori);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    if data
        .activity()
        .irodori_flower_themes
        .get(theme_id)
        .is_none()
    {
        return Err(Retcode::FAIL);
    }
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    if detail.satisfied_themes.contains(&theme_id) {
        return Ok(());
    }

    if let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        emit(world, IrodoriFlowerThemeFinished { uid, theme_id });
    }
    let kind = WatcherTriggerType::IrodoriFinishFlowerTheme;
    watcher::report_with(world, player, kind, &theme_id, theme_step);
    detail.satisfied_themes.push(theme_id);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    Ok(())
}

/// What the scanned entity is, official `findIndexIdByEntityInCurTheme`'s casts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoetryEntity {
    Gadget(u32),
    Monster(u32),
    Other,
}

/// Official `onScanEntityReq` past the seam's scene, MP and entity checks.
pub fn scan_entity(
    world: &mut World,
    player: Entity,
    entity: PoetryEntity,
) -> Result<IrodoriPoetryThemeData, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Irodori);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    let poetry = &data.activity().irodori_poetry;
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    let theme_id = current_theme(&detail, poetry);
    let row = poetry.themes.get(theme_id).ok_or(Retcode::FAIL)?;
    if day_index(world, player, activity) < row.unlock_day {
        return Err(Retcode::FAIL);
    }
    let (min, limit) = row.inspiration();
    let theme = theme_bin(&mut detail, theme_id);
    if progress(theme) >= limit {
        return Err(Retcode::IRODORI_POETRY_INSPIRATION_REACH_LIMIE);
    }
    let index_id = index_of(row, entity).ok_or(Retcode::FAIL)?;
    let Err(at) = theme.scanned_indexes.binary_search(&index_id) else {
        return Err(Retcode::IRODORI_POETRY_ENTITY_ALREADY_SCANNED);
    };

    theme.scanned_indexes.insert(at, index_id);
    let reached = progress(theme) == min;
    let theme_data = theme_data(row, theme);
    write_detail(world, player, activity, &detail);
    if reached && let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        emit(world, IrodoriPoetryMinReached { uid, theme_id });
    }
    send_info(world, player, activity);

    Ok(theme_data)
}

/// Official `onFillPoetryReq` past the seam's scene and MP checks.
pub fn fill_poetry(
    world: &mut World,
    player: Entity,
    theme_id: u32,
    line_id: u32,
) -> Result<IrodoriPoetryThemeData, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Irodori);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    let poetry = &data.activity().irodori_poetry;
    let mut detail = read_detail::<IrodoriDetailBin>(world, player, activity).unwrap_or_default();
    if theme_id != current_theme(&detail, poetry) {
        return Err(Retcode::IRODORI_POETRY_INVALID_THEME_ID);
    }
    let row = poetry.themes.get(theme_id);
    let row = row.ok_or(Retcode::IRODORI_POETRY_INVALID_THEME_ID)?;
    if day_index(world, player, activity) < row.unlock_day {
        return Err(Retcode::FAIL);
    }
    let (min, _) = row.inspiration();
    let theme = theme_bin(&mut detail, theme_id);
    if progress(theme) < min {
        return Err(Retcode::IRODORI_POETRY_NOT_GET_ALL_INSPIRATION);
    }
    if !available_lines(row, theme).contains(&line_id) {
        return Err(Retcode::IRODORI_POETRY_INVALID_LINE_ID);
    }
    let line = poetry.lines.get(line_id);
    let line = line.ok_or(Retcode::IRODORI_POETRY_INVALID_LINE_ID)?;
    let write = VarWrite {
        index: 1,
        value: line.var,
        op: VarOp::Set,
    };
    write_quest_vars(world, player, row.main_quest_id, &[write]).map_err(|_| Retcode::FAIL)?;

    theme.selected_line = line_id;
    let theme_data = theme_data(row, theme);
    write_detail(world, player, activity, &detail);
    if let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        emit(world, IrodoriPoetryFilled { uid, theme_id });
    }
    let kind = WatcherTriggerType::IrodoriFinishPoetryTheme;
    watcher::report_with(world, player, kind, &theme_id, theme_step);
    send_info(world, player, activity);

    Ok(theme_data)
}

/// Official `cur_theme_id`: 1 at the start, one up per fill, 0 past the last row.
fn current_theme(detail: &IrodoriDetailBin, poetry: &IrodoriPoetryTables) -> u32 {
    let themes = detail.poetry_themes.iter();
    let filled = themes.filter(|theme| theme.selected_line != 0).count();
    if filled >= poetry.themes.len() {
        return 0;
    }

    u32::try_from(filled + 1).unwrap_or(0)
}

fn theme_bin(detail: &mut IrodoriDetailBin, theme_id: u32) -> &mut IrodoriPoetryThemeBin {
    let themes = &mut detail.poetry_themes;
    let at = themes.iter().position(|theme| theme.theme_id == theme_id);
    let at = at.unwrap_or_else(|| {
        themes.push(IrodoriPoetryThemeBin {
            theme_id,
            ..IrodoriPoetryThemeBin::default()
        });
        themes.len() - 1
    });
    &mut themes[at]
}

fn progress(theme: &IrodoriPoetryThemeBin) -> u32 {
    u32::try_from(theme.scanned_indexes.len()).unwrap_or(u32::MAX)
}

/// Official `findIndexIdByEntityInCurTheme`: the id the theme's entity type reads, if listed.
fn index_of(row: &IrodoriPoetryRow, entity: PoetryEntity) -> Option<u32> {
    let index_id = match (row.entity_type, entity) {
        (IrodoriPoetryEntityType::Gather, PoetryEntity::Gadget(id)) => id,
        (IrodoriPoetryEntityType::Monster, PoetryEntity::Monster(id)) => id,
        _ => return None,
    };
    row.lists_index(index_id).then_some(index_id)
}

/// Official `updateAvaliablePoetryLineIdSet`: the line of each scan config with a scanned index.
fn available_lines(row: &IrodoriPoetryRow, theme: &IrodoriPoetryThemeBin) -> Vec<u32> {
    let scanned = |ids: &[u32]| ids.iter().any(|id| theme.scanned_indexes.contains(id));
    let configs = row.scan_config_list.iter();
    let configs = configs.filter(|config| scanned(&config.index_id_list));
    let lines: BTreeSet<u32> = configs.map(|config| config.line_id).collect();
    lines.into_iter().collect()
}

/// Official `poetryThemeToClient`.
fn theme_data(row: &IrodoriPoetryRow, theme: &IrodoriPoetryThemeBin) -> IrodoriPoetryThemeData {
    let (min_progress, max_progress) = row.inspiration();
    IrodoriPoetryThemeData {
        theme_id: row.id,
        min_progress,
        max_progress,
        scanned_index_list: theme.scanned_indexes.clone(),
        progress: progress(theme),
        selected_line_id: theme.selected_line,
        line_id_list: available_lines(row, theme),
        ..IrodoriPoetryThemeData::default()
    }
}

/// Official `poetryToClient`: every row by id, an unrecorded one with only its id and bounds.
fn poetry_data(detail: &IrodoriDetailBin, poetry: &IrodoriPoetryTables) -> IrodoriPoetryData {
    let unrecorded = IrodoriPoetryThemeBin::default();
    let recorded = |row: &IrodoriPoetryRow| {
        let mut themes = detail.poetry_themes.iter();
        themes.find(|theme| theme.theme_id == row.id)
    };
    let themes = poetry.themes.iter();
    let themes = themes.map(|row| theme_data(row, recorded(row).unwrap_or(&unrecorded)));

    IrodoriPoetryData {
        theme_data_list: themes.collect(),
        cur_theme_id: current_theme(detail, poetry),
        ..IrodoriPoetryData::default()
    }
}

/// Official `IrodoriFinishFlowerThemeWatcher` and its poetry twin: `param[0]` the theme.
fn theme_step(config: &WatcherConfig, theme_id: &u32) -> Option<Step> {
    (config.param(0) == Some(*theme_id)).then_some(Step::Add(1))
}

fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let detail = read_detail::<IrodoriDetailBin>(world, player, activity)?;
    let poetry = &world.resource::<GameData>().0.activity().irodori_poetry;
    let poetry_data = poetry_data(&detail, poetry);
    let flower_data = IrodoriFlowerData {
        finished_theme_list: detail.satisfied_themes,
        ..IrodoriFlowerData::default()
    };
    Some(Detail::IrodoriInfo(IrodoriActivityDetailInfo {
        flower_data: Some(flower_data),
        poetry_data: Some(poetry_data),
        ..IrodoriActivityDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_player_quest::quest_var;
    use open_shen_player_quest::state::{ParentQuest, QuestBook};
    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_protobuf::Message;
    use open_shen_resources::TypeName;
    use open_shen_types::{MainQuestId, UnixMillis};

    use super::*;
    use crate::proto::IrodoriChessLevelBin;
    use crate::testing::*;

    #[test]
    fn start_irodori_chess_needs_the_opening_activity_and_plays_the_levels_map() {
        let closed = Harness::new();
        let cards = BTreeSet::from([7, 9]);
        let closed_start = start_irodori_chess(&closed.world, closed.player, 1, false, cards);
        let harness = Harness::open(IRODORI);
        let start = |level_id, is_hard_map| {
            let cards = BTreeSet::from([7, 9]);
            start_irodori_chess(&harness.world, harness.player, level_id, is_hard_map, cards)
        };

        assert_eq!(closed_start, Err(Retcode::ACTIVITY_CLOSE));
        let expected = DungeonStart {
            dungeon_id: IRODORI_DUNGEON,
            context: ActivityDungeon::IrodoriChess {
                level_id: 1,
                is_hard_map: false,
                card_ids: BTreeSet::from([7, 9]),
            },
            revise_level: None,
        };
        assert_eq!(start(1, false), Ok(expected));
        let hard = start(1, true).map(|start| start.dungeon_id);
        assert_eq!(hard, Ok(IRODORI_HARD_DUNGEON));
        assert_eq!(start(404, false), Err(Retcode::FAIL));
    }

    fn finish(harness: &mut Harness, theme_id: u32) -> Result<(), Retcode> {
        let player = harness.player;
        let finished = finish_flower_theme_by_gm(&mut harness.world, player, theme_id);
        harness.settle();
        finished
    }

    fn satisfied(harness: &Harness) -> Vec<u32> {
        let record = harness.record(IRODORI);
        let detail = IrodoriDetailBin::decode(&record.detail[..]).unwrap();
        detail.satisfied_themes
    }

    fn theme_watcher(harness: &Harness) -> u32 {
        let id = WatcherId::new(WatcherKind::Activity, IRODORI_THEME_WATCHER);
        let progress = watcher::progress(&harness.world, harness.player, id);
        progress.map_or(0, |progress| progress.cur)
    }

    fn flower_detail(harness: &Harness) -> Option<IrodoriFlowerData> {
        let info = detail(&harness.world, harness.player, ActivityId(IRODORI))?;
        let Detail::IrodoriInfo(info) = info else {
            panic!("not an Irodori detail: {info:?}");
        };
        info.flower_data
    }

    fn scan(
        harness: &mut Harness,
        entity: PoetryEntity,
    ) -> Result<IrodoriPoetryThemeData, Retcode> {
        let player = harness.player;
        let scanned = scan_entity(&mut harness.world, player, entity);
        harness.settle();
        scanned
    }

    fn fill(
        harness: &mut Harness,
        theme_id: u32,
        line_id: u32,
    ) -> Result<IrodoriPoetryThemeData, Retcode> {
        let player = harness.player;
        let filled = fill_poetry(&mut harness.world, player, theme_id, line_id);
        harness.settle();
        filled
    }

    /// Holds both poetry themes' parent quests, so a fill can write their var 1.
    fn hold_poetry_quests(harness: &mut Harness) {
        let mains = [POETRY_MAIN, MainQuestId(POETRY_MAIN.0 + 1)];
        let book = QuestBook::with_parents(mains.map(ParentQuest::new));
        let player = harness.player;
        harness.world.entity_mut(player).insert(book);
    }

    fn poetry_detail(harness: &Harness) -> IrodoriPoetryData {
        let info = detail(&harness.world, harness.player, ActivityId(IRODORI)).unwrap();
        let Detail::IrodoriInfo(info) = info else {
            panic!("not an Irodori detail: {info:?}");
        };
        info.poetry_data.unwrap()
    }

    fn next_day(harness: &mut Harness) {
        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS));
    }

    #[test]
    fn a_scan_records_its_index_once_and_raises_the_minimum_once() {
        let mut harness = Harness::open(IRODORI);

        let first = scan(&mut harness, PoetryEntity::Gadget(702)).unwrap();
        let again = scan(&mut harness, PoetryEntity::Gadget(702));
        let second = scan(&mut harness, PoetryEntity::Gadget(701)).unwrap();
        let third = scan(&mut harness, PoetryEntity::Gadget(703)).unwrap();

        assert_eq!((first.progress, first.line_id_list), (1, vec![111]));
        assert_eq!(again, Err(Retcode::IRODORI_POETRY_ENTITY_ALREADY_SCANNED));
        assert_eq!(second.scanned_index_list, [701, 702]);
        assert_eq!((second.min_progress, second.max_progress), (2, 3));
        assert_eq!(third.line_id_list, [111, 112]);
        let reached = IrodoriPoetryMinReached {
            uid: UID,
            theme_id: 1,
        };
        assert_eq!(harness.caught().poetry_minimums, [reached]);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        assert_eq!(infos.len(), 3, "one info per recorded scan");
    }

    #[test]
    fn a_scan_of_another_type_an_unlisted_index_or_past_the_limit_is_refused() {
        let mut harness = Harness::open(IRODORI);

        let monster = scan(&mut harness, PoetryEntity::Monster(701));
        let unlisted = scan(&mut harness, PoetryEntity::Gadget(801));
        let other = scan(&mut harness, PoetryEntity::Other);
        for index_id in [701, 702, 703] {
            scan(&mut harness, PoetryEntity::Gadget(index_id)).unwrap();
        }
        let full = scan(&mut harness, PoetryEntity::Gadget(704));
        let mut closed = Harness::open(FUNGUS);
        let closed = scan(&mut closed, PoetryEntity::Gadget(701));

        for refused in [monster, unlisted, other] {
            assert_eq!(refused, Err(Retcode::FAIL));
        }
        assert_eq!(full, Err(Retcode::IRODORI_POETRY_INSPIRATION_REACH_LIMIE));
        assert_eq!(closed, Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn a_fill_writes_its_quest_var_chooses_the_line_and_moves_to_the_next_theme() {
        let mut harness = Harness::open(IRODORI);
        hold_poetry_quests(&mut harness);
        next_day(&mut harness);
        scan(&mut harness, PoetryEntity::Gadget(701)).unwrap();
        scan(&mut harness, PoetryEntity::Gadget(703)).unwrap();

        let filled = fill(&mut harness, 1, 112).unwrap();
        let refilled = fill(&mut harness, 1, 111);
        let monster = scan(&mut harness, PoetryEntity::Monster(801)).unwrap();
        fill(&mut harness, 2, 211).unwrap();

        assert_eq!(filled.selected_line_id, 112);
        assert_eq!(refilled, Err(Retcode::IRODORI_POETRY_INVALID_THEME_ID));
        assert_eq!(monster.theme_id, 2);
        let var = |main| quest_var(&harness.world, harness.player, main, 1);
        assert_eq!(var(POETRY_MAIN), Some(1));
        assert_eq!(var(MainQuestId(POETRY_MAIN.0 + 1)), Some(4));
        let fill_of = |theme_id| IrodoriPoetryFilled { uid: UID, theme_id };
        assert_eq!(harness.caught().poetry_fills, [fill_of(1), fill_of(2)]);
        let current = poetry_detail(&harness).cur_theme_id;
        assert_eq!(current, 0, "past the last theme");
    }

    #[test]
    fn a_fill_is_refused_in_officials_order() {
        let mut harness = Harness::open(IRODORI);

        let other_theme = fill(&mut harness, 2, 211);
        let too_few = fill(&mut harness, 1, 111);
        scan(&mut harness, PoetryEntity::Gadget(701)).unwrap();
        scan(&mut harness, PoetryEntity::Gadget(702)).unwrap();
        let unscanned_line = fill(&mut harness, 1, 112);
        let no_quest = fill(&mut harness, 1, 111);
        hold_poetry_quests(&mut harness);
        fill(&mut harness, 1, 111).unwrap();
        let locked = scan(&mut harness, PoetryEntity::Monster(802));
        next_day(&mut harness);
        scan(&mut harness, PoetryEntity::Monster(802)).unwrap();
        let no_line_row = fill(&mut harness, 2, 212);

        assert_eq!(other_theme, Err(Retcode::IRODORI_POETRY_INVALID_THEME_ID));
        assert_eq!(
            too_few,
            Err(Retcode::IRODORI_POETRY_NOT_GET_ALL_INSPIRATION)
        );
        assert_eq!(unscanned_line, Err(Retcode::IRODORI_POETRY_INVALID_LINE_ID));
        assert_eq!(no_quest, Err(Retcode::FAIL));
        assert_eq!(locked, Err(Retcode::FAIL));
        assert_eq!(no_line_row, Err(Retcode::IRODORI_POETRY_INVALID_LINE_ID));
        let fill_of = |theme_id| IrodoriPoetryFilled { uid: UID, theme_id };
        assert_eq!(harness.caught().poetry_fills, [fill_of(1)]);
    }

    #[test]
    fn the_detail_shows_every_poetry_theme_and_the_current_one() {
        let mut harness = Harness::open(IRODORI);
        let fresh = poetry_detail(&harness);

        scan(&mut harness, PoetryEntity::Gadget(703)).unwrap();

        assert_eq!(fresh.cur_theme_id, 1);
        let ids = fresh.theme_data_list.iter().map(|theme| theme.theme_id);
        assert_eq!(ids.collect::<Vec<_>>(), [1, 2]);
        let monsters = &fresh.theme_data_list[1];
        assert_eq!((monsters.min_progress, monsters.max_progress), (1, 2));
        assert_eq!(monsters.progress, 0);
        let scanned = &poetry_detail(&harness).theme_data_list[0];
        assert_eq!(scanned.scanned_index_list, [703]);
        assert_eq!(
            (scanned.progress, scanned.line_id_list.clone()),
            (1, vec![112])
        );
    }

    #[test]
    fn a_finished_theme_is_published_and_recorded_once() {
        let mut harness = Harness::open(IRODORI);

        assert_eq!(finish(&mut harness, 3), Ok(()));
        assert_eq!(finish(&mut harness, 1), Ok(()));
        assert_eq!(finish(&mut harness, 3), Ok(()));

        assert_eq!(satisfied(&harness), [3, 1]);
        let published = &harness.caught().flower_themes;
        let event = |theme_id| IrodoriFlowerThemeFinished { uid: UID, theme_id };
        assert_eq!(published[..], [event(3), event(1)]);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        assert_eq!(infos.len(), 2, "one info per newly satisfied theme");
    }

    #[test]
    fn an_unknown_theme_or_a_closed_activity_changes_nothing() {
        let mut harness = Harness::open(IRODORI);

        assert_eq!(finish(&mut harness, 5), Err(Retcode::FAIL));
        assert!(harness.record(IRODORI).detail.is_empty());

        let mut closed = Harness::open(FUNGUS);
        assert_eq!(finish(&mut closed, 1), Err(Retcode::ACTIVITY_CLOSE));

        for harness in [&harness, &closed] {
            assert!(harness.caught().flower_themes.is_empty());
        }
    }

    #[test]
    fn a_newly_satisfied_theme_moves_its_flower_theme_watcher_once() {
        let mut harness = Harness::open(IRODORI);

        finish(&mut harness, 1).unwrap();
        assert_eq!(theme_watcher(&harness), 0);
        finish(&mut harness, 3).unwrap();
        finish(&mut harness, 3).unwrap();

        assert_eq!(theme_watcher(&harness), 1);
    }

    #[test]
    fn the_detail_lists_the_satisfied_themes_and_nothing_else() {
        let mut harness = Harness::open(IRODORI);
        let fresh = flower_detail(&harness).unwrap_or_default();

        finish(&mut harness, 2).unwrap();
        finish(&mut harness, 4).unwrap();

        assert!(fresh.finished_theme_list.is_empty());
        let flowers = flower_detail(&harness).unwrap();
        assert_eq!(flowers.finished_theme_list, [2, 4]);
        assert!(flowers.used_flower_list.is_empty());
    }

    #[test]
    fn a_finished_theme_moves_its_flower_theme_watcher_once() {
        let mut harness = Harness::open(IRODORI);
        let watcher_of = |theme: &str| WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::IrodoriFinishFlowerTheme),
            params: [theme, "", "", "", ""].map(Box::from),
            progress: 1,
        };
        let theme_3 = WatcherId::new(WatcherKind::Activity, 12_012_303);
        let unnamed = WatcherId::new(WatcherKind::Activity, 12_012_399);
        let player = harness.player;
        watcher::add(&mut harness.world, player, theme_3, &watcher_of("3"));
        watcher::add(&mut harness.world, player, unnamed, &watcher_of(""));
        harness.settle();

        finish(&mut harness, 3).unwrap();
        finish(&mut harness, 1).unwrap();
        finish(&mut harness, 3).unwrap();

        let cur = |id| watcher::progress(&harness.world, player, id).map(|progress| progress.cur);
        assert_eq!(cur(theme_3), Some(1));
        assert_eq!(cur(unnamed), Some(0));
    }

    #[test]
    fn a_fill_moves_its_poetry_theme_watcher_once() {
        let mut harness = Harness::open(IRODORI);
        hold_poetry_quests(&mut harness);
        let watcher_of = |theme: &str| WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::IrodoriFinishPoetryTheme),
            params: [theme, "", "", "", ""].map(Box::from),
            progress: 1,
        };
        let theme_1 = WatcherId::new(WatcherKind::Activity, 12_012_101);
        let theme_2 = WatcherId::new(WatcherKind::Activity, 12_012_102);
        let player = harness.player;
        watcher::add(&mut harness.world, player, theme_1, &watcher_of("1"));
        watcher::add(&mut harness.world, player, theme_2, &watcher_of("2"));
        harness.settle();
        scan(&mut harness, PoetryEntity::Gadget(701)).unwrap();
        scan(&mut harness, PoetryEntity::Gadget(702)).unwrap();

        let refused = fill(&mut harness, 1, 112);
        fill(&mut harness, 1, 111).unwrap();

        assert_eq!(refused, Err(Retcode::IRODORI_POETRY_INVALID_LINE_ID));
        let cur = |id| watcher::progress(&harness.world, player, id).map(|progress| progress.cur);
        assert_eq!(cur(theme_1), Some(1));
        assert_eq!(cur(theme_2), Some(0));
    }

    fn chess_levels(harness: &Harness) -> BTreeMap<u32, IrodoriChessLevelBin> {
        let detail =
            read_detail::<IrodoriDetailBin>(&harness.world, harness.player, ActivityId(IRODORI));
        detail.map(|detail| detail.chess_levels).unwrap_or_default()
    }

    #[test]
    fn a_chess_settle_keeps_each_maps_best_and_says_when_it_is_new() {
        let mut harness = Harness::open(IRODORI);
        let player = harness.player;
        let world = &mut harness.world;

        let first = chess_dungeon_settled(world, player, 1, false, 300);
        let lower = chess_dungeon_settled(world, player, 1, false, 200);
        let hard = chess_dungeon_settled(world, player, 1, true, 100);
        let equal = chess_dungeon_settled(world, player, 1, false, 300);

        assert_eq!(
            (first, lower, hard, equal),
            (Some(true), Some(false), Some(true), Some(false))
        );
        let level = IrodoriChessLevelBin {
            normal_best_score: 300,
            hard_best_score: 100,
            ..IrodoriChessLevelBin::default()
        };
        assert_eq!(chess_levels(&harness), BTreeMap::from([(1, level)]));
    }

    #[test]
    fn a_chess_settle_with_the_irodori_closed_records_nothing() {
        let mut harness = Harness::new();
        let player = harness.player;

        let settled = chess_dungeon_settled(&mut harness.world, player, 1, false, 300);

        assert_eq!(settled, None);
    }
}
