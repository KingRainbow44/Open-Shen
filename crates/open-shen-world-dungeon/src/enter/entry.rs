//! What a dungeon entrance lists.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_resources::{
    DungeonEntryCond, DungeonEntryRow, LogicType, QuestContentType, ResourcePack, ScenePointKind,
};
use open_shen_types::{DungeonId, PointId, QuestId, SceneId};

/// One Adventurer's Handbook entrance.
#[derive(Debug, PartialEq, Eq)]
pub struct DailyEntrance {
    /// The `DungeonEntryExcelConfigData` id.
    pub config_id: u32,
    pub point_id: PointId,
    pub recommend: Option<DungeonId>,
    /// Without it the Domains page offers a Quick Challenge or nothing, never the entrance.
    pub unlocked: bool,
    /// The 7.2 Domains page lists an entrance as open only with this or `isDefaultOpen`.
    pub explorable: bool,
    /// The 7.2 Domains row merges these dungeons' reward previews into its reward icons.
    pub dungeons: Vec<DungeonId>,
}

/// What an entrance panel lists, and the dungeon it opens on.
#[derive(Debug, PartialEq, Eq)]
pub struct EntranceList {
    pub dungeons: Vec<DungeonId>,
    pub recommend: Option<DungeonId>,
}

/// The player side of a listing: the level and the dungeons passed.
#[derive(Clone, Copy, Debug)]
pub struct Progress<'a> {
    pub level: u32,
    pub passed: &'a BTreeSet<DungeonId>,
}

impl Progress<'_> {
    /// A dungeon whose row names a `prevDungeonId` not yet passed is skipped.
    fn has_unlocked(&self, data: &ResourcePack, dungeon: DungeonId) -> bool {
        let row = data.dungeon().dungeons.get(dungeon);
        let row = row.expect("point_dungeons keeps only dungeons with a row");

        row.prev_dungeon_id == DungeonId(0) || self.passed.contains(&row.prev_dungeon_id)
    }
}

/// An entrance's dungeons by the part they are read from, each with a row.
#[derive(Clone)]
struct PointDungeons {
    own: Vec<DungeonId>,
    daily: Vec<DungeonId>,
    rostered: BTreeSet<DungeonId>,
}

impl PointDungeons {
    fn into_list(self) -> Vec<DungeonId> {
        let mut dungeons = self.own;
        dungeons.extend(self.daily);
        dungeons.extend(self.rostered);

        dungeons
    }
}

/// Quests whose `ENTER_DUNGEON` finish names this point.
pub fn quest_dungeons(
    data: &ResourcePack,
    scene_id: SceneId,
    point_id: PointId,
) -> BTreeMap<DungeonId, Vec<QuestId>> {
    let mut quests: BTreeMap<DungeonId, Vec<QuestId>> = BTreeMap::new();
    for sub in data.quest().subs.iter() {
        for content in &sub.finish_cond {
            if content.kind.known() != Some(QuestContentType::EnterDungeon) {
                continue;
            }

            let param = |index| content.params.get(index).copied().unwrap_or(0);
            // An empty scene means any scene; an unparsable one refuses to load the data.
            let scene = match &*content.param_str {
                "" => Some(0),
                text => text.parse::<u32>().ok(),
            };

            let named = param(1) != 0
                && param(1) == i64::from(point_id.0)
                && scene.is_some_and(|scene| scene == 0 || scene == scene_id.0);
            let Ok(dungeon) = u32::try_from(param(0)) else {
                continue;
            };

            if named {
                quests.entry(DungeonId(dungeon)).or_default().push(sub.id);
            }
        }
    }

    quests
}

/// `started` is the start time of an unfinished quest.
pub fn entrance_list(
    data: &ResourcePack,
    scene_id: SceneId,
    point_id: PointId,
    week_day: u32,
    progress: Progress<'_>,
    started: impl Fn(QuestId) -> Option<u32>,
    roster: impl Fn(u32) -> BTreeSet<DungeonId>,
) -> Option<EntranceList> {
    let mut live: Vec<(u32, DungeonId)> = quest_dungeons(data, scene_id, point_id)
        .into_iter()
        .filter_map(|(dungeon, quests)| Some((quests.into_iter().find_map(&started)?, dungeon)))
        .collect();
    live.sort_unstable();
    let quest_listed: Vec<DungeonId> = live.into_iter().map(|(_, dungeon)| dungeon).collect();

    let mut point = point_dungeons(data, scene_id, point_id, week_day, roster)?;
    // Quest dungeons are skipped and `dungeonIds` alone is gated; daily and roster may repeat one.
    point.own.retain(|&dungeon| {
        !quest_listed.contains(&dungeon) && progress.has_unlocked(data, dungeon)
    });

    let own = point.into_list();

    let recommend = quest_listed
        .first()
        .copied()
        .or_else(|| recommend(data, &own, progress.level));
    let mut dungeons = quest_listed;
    dungeons.extend(own);

    Some(EntranceList { dungeons, recommend })
}

/// `started` as in `entrance_list`, `roster` as in `dungeons_at`.
pub fn dungeon_exists(
    data: &ResourcePack,
    scene_id: SceneId,
    point_id: PointId,
    dungeon_id: DungeonId,
    week_day: u32,
    started: impl Fn(QuestId) -> Option<u32>,
    roster: impl Fn(u32) -> BTreeSet<DungeonId>,
) -> bool {
    let quests = quest_dungeons(data, scene_id, point_id);
    let quest_live = quests
        .get(&dungeon_id)
        .is_some_and(|quests| quests.iter().any(|&quest| started(quest).is_some()));

    quest_live
        || dungeons_at(data, scene_id, point_id, week_day, roster)
            .is_some_and(|dungeons| dungeons.contains(&dungeon_id))
}

/// `dungeonIds`, the daily domains of `week_day`, then `roster`'s open pools, none off an entrance.
pub fn dungeons_at(
    data: &ResourcePack,
    scene_id: SceneId,
    point_id: PointId,
    week_day: u32,
    roster: impl Fn(u32) -> BTreeSet<DungeonId>,
) -> Option<Vec<DungeonId>> {
    point_dungeons(data, scene_id, point_id, week_day, roster).map(PointDungeons::into_list)
}

fn point_dungeons(
    data: &ResourcePack,
    scene_id: SceneId,
    point_id: PointId,
    week_day: u32,
    roster: impl Fn(u32) -> BTreeSet<DungeonId>,
) -> Option<PointDungeons> {
    let point = data.scene().points.get(&scene_id)?.get(point_id)?;
    if point.kind != ScenePointKind::DungeonEntry {
        return None;
    }

    let tables = data.dungeon();
    let has_row = |dungeon: &DungeonId| tables.dungeons.get(*dungeon).is_some();
    let mut daily = Vec::new();
    for &random_id in &point.dungeon_random_list {
        let day: BTreeSet<DungeonId> = tables
            .dailies
            .get(random_id)
            .map(|daily| daily.on(week_day).iter().copied().collect())
            .unwrap_or_default();
        // An empty day list ends the random part.
        if day.is_empty() {
            break;
        }
        daily.extend(day.into_iter().filter(has_row));
    }

    let rostered = point
        .dungeon_roster_list
        .iter()
        .flat_map(|&roster_id| roster(roster_id))
        .filter(has_row)
        .collect();
    let own = point.dungeon_ids.iter().copied().filter(has_row).collect();

    Some(PointDungeons { own, daily, rostered })
}

/// The last unlocked by `limitLevel`, else the first.
pub fn recommend(
    data: &ResourcePack,
    dungeons: &[DungeonId],
    player_level: u32,
) -> Option<DungeonId> {
    let rows = &data.dungeon().dungeons;
    let mut by_level: Vec<(u32, DungeonId)> = dungeons
        .iter()
        .filter_map(|&dungeon| Some((rows.get(dungeon)?.limit_level, dungeon)))
        .collect();
    // Stable, so equal levels keep the list order.
    by_level.sort_by_key(|&(level, _)| level);

    by_level
        .iter()
        .rev()
        .find(|&&(level, _)| level <= player_level)
        .or(by_level.first())
        .map(|&(_, dungeon)| dungeon)
}

/// `isShowInAdvHandbook` entrances in config id order: the unlocked and those to Quick Challenge.
///
/// Err: a point off the scene.
pub fn daily_entrances(
    data: &ResourcePack,
    scene_id: SceneId,
    week_day: u32,
    progress: Progress<'_>,
    unlocked: impl Fn(PointId) -> bool,
    finished: impl Fn(QuestId) -> bool,
    roster: impl Fn(u32) -> BTreeSet<DungeonId>,
) -> Result<Vec<DailyEntrance>, PointId> {
    let rows = data.dungeon().entries.iter();
    let mut listed = Vec::new();
    for row in rows.filter(|row| row.is_show_in_adv_handbook) {
        let point_id = row.dungeon_entry_id;
        let unlocked = unlocked(point_id);
        if !unlocked && row.quick_open_level == 0 {
            continue;
        }

        let mut point =
            point_dungeons(data, scene_id, point_id, week_day, &roster).ok_or(point_id)?;
        // 3.4 sends no list, so the 7.2 one skips the gate the recommendation takes.
        let dungeons = point.clone().into_list();
        let has_unlocked = |dungeon: &DungeonId| progress.has_unlocked(data, *dungeon);
        point.own.retain(has_unlocked);
        point.daily.retain(has_unlocked);

        listed.push(DailyEntrance {
            config_id: row.id,
            point_id,
            recommend: recommend(data, &point.into_list(), progress.level),
            unlocked,
            explorable: is_explorable(row, progress.level, &finished),
            dungeons,
        });
    }

    Ok(listed)
}

/// `isDefaultOpen`, else `satisfiedCond` by `condComb`.
pub fn is_explorable(
    row: &DungeonEntryRow,
    player_level: u32,
    finished: impl Fn(QuestId) -> bool,
) -> bool {
    if row.is_default_open {
        return true;
    }

    let conds = explore_conds(row);
    let holds = |cond: &DungeonEntryCond| match cond.cond_type.as_str() {
        DungeonEntryCond::LEVEL => player_level >= cond.param1,
        DungeonEntryCond::QUEST => finished(QuestId(cond.param1)),
        _ => false,
    };

    match row.cond_comb {
        LogicType::None => conds.first().is_some_and(holds),
        LogicType::Or => conds.iter().any(holds),
        LogicType::And => conds.iter().all(holds),
        _ => false,
    }
}

/// Stops at the last condition present, so trailing padding counts as absent.
fn explore_conds(row: &DungeonEntryRow) -> &[DungeonEntryCond] {
    let present = |cond: &DungeonEntryCond| !cond.cond_type.is_empty() || cond.param1 != 0;
    let used = row
        .satisfied_cond
        .iter()
        .rposition(present)
        .map_or(0, |last| last + 1);

    &row.satisfied_cond[..used]
}

/// The 3.4 entry types 1 to 6, three spelt `DUNGEN_`.
const EXPLORE_TYPES: [&str; 6] = [
    "DUNGEN_ENTRY_TYPE_AVATAR_EXP",
    "DUNGEN_ENTRY_TYPE_WEAPON_PROMOTE",
    "DUNGEN_ENTRY_TYPE_AVATAR_TALENT",
    "DUNGEN_ENTRY_TYPE_RELIQUARY",
    "DUNGEN_ENTRY_TYPE_SCOIN",
    "DUNGEON_ENTRY_TYPE_OBSCURAE",
];

/// An entrance that turned explorable, as the notify's ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToBeExplored {
    pub config_id: u32,
    pub point_id: PointId,
}

/// The explore entrances `explorable` refuses.
pub fn unexplorable(
    data: &ResourcePack,
    scene_id: SceneId,
    explorable: impl Fn(&DungeonEntryRow) -> bool,
) -> BTreeSet<PointId> {
    explore_entrances(data, scene_id)
        .filter(|row| !explorable(row))
        .map(|row| row.dungeon_entry_id)
        .collect()
}

/// The held entrances of the scene `explorable` now passes.
pub fn newly_explorable(
    data: &ResourcePack,
    scene_id: SceneId,
    held: &BTreeSet<PointId>,
    explorable: impl Fn(&DungeonEntryRow) -> bool,
) -> Vec<ToBeExplored> {
    explore_entrances(data, scene_id)
        .filter(|row| held.contains(&row.dungeon_entry_id) && explorable(row))
        .map(|row| ToBeExplored { config_id: row.id, point_id: row.dungeon_entry_id })
        .collect()
}

/// The login's other set: the explore entrances `explorable` passes, still locked.
pub fn to_be_explored_at_login(
    data: &ResourcePack,
    scene_id: SceneId,
    explorable: impl Fn(&DungeonEntryRow) -> bool,
    unlocked: impl Fn(PointId) -> bool,
) -> BTreeSet<PointId> {
    explore_entrances(data, scene_id)
        .filter(|row| explorable(row) && !unlocked(row.dungeon_entry_id))
        .map(|row| row.dungeon_entry_id)
        .collect()
}

/// The `DungeonEntryCond` the explore condition request answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExploreHint {
    Unnamed,
    Level(u32),
    Quest,
    /// `DUNGEON_ENTRY_BLOCK_REASON_MULIPLE`.
    Several,
}

/// None: no condition left under `LOGIC_NONE`, or a comb past `LOGIC_OR`.
pub fn explore_hint(row: &DungeonEntryRow) -> Option<ExploreHint> {
    let conds = explore_conds(row);
    match row.cond_comb {
        LogicType::None => conds.first().map(first_hint),
        LogicType::Or => {
            let level = conds
                .iter()
                .find(|cond| cond.cond_type == DungeonEntryCond::LEVEL);
            Some(level.map_or(ExploreHint::Unnamed, |cond| ExploreHint::Level(cond.param1)))
        }
        LogicType::And => Some(ExploreHint::Several),
        _ => None,
    }
}

/// A quest is named without its id here, unlike a level.
fn first_hint(cond: &DungeonEntryCond) -> ExploreHint {
    match cond.cond_type.as_str() {
        DungeonEntryCond::LEVEL => ExploreHint::Level(cond.param1),
        DungeonEntryCond::QUEST => ExploreHint::Quest,
        _ => ExploreHint::Unnamed,
    }
}

fn explore_entrances(
    data: &ResourcePack,
    scene_id: SceneId,
) -> impl Iterator<Item = &DungeonEntryRow> {
    let explore_type = |row: &DungeonEntryRow| EXPLORE_TYPES.contains(&row.entry_type.as_str());
    data.dungeon()
        .entries
        .iter()
        .filter(move |row| row.scene_id == scene_id && explore_type(row))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use open_shen_resources::{
        DailyDungeonRow, DungeonEntryRow, DungeonRow, DungeonTables, QuestContent, QuestTables,
        ScenePoint, ScenePoints, SceneTables, SubQuestRow, Table, TypeName,
    };

    use super::*;

    const SCENE: SceneId = SceneId(3);
    const ENTRANCE: PointId = PointId(42);
    const WAYPOINT: PointId = PointId(7);
    const DAILY_DOMAIN: PointId = PointId(131);
    /// Lists rosters 1 and 2 after the daily part.
    const TRIAL: PointId = PointId(271);
    const MONDAY: u32 = 1;
    /// No `DungeonExcelConfigData` row.
    const MISSING: DungeonId = DungeonId(9999);

    fn pack(levels: &[(u32, u32)], listed: &[u32]) -> ResourcePack {
        daily_pack(levels, listed, &[], Vec::new(), Vec::new())
    }

    fn daily_pack(
        levels: &[(u32, u32)],
        listed: &[u32],
        random: &[u32],
        dailies: Vec<DailyDungeonRow>,
        entries: Vec<DungeonEntryRow>,
    ) -> ResourcePack {
        let rows = levels
            .iter()
            .map(|&(id, limit_level)| DungeonRow {
                id: DungeonId(id),
                limit_level,
                ..DungeonRow::default()
            })
            .collect();
        rows_pack(rows, listed, random, dailies, entries)
    }

    fn rows_pack(
        rows: Vec<DungeonRow>,
        listed: &[u32],
        random: &[u32],
        dailies: Vec<DailyDungeonRow>,
        entries: Vec<DungeonEntryRow>,
    ) -> ResourcePack {
        let entrance = ScenePoint {
            kind: ScenePointKind::DungeonEntry,
            dungeon_ids: ids(listed),
            ..ScenePoint::default()
        };

        let daily_domain = ScenePoint {
            kind: ScenePointKind::DungeonEntry,
            dungeon_ids: ids(listed),
            dungeon_random_list: random.to_vec(),
            ..ScenePoint::default()
        };

        let waypoint = ScenePoint {
            kind: ScenePointKind::SceneTransPoint,
            dungeon_ids: vec![DungeonId(5008)],
            ..ScenePoint::default()
        };

        let trial = ScenePoint {
            kind: ScenePointKind::DungeonEntry,
            dungeon_ids: ids(listed),
            dungeon_random_list: random.to_vec(),
            dungeon_roster_list: vec![1, 2],
            ..ScenePoint::default()
        };

        let points = ScenePoints {
            points: [
                (ENTRANCE, entrance),
                (WAYPOINT, waypoint),
                (DAILY_DOMAIN, daily_domain),
                (TRIAL, trial),
            ]
            .into(),
        };

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("DungeonExcelConfigData.json", rows).unwrap(),
            dailies: Table::from_rows("DailyDungeonConfigData.json", dailies).unwrap(),
            entries: Table::from_rows("DungeonEntryExcelConfigData.json", entries).unwrap(),
            ..DungeonTables::default()
        });

        pack.set_scene(SceneTables {
            points: HashMap::from([(SCENE, points)]),
            ..SceneTables::default()
        });

        pack.set_quest(QuestTables::new(
            Table::default(),
            Table::default(),
            Table::default(),
            Table::default(),
        ));

        pack
    }

    fn monday(id: u32, dungeons: &[u32]) -> DailyDungeonRow {
        DailyDungeonRow {
            id,
            monday: ids(dungeons),
            ..DailyDungeonRow::default()
        }
    }

    /// The Valley of Remembrance levels: 5008 to 5012 unlock at 25, 30, 35, 40 and 45.
    fn valley() -> ResourcePack {
        let levels = [(5008, 25), (5009, 30), (5010, 35), (5011, 40), (5012, 45)];
        pack(&levels, &[5008, 5009, 5010, 5011, 5012])
    }

    /// Daily domain lists 1, 2 and 3 on Monday, unlocking at 1, 30 and 40, none on the entrance.
    fn handbook(entries: Vec<DungeonEntryRow>) -> ResourcePack {
        let levels = [(1, 1), (2, 30), (3, 40)];
        daily_pack(&levels, &[], &[17], vec![monday(17, &[3, 1, 2])], entries)
    }

    fn entrance(id: u32, point_id: PointId, is_show_in_adv_handbook: bool) -> DungeonEntryRow {
        DungeonEntryRow {
            id,
            dungeon_entry_id: point_id,
            scene_id: SCENE,
            is_show_in_adv_handbook,
            ..DungeonEntryRow::default()
        }
    }

    /// Valley rows 5008 and 5009, quest dungeons 1001 and 1002, and 1003 has no row.
    fn quest_pack(listed: &[u32], subs: Vec<SubQuestRow>) -> ResourcePack {
        let data = pack(&[(5008, 25), (5009, 30), (1001, 1), (1002, 1)], listed);
        with_quests(data, subs)
    }

    fn with_quests(mut data: ResourcePack, subs: Vec<SubQuestRow>) -> ResourcePack {
        let subs = Table::from_rows("quests", subs).unwrap();
        data.set_quest(QuestTables::new(
            Table::default(),
            subs,
            Table::default(),
            Table::default(),
        ));

        data
    }

    fn enter_dungeon(quest: u32, dungeon: u32, point_id: PointId, scene: &str) -> SubQuestRow {
        SubQuestRow {
            id: QuestId(quest),
            finish_cond: vec![QuestContent {
                kind: TypeName::Known(QuestContentType::EnterDungeon),
                params: vec![i64::from(dungeon), i64::from(point_id.0)],
                param_str: scene.into(),
                ..QuestContent::default()
            }],
            ..SubQuestRow::default()
        }
    }

    fn started(times: &[(u32, u32)]) -> impl Fn(QuestId) -> Option<u32> {
        let times: HashMap<QuestId, u32> = times
            .iter()
            .map(|&(quest, time)| (QuestId(quest), time))
            .collect();
        move |quest| times.get(&quest).copied()
    }

    fn everywhere(_: PointId) -> bool {
        true
    }

    fn closed(_: u32) -> BTreeSet<DungeonId> {
        BTreeSet::new()
    }

    fn nothing_finished(_: QuestId) -> bool {
        false
    }

    /// Each roster's open pool.
    ///
    /// A roster not named is closed.
    fn open(pools: &[(u32, &[u32])]) -> impl Fn(u32) -> BTreeSet<DungeonId> {
        let pools: HashMap<u32, BTreeSet<DungeonId>> = pools
            .iter()
            .map(|&(roster, dungeons)| (roster, ids(dungeons).into_iter().collect()))
            .collect();
        move |roster| pools.get(&roster).cloned().unwrap_or_default()
    }

    fn ids(ids: &[u32]) -> Vec<DungeonId> {
        ids.iter().copied().map(DungeonId).collect()
    }

    const NOTHING_PASSED: &BTreeSet<DungeonId> = &BTreeSet::new();

    fn fresh(level: u32) -> Progress<'static> {
        Progress { level, passed: NOTHING_PASSED }
    }

    /// 5008 and 5009 (needs 5008), Monday's 1 and 2 (needs 1), roster dungeon 4 (needs 5009).
    fn prev_gated() -> ResourcePack {
        let row = |id, limit_level, prev| DungeonRow {
            id: DungeonId(id),
            limit_level,
            prev_dungeon_id: DungeonId(prev),
            ..DungeonRow::default()
        };

        let rows = vec![
            row(5008, 25, 0),
            row(5009, 35, 5008),
            row(1, 1, 0),
            row(2, 30, 1),
            row(4, 1, 5009),
        ];
        let dailies = vec![monday(17, &[1, 2])];
        let entries = vec![entrance(11, DAILY_DOMAIN, true)];

        rows_pack(rows, &[5008, 5009], &[17], dailies, entries)
    }

    fn panel(data: &ResourcePack, passed: &[u32]) -> EntranceList {
        let passed = ids(passed).into_iter().collect();
        let progress = Progress { level: 60, passed: &passed };

        entrance_list(
            data,
            SCENE,
            TRIAL,
            MONDAY,
            progress,
            started(&[]),
            open(&[(1, &[4])]),
        )
        .unwrap()
    }

    fn handbook_row(data: &ResourcePack, passed: &[u32]) -> DailyEntrance {
        let passed = ids(passed).into_iter().collect();
        let progress = Progress { level: 60, passed: &passed };
        let listed = daily_entrances(
            data,
            SCENE,
            MONDAY,
            progress,
            everywhere,
            nothing_finished,
            closed,
        );

        listed.unwrap().remove(0)
    }

    #[test]
    fn an_entrance_hides_a_dungeon_until_its_previous_one_is_passed() {
        let data = prev_gated();

        let before = panel(&data, &[]);
        let after = panel(&data, &[5008]);

        assert_eq!(before.dungeons, ids(&[5008, 1, 2, 4]));
        assert_eq!(before.recommend, Some(DungeonId(2)));
        assert_eq!(after.dungeons, ids(&[5008, 5009, 1, 2, 4]));
        assert_eq!(after.recommend, Some(DungeonId(5009)));
    }

    #[test]
    fn the_handbook_recommends_past_gated_dungeons_but_lists_them_all() {
        let data = prev_gated();

        let before = handbook_row(&data, &[]);
        let after = handbook_row(&data, &[5008, 1]);

        assert_eq!(before.dungeons, ids(&[5008, 5009, 1, 2]));
        assert_eq!(before.recommend, Some(DungeonId(5008)));
        assert_eq!(after.recommend, Some(DungeonId(5009)));
    }

    #[test]
    fn a_gated_dungeon_is_still_admitted() {
        let data = prev_gated();

        assert!(admits(&data, DAILY_DOMAIN, 5009, &[]));
    }

    #[test]
    fn an_entrance_lists_its_dungeons_in_order_without_those_lacking_a_row() {
        let data = pack(&[(5010, 35), (5008, 25)], &[5010, MISSING.0, 5008]);

        let listed = dungeons_at(&data, SCENE, ENTRANCE, MONDAY, closed);

        assert_eq!(listed, Some(ids(&[5010, 5008])));
    }

    #[test]
    fn a_daily_domain_lists_the_days_dungeons_after_its_own_in_id_order() {
        let levels = [(5010, 35), (1, 1), (2, 1), (3, 1)];
        let dailies = vec![monday(17, &[3, 1, 3]), monday(18, &[2, MISSING.0])];
        let data = daily_pack(&levels, &[5010], &[17, 18], dailies, Vec::new());

        let listed = dungeons_at(&data, SCENE, DAILY_DOMAIN, MONDAY, closed);

        assert_eq!(listed, Some(ids(&[5010, 1, 3, 2])));
        assert_eq!(
            dungeons_at(&data, SCENE, DAILY_DOMAIN, 2, closed),
            Some(ids(&[5010]))
        );
    }

    #[test]
    fn the_daily_part_ends_at_a_random_id_without_a_row_or_a_dungeon_that_day() {
        let levels = [(1, 1), (2, 1), (3, 1)];
        let dailies = || vec![monday(17, &[1]), monday(18, &[]), monday(19, &[3])];
        let missing_row = daily_pack(&levels, &[], &[17, 404, 19], dailies(), Vec::new());
        let empty_day = daily_pack(&levels, &[], &[17, 18, 19], dailies(), Vec::new());

        assert_eq!(
            dungeons_at(&missing_row, SCENE, DAILY_DOMAIN, MONDAY, closed),
            Some(ids(&[1]))
        );
        assert_eq!(
            dungeons_at(&empty_day, SCENE, DAILY_DOMAIN, MONDAY, closed),
            Some(ids(&[1]))
        );
    }

    #[test]
    fn only_an_entrance_point_lists_dungeons() {
        let data = valley();

        assert_eq!(dungeons_at(&data, SCENE, WAYPOINT, MONDAY, closed), None);
        assert_eq!(
            dungeons_at(&data, SCENE, PointId(404), MONDAY, closed),
            None
        );
        assert_eq!(
            dungeons_at(&data, SceneId(5), ENTRANCE, MONDAY, closed),
            None
        );
    }

    #[test]
    fn the_recommendation_is_the_highest_dungeon_the_level_unlocks() {
        let data = valley();
        let listed = ids(&[5008, 5009, 5010, 5011, 5012]);

        assert_eq!(recommend(&data, &listed, 40), Some(DungeonId(5011)));
        assert_eq!(recommend(&data, &listed, 42), Some(DungeonId(5011)));
        assert_eq!(recommend(&data, &listed, 60), Some(DungeonId(5012)));
    }

    #[test]
    fn below_every_unlock_level_the_lowest_dungeon_is_recommended() {
        let data = valley();
        let listed = ids(&[5010, 5009, 5008]);

        assert_eq!(recommend(&data, &listed, 1), Some(DungeonId(5008)));
    }

    #[test]
    fn among_equal_levels_the_last_listed_is_recommended_and_the_first_when_locked() {
        let data = pack(&[(1, 20), (2, 20), (3, 30), (4, 30)], &[]);
        let listed = ids(&[2, 1, 4, 3]);

        assert_eq!(recommend(&data, &listed, 25), Some(DungeonId(1)));
        assert_eq!(recommend(&data, &listed, 30), Some(DungeonId(3)));
        assert_eq!(recommend(&data, &listed, 10), Some(DungeonId(2)));
    }

    #[test]
    fn an_empty_list_recommends_nothing() {
        assert_eq!(recommend(&valley(), &[], 60), None);
    }

    #[test]
    fn only_the_handbook_entrances_are_listed_in_config_id_order() {
        let data = handbook(vec![
            entrance(11, DAILY_DOMAIN, true),
            entrance(6, ENTRANCE, false),
            entrance(2, ENTRANCE, true),
        ]);

        let listed = daily_entrances(
            &data,
            SCENE,
            MONDAY,
            fresh(35),
            everywhere,
            nothing_finished,
            closed,
        )
        .unwrap();

        let points: Vec<(u32, PointId)> = listed
            .iter()
            .map(|daily| (daily.config_id, daily.point_id))
            .collect();
        assert_eq!(points, [(2, ENTRANCE), (11, DAILY_DOMAIN)]);
    }

    #[test]
    fn an_entrance_the_player_has_not_unlocked_is_left_out() {
        let data = handbook(vec![
            entrance(2, ENTRANCE, true),
            entrance(11, DAILY_DOMAIN, true),
        ]);

        let listed = daily_entrances(
            &data,
            SCENE,
            MONDAY,
            fresh(35),
            |point| point == DAILY_DOMAIN,
            nothing_finished,
            closed,
        );

        let configs: Vec<u32> = listed
            .unwrap()
            .iter()
            .map(|daily| daily.config_id)
            .collect();
        assert_eq!(configs, [11]);
    }

    #[test]
    fn a_locked_entrance_with_a_quick_challenge_is_listed_as_locked() {
        let quick = DungeonEntryRow {
            quick_open_level: 40,
            ..entrance(2, ENTRANCE, true)
        };
        let data = handbook(vec![quick, entrance(11, DAILY_DOMAIN, true)]);

        let listed = daily_entrances(
            &data,
            SCENE,
            MONDAY,
            fresh(35),
            |point| point == DAILY_DOMAIN,
            nothing_finished,
            closed,
        );

        let locks: Vec<(u32, bool)> = listed
            .unwrap()
            .iter()
            .map(|daily| (daily.config_id, daily.unlocked))
            .collect();
        assert_eq!(locks, [(2, false), (11, true)]);
    }

    #[test]
    fn each_entrance_recommends_from_the_days_dungeons_by_the_players_level() {
        let data = handbook(vec![
            entrance(2, ENTRANCE, true),
            entrance(11, DAILY_DOMAIN, true),
        ]);
        let recommended = |week_day, level| {
            daily_entrances(
                &data,
                SCENE,
                week_day,
                fresh(level),
                everywhere,
                nothing_finished,
                closed,
            )
            .unwrap()
            .iter()
            .map(|daily| daily.recommend)
            .collect::<Vec<_>>()
        };

        assert_eq!(recommended(MONDAY, 35), [None, Some(DungeonId(2))]);
        assert_eq!(recommended(MONDAY, 50), [None, Some(DungeonId(3))]);
        assert_eq!(recommended(2, 50), [None, None]);
    }

    #[test]
    fn each_entrance_lists_the_days_dungeons_for_its_reward_previews() {
        let data = handbook(vec![
            entrance(2, ENTRANCE, true),
            entrance(11, DAILY_DOMAIN, true),
        ]);
        let listed = |week_day| {
            daily_entrances(
                &data,
                SCENE,
                week_day,
                fresh(35),
                everywhere,
                nothing_finished,
                closed,
            )
            .unwrap()
            .into_iter()
            .map(|daily| daily.dungeons)
            .collect::<Vec<_>>()
        };

        let monday = vec![DungeonId(1), DungeonId(2), DungeonId(3)];
        assert_eq!(listed(MONDAY), [Vec::new(), monday]);
        assert_eq!(listed(2), [Vec::<DungeonId>::new(), Vec::new()]);
    }

    #[test]
    fn an_unlocked_entrance_that_is_no_entrance_point_of_the_scene_is_an_error() {
        let data = handbook(vec![
            entrance(11, DAILY_DOMAIN, true),
            entrance(12, WAYPOINT, true),
            entrance(13, PointId(404), true),
        ]);
        let not_404 = |point| point != PointId(404);

        assert_eq!(
            daily_entrances(
                &data,
                SCENE,
                MONDAY,
                fresh(35),
                everywhere,
                nothing_finished,
                closed
            ),
            Err(WAYPOINT)
        );
        assert_eq!(
            daily_entrances(
                &data,
                SceneId(5),
                MONDAY,
                fresh(35),
                not_404,
                nothing_finished,
                closed
            ),
            Err(DAILY_DOMAIN)
        );
    }

    #[test]
    fn a_locked_entrance_is_skipped_before_its_point_is_looked_up() {
        let data = handbook(vec![
            entrance(11, DAILY_DOMAIN, true),
            entrance(13, PointId(404), true),
        ]);

        let listed = daily_entrances(
            &data,
            SCENE,
            MONDAY,
            fresh(35),
            |point| point != PointId(404),
            nothing_finished,
            closed,
        );

        assert_eq!(
            listed,
            Ok(vec![DailyEntrance {
                config_id: 11,
                point_id: DAILY_DOMAIN,
                recommend: Some(DungeonId(2)),
                unlocked: true,
                explorable: false,
                dungeons: vec![DungeonId(1), DungeonId(2), DungeonId(3)],
            }])
        );
    }

    fn cond(cond_type: &str, param1: u32) -> DungeonEntryCond {
        DungeonEntryCond { cond_type: cond_type.to_owned(), param1 }
    }

    /// Level 10 or quest 35802, as every 7.2 domain row asks.
    fn domain_row(cond_comb: LogicType, satisfied_cond: Vec<DungeonEntryCond>) -> DungeonEntryRow {
        DungeonEntryRow {
            cond_comb,
            satisfied_cond,
            ..DungeonEntryRow::default()
        }
    }

    fn level_or_quest() -> Vec<DungeonEntryCond> {
        vec![
            cond(DungeonEntryCond::LEVEL, 10),
            cond(DungeonEntryCond::QUEST, 35802),
        ]
    }

    fn finished_35802(quest: QuestId) -> bool {
        quest == QuestId(35802)
    }

    #[test]
    fn a_default_open_entrance_is_explorable_with_only_padding() {
        let row = DungeonEntryRow {
            is_default_open: true,
            satisfied_cond: vec![DungeonEntryCond::default(), DungeonEntryCond::default()],
            ..DungeonEntryRow::default()
        };

        assert!(is_explorable(&row, 1, nothing_finished));
    }

    #[test]
    fn an_or_entrance_is_explorable_at_its_level_or_after_its_quest() {
        let row = domain_row(LogicType::Or, level_or_quest());

        assert!(!is_explorable(&row, 9, nothing_finished));
        assert!(is_explorable(&row, 10, nothing_finished));
        assert!(is_explorable(&row, 9, finished_35802));
    }

    #[test]
    fn an_and_entrance_needs_every_condition_but_not_its_trailing_padding() {
        let mut conds = level_or_quest();
        conds.push(DungeonEntryCond::default());
        let row = domain_row(LogicType::And, conds);

        assert!(!is_explorable(&row, 10, nothing_finished));
        assert!(!is_explorable(&row, 9, finished_35802));
        assert!(is_explorable(&row, 10, finished_35802));
    }

    #[test]
    fn without_a_comb_only_the_first_condition_counts_and_none_never_holds() {
        let first_only = domain_row(LogicType::None, level_or_quest());
        let empty = domain_row(LogicType::None, vec![DungeonEntryCond::default()]);
        let empty_or = domain_row(LogicType::Or, Vec::new());

        assert!(is_explorable(&first_only, 10, nothing_finished));
        assert!(!is_explorable(&first_only, 9, finished_35802));
        assert!(!is_explorable(&empty, 60, finished_35802));
        assert!(!is_explorable(&empty_or, 60, finished_35802));
    }

    #[test]
    fn an_unknown_condition_type_or_comb_never_holds() {
        let unknown_cond = domain_row(LogicType::Or, vec![cond("DUNGEON_ENTRY_CONDITION_X", 1)]);
        let unknown_comb = domain_row(LogicType::AOrEtcAnd, level_or_quest());

        assert!(!is_explorable(&unknown_cond, 60, finished_35802));
        assert!(!is_explorable(&unknown_comb, 60, finished_35802));
    }

    #[test]
    fn each_listed_entrance_carries_whether_it_is_explorable() {
        let mut gated = entrance(2, ENTRANCE, true);
        gated.cond_comb = LogicType::Or;
        gated.satisfied_cond = level_or_quest();
        let mut open = entrance(11, DAILY_DOMAIN, true);
        open.is_default_open = true;
        let data = handbook(vec![gated, open]);
        let explorable = |level| {
            daily_entrances(
                &data,
                SCENE,
                MONDAY,
                fresh(level),
                everywhere,
                nothing_finished,
                closed,
            )
            .unwrap()
            .iter()
            .map(|daily| daily.explorable)
            .collect::<Vec<_>>()
        };

        assert_eq!(explorable(9), [false, true]);
        assert_eq!(explorable(10), [true, true]);
    }

    fn gated(id: u32, point: PointId, entry_type: &str) -> DungeonEntryRow {
        DungeonEntryRow {
            entry_type: entry_type.to_owned(),
            cond_comb: LogicType::Or,
            satisfied_cond: level_or_quest(),
            ..entrance(id, point, true)
        }
    }

    /// An explore entrance at ENTRANCE and DAILY_DOMAIN, the rest never held.
    fn explore_pack() -> ResourcePack {
        let weapons = gated(2, ENTRANCE, "DUNGEN_ENTRY_TYPE_WEAPON_PROMOTE");
        let normal = gated(3, WAYPOINT, "DUNGEON_ENTRY_TYPE_NORMAL");
        let elsewhere = DungeonEntryRow {
            scene_id: SceneId(5),
            ..gated(4, TRIAL, "DUNGEN_ENTRY_TYPE_RELIQUARY")
        };

        let default_open = DungeonEntryRow {
            is_default_open: true,
            ..gated(5, PointId(48), "DUNGEN_ENTRY_TYPE_RELIQUARY")
        };

        let obscurae = DungeonEntryRow {
            cond_comb: LogicType::None,
            satisfied_cond: vec![cond(DungeonEntryCond::LEVEL, 20)],
            ..gated(1001, DAILY_DOMAIN, "DUNGEON_ENTRY_TYPE_OBSCURAE")
        };

        handbook(vec![weapons, normal, elsewhere, default_open, obscurae])
    }

    fn at(level: u32) -> impl Fn(&DungeonEntryRow) -> bool {
        move |row| is_explorable(row, level, nothing_finished)
    }

    #[test]
    fn only_the_scenes_explore_entrances_short_of_their_conditions_are_unexplorable() {
        let data = explore_pack();

        let below_both = unexplorable(&data, SCENE, at(9));
        let between = unexplorable(&data, SCENE, at(10));
        let above_both = unexplorable(&data, SCENE, at(20));

        assert_eq!(below_both, BTreeSet::from([ENTRANCE, DAILY_DOMAIN]));
        assert_eq!(between, BTreeSet::from([DAILY_DOMAIN]));
        assert!(above_both.is_empty());
    }

    #[test]
    fn a_held_entrance_the_change_opened_is_to_be_explored_with_its_config_id() {
        let data = explore_pack();
        let held = BTreeSet::from([ENTRANCE, DAILY_DOMAIN]);

        let reached = newly_explorable(&data, SCENE, &held, at(10));
        let both = newly_explorable(&data, SCENE, &held, at(20));

        let weapons = ToBeExplored { config_id: 2, point_id: ENTRANCE };
        let obscurae = ToBeExplored { config_id: 1001, point_id: DAILY_DOMAIN };
        assert_eq!(reached, [weapons]);
        assert_eq!(both, [weapons, obscurae]);
    }

    #[test]
    fn an_entrance_not_held_is_never_to_be_explored() {
        let data = explore_pack();
        let held = BTreeSet::from([DAILY_DOMAIN, WAYPOINT]);

        let reached = newly_explorable(&data, SCENE, &held, at(10));

        assert!(reached.is_empty());
    }

    #[test]
    fn only_the_scenes_explorable_explore_entrances_still_locked_are_to_be_explored() {
        let data = explore_pack();
        let default_open = PointId(48);
        let locked = |_| false;

        let at_10 = to_be_explored_at_login(&data, SCENE, at(10), locked);
        let at_20 = to_be_explored_at_login(&data, SCENE, at(20), locked);
        let unlocked = to_be_explored_at_login(&data, SCENE, at(20), |point| point != ENTRANCE);

        assert_eq!(at_10, BTreeSet::from([ENTRANCE, default_open]));
        assert_eq!(
            at_20,
            BTreeSet::from([ENTRANCE, default_open, DAILY_DOMAIN])
        );
        assert_eq!(unlocked, BTreeSet::from([ENTRANCE]));
    }

    #[test]
    fn an_or_entrance_hints_its_first_level_condition_or_nothing() {
        let quest_first = domain_row(LogicType::Or, level_or_quest().into_iter().rev().collect());
        let quest_only = domain_row(LogicType::Or, vec![cond(DungeonEntryCond::QUEST, 35802)]);
        let empty = domain_row(LogicType::Or, Vec::new());

        assert_eq!(explore_hint(&quest_first), Some(ExploreHint::Level(10)));
        assert_eq!(explore_hint(&quest_only), Some(ExploreHint::Unnamed));
        assert_eq!(explore_hint(&empty), Some(ExploreHint::Unnamed));
    }

    #[test]
    fn an_and_entrance_hints_several_conditions() {
        let row = domain_row(LogicType::And, level_or_quest());

        assert_eq!(explore_hint(&row), Some(ExploreHint::Several));
    }

    #[test]
    fn without_a_comb_the_first_condition_is_hinted_and_padding_alone_fails() {
        let level = domain_row(LogicType::None, level_or_quest());
        let quest = domain_row(LogicType::None, vec![cond(DungeonEntryCond::QUEST, 35802)]);
        let unknown = domain_row(LogicType::None, vec![cond("DUNGEON_ENTRY_CONDITION_X", 1)]);
        let padding = domain_row(LogicType::None, vec![DungeonEntryCond::default()]);

        assert_eq!(explore_hint(&level), Some(ExploreHint::Level(10)));
        assert_eq!(explore_hint(&quest), Some(ExploreHint::Quest));
        assert_eq!(explore_hint(&unknown), Some(ExploreHint::Unnamed));
        assert_eq!(explore_hint(&padding), None);
    }

    #[test]
    fn a_comb_past_or_hints_nothing() {
        let row = domain_row(LogicType::AOrEtcAnd, level_or_quest());

        assert_eq!(explore_hint(&row), None);
    }

    #[test]
    fn a_live_quest_dungeon_comes_first_and_is_recommended() {
        let data = quest_pack(
            &[5008, 5009],
            vec![enter_dungeon(30602, 1001, ENTRANCE, "3")],
        );

        let list = entrance_list(
            &data,
            SCENE,
            ENTRANCE,
            MONDAY,
            fresh(60),
            started(&[(30602, 100)]),
            closed,
        );

        let expected = EntranceList {
            dungeons: ids(&[1001, 5008, 5009]),
            recommend: Some(DungeonId(1001)),
        };

        assert_eq!(list, Some(expected));
    }

    #[test]
    fn quest_dungeons_go_by_start_time_then_id_even_without_a_row() {
        let subs = vec![
            enter_dungeon(1, 1002, ENTRANCE, "3"),
            enter_dungeon(2, 1001, ENTRANCE, "3"),
            enter_dungeon(3, 1003, ENTRANCE, "3"),
        ];
        let data = quest_pack(&[5008], subs);

        let list = entrance_list(
            &data,
            SCENE,
            ENTRANCE,
            MONDAY,
            fresh(60),
            started(&[(1, 100), (2, 100), (3, 50)]),
            closed,
        );

        let list = list.unwrap();
        assert_eq!(list.dungeons, ids(&[1003, 1001, 1002, 5008]));
        assert_eq!(list.recommend, Some(DungeonId(1003)));
    }

    #[test]
    fn a_dungeon_takes_the_start_time_of_its_first_live_quest() {
        let subs = vec![
            enter_dungeon(1, 1001, ENTRANCE, "3"),
            enter_dungeon(2, 1001, ENTRANCE, "3"),
            enter_dungeon(3, 1002, ENTRANCE, "3"),
        ];
        let data = quest_pack(&[], subs);

        let list = entrance_list(
            &data,
            SCENE,
            ENTRANCE,
            MONDAY,
            fresh(60),
            started(&[(1, 90), (2, 10), (3, 50)]),
            closed,
        );

        assert_eq!(list.unwrap().dungeons, ids(&[1002, 1001]));
    }

    #[test]
    fn without_a_live_quest_the_point_lists_its_own_and_recommends_by_level() {
        let data = quest_pack(
            &[5008, 5009],
            vec![enter_dungeon(30602, 1001, ENTRANCE, "3")],
        );

        let list = entrance_list(
            &data,
            SCENE,
            ENTRANCE,
            MONDAY,
            fresh(30),
            started(&[]),
            closed,
        );

        let expected = EntranceList {
            dungeons: ids(&[5008, 5009]),
            recommend: Some(DungeonId(5009)),
        };

        assert_eq!(list, Some(expected));
    }

    #[test]
    fn a_point_dungeon_a_live_quest_names_is_listed_once() {
        let data = quest_pack(
            &[5008, 1001],
            vec![enter_dungeon(30602, 1001, ENTRANCE, "3")],
        );

        let list = entrance_list(
            &data,
            SCENE,
            ENTRANCE,
            MONDAY,
            fresh(60),
            started(&[(30602, 1)]),
            closed,
        );

        assert_eq!(list.unwrap().dungeons, ids(&[1001, 5008]));
    }

    #[test]
    fn a_live_quests_daily_domain_stays_in_the_daily_part() {
        let dailies = vec![monday(17, &[1])];
        let data = daily_pack(&[(5010, 35), (1, 1)], &[5010], &[17], dailies, Vec::new());
        let data = with_quests(data, vec![enter_dungeon(1, 1, DAILY_DOMAIN, "3")]);

        let list = entrance_list(
            &data,
            SCENE,
            DAILY_DOMAIN,
            MONDAY,
            fresh(60),
            started(&[(1, 5)]),
            closed,
        );

        let expected = EntranceList {
            dungeons: ids(&[1, 5010, 1]),
            recommend: Some(DungeonId(1)),
        };

        assert_eq!(list, Some(expected));
    }

    #[test]
    fn a_live_quest_lists_nothing_off_an_entrance() {
        let data = quest_pack(&[5008], vec![enter_dungeon(1, 1001, WAYPOINT, "3")]);

        let list = entrance_list(
            &data,
            SCENE,
            WAYPOINT,
            MONDAY,
            fresh(60),
            started(&[(1, 1)]),
            closed,
        );

        assert_eq!(list, None);
    }

    #[test]
    fn a_quest_names_the_point_in_its_scene_or_in_any_scene() {
        let subs = vec![
            enter_dungeon(1, 1001, ENTRANCE, "3"),
            enter_dungeon(2, 1002, ENTRANCE, ""),
            enter_dungeon(3, 1003, ENTRANCE, "5"),
            enter_dungeon(4, 1004, ENTRANCE, "three"),
            enter_dungeon(5, 1005, WAYPOINT, "3"),
            enter_dungeon(6, 1006, PointId(0), "3"),
        ];
        let data = quest_pack(&[], subs);

        let quests = quest_dungeons(&data, SCENE, ENTRANCE);
        let pointless = quest_dungeons(&data, SCENE, PointId(0));

        let expected = BTreeMap::from([
            (DungeonId(1001), vec![QuestId(1)]),
            (DungeonId(1002), vec![QuestId(2)]),
        ]);
        assert_eq!(quests, expected);
        assert_eq!(pointless, BTreeMap::new());
    }

    fn admits(data: &ResourcePack, point_id: PointId, dungeon: u32, live: &[(u32, u32)]) -> bool {
        dungeon_exists(
            data,
            SCENE,
            point_id,
            DungeonId(dungeon),
            MONDAY,
            started(live),
            closed,
        )
    }

    #[test]
    fn an_entrance_admits_only_the_dungeons_it_lists_with_a_row() {
        let data = pack(&[(5008, 25)], &[5008, MISSING.0]);

        assert!(admits(&data, ENTRANCE, 5008, &[]));
        assert!(!admits(&data, ENTRANCE, 5009, &[]));
        assert!(!admits(&data, ENTRANCE, MISSING.0, &[]));
    }

    #[test]
    fn a_daily_domain_admits_the_days_dungeons_only_on_that_day() {
        let data = handbook(Vec::new());
        let tuesday = dungeon_exists(
            &data,
            SCENE,
            DAILY_DOMAIN,
            DungeonId(3),
            2,
            started(&[]),
            closed,
        );
        assert!(admits(&data, DAILY_DOMAIN, 3, &[]));
        assert!(!tuesday);
    }

    #[test]
    fn a_live_quests_dungeon_is_admitted_at_its_point_even_unlisted() {
        let subs = vec![
            enter_dungeon(1, 1003, ENTRANCE, "3"),
            enter_dungeon(2, 1002, WAYPOINT, "3"),
        ];
        let data = quest_pack(&[5008], subs);
        let live = [(1, 100), (2, 100)];

        assert!(admits(&data, ENTRANCE, 1003, &live));
        assert!(admits(&data, WAYPOINT, 1002, &live));
        assert!(!admits(&data, ENTRANCE, 1003, &[]));
        assert!(!admits(&data, ENTRANCE, 1002, &live));
    }

    #[test]
    fn nothing_is_admitted_off_an_entrance_at_point_zero_or_in_another_scene() {
        let data = valley();
        let elsewhere = dungeon_exists(
            &data,
            SceneId(5),
            ENTRANCE,
            DungeonId(5008),
            1,
            started(&[]),
            closed,
        );

        assert!(!admits(&data, WAYPOINT, 5008, &[]));
        assert!(!admits(&data, PointId(0), 5008, &[]));
        assert!(!elsewhere);
    }

    #[test]
    fn a_trial_lists_its_rosters_open_dungeons_ascending_after_the_daily_part() {
        let levels = [(5010, 35), (3, 1), (110, 1), (111, 1), (112, 1)];
        let dailies = vec![monday(17, &[3])];
        let data = daily_pack(&levels, &[5010], &[17], dailies, Vec::new());
        let roster = open(&[(1, &[112, 110]), (2, &[111, 110, MISSING.0])]);

        let listed = dungeons_at(&data, SCENE, TRIAL, MONDAY, roster);

        assert_eq!(listed, Some(ids(&[5010, 3, 110, 111, 112])));
    }

    #[test]
    fn the_roster_part_follows_a_failed_daily_part_and_a_closed_roster_lists_nothing() {
        let data = daily_pack(&[(110, 1)], &[], &[404], Vec::new(), Vec::new());

        let listed = dungeons_at(&data, SCENE, TRIAL, MONDAY, open(&[(1, &[110])]));

        assert_eq!(listed, Some(ids(&[110])));
        assert_eq!(
            dungeons_at(&data, SCENE, TRIAL, MONDAY, closed),
            Some(Vec::new())
        );
    }

    #[test]
    fn a_trial_recommends_from_its_open_pool_by_level_after_a_live_quests_dungeon() {
        let data = pack(&[(110, 1), (111, 40)], &[]);
        let data = with_quests(data, vec![enter_dungeon(1, 111, TRIAL, "3")]);
        let roster = || open(&[(1, &[110, 111])]);

        let idle = entrance_list(
            &data,
            SCENE,
            TRIAL,
            MONDAY,
            fresh(50),
            started(&[]),
            roster(),
        );
        let live = entrance_list(
            &data,
            SCENE,
            TRIAL,
            MONDAY,
            fresh(50),
            started(&[(1, 5)]),
            roster(),
        );

        let idle = idle.unwrap();
        assert_eq!(idle.dungeons, ids(&[110, 111]));
        assert_eq!(idle.recommend, Some(DungeonId(111)));
        let live = live.unwrap();
        assert_eq!(live.dungeons, ids(&[111, 110, 111]));
        assert_eq!(live.recommend, Some(DungeonId(111)));
    }

    #[test]
    fn a_handbook_trial_recommends_from_its_open_pool() {
        let data = handbook(vec![entrance(23, TRIAL, true)]);
        let tuesday = |roster: &dyn Fn(u32) -> BTreeSet<DungeonId>| {
            daily_entrances(
                &data,
                SCENE,
                2,
                fresh(35),
                everywhere,
                nothing_finished,
                roster,
            )
        };

        let opened = tuesday(&open(&[(2, &[2, 3])])).unwrap();
        let shut = tuesday(&closed).unwrap();

        assert_eq!(opened[0].recommend, Some(DungeonId(2)));
        assert_eq!(shut[0].recommend, None);
    }

    #[test]
    fn a_roster_dungeon_is_admitted_only_while_its_pool_is_open() {
        let data = pack(&[(110, 1), (114, 1)], &[]);
        let exists = |point_id, dungeon, roster: &dyn Fn(u32) -> BTreeSet<DungeonId>| {
            dungeon_exists(
                &data,
                SCENE,
                point_id,
                DungeonId(dungeon),
                MONDAY,
                started(&[]),
                roster,
            )
        };

        let first_pool = open(&[(1, &[110])]);

        assert!(exists(TRIAL, 110, &first_pool));
        assert!(!exists(TRIAL, 114, &first_pool));
        assert!(!exists(TRIAL, 110, &closed));
        assert!(!exists(ENTRANCE, 110, &first_pool));
    }
}
