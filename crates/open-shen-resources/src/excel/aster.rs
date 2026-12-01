//! The Aster tables: little stages and missions, mid camp refreshes and groups, preview, phases.

use std::collections::BTreeSet;

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const LITTLE_EXCEL: &str = "ExcelBinOutput/AsterLittleExcelConfigData.json";
const MISSION_EXCEL: &str = "ExcelBinOutput/AsterMissionExcelConfigData.json";
const MID_EXCEL: &str = "ExcelBinOutput/AsterMidExcelConfigData.json";
const MID_GROUPS_EXCEL: &str = "ExcelBinOutput/AsterMidGroupsExcelConfigData.json";
const PREVIEW_EXCEL: &str = "ExcelBinOutput/AsterActivityPerviewExcelConfigData.json";
const STAGE_EXCEL: &str = "ExcelBinOutput/AsterStageExcelConfigData.json";

/// `AsterLittleExcelConfigData`: a little phase stage, its next stage and its missions.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AsterLittleRow {
    pub stage_id: u32,
    pub next_stage_id_vec: Vec<u32>,
    pub open_day: u32,
    pub mission_vec: Vec<u32>,
}

impl Row for AsterLittleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.stage_id
    }
}

/// `AsterMissionExcelConfigData`: a phase's watcher.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AsterMissionRow {
    pub mission_id: u32,
    pub phase: u32,
    pub watcher_id: u32,
}

impl Row for AsterMissionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.mission_id
    }
}

/// `AsterMidExcelConfigData`: one refresh of the mid phase and the camps it lays out.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AsterMidRow {
    pub id: u32,
    pub camp_vec: Vec<u32>,
}

impl Row for AsterMidRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `AsterMidGroupsExcelConfigData`, keyed by camp.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AsterMidGroupsRow {
    pub id: u32,
    pub group_id: u32,
    pub battle_group_vec: Vec<u32>,
}

impl Row for AsterMidGroupsRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `AsterActivityPerviewExcelConfigData` (the 3.4 spelling), keyed by activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AsterPreviewRow {
    pub activity_id: u32,
    pub activity_stay_time: u32,
    pub special_reward_id: u32,
    /// Official `takeSpecialReward` needs each of them finished first.
    pub watcher_list: Vec<u32>,
}

impl Row for AsterPreviewRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `AsterStageExcelConfigData`: a phase is its `chapterId`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AsterStageRow {
    pub id: u32,
    pub activity_id: u32,
    pub chapter_id: u32,
    pub openday: u32,
}

impl Row for AsterStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct AsterTables {
    pub littles: Table<AsterLittleRow>,
    pub missions: Table<AsterMissionRow>,
    pub mids: Table<AsterMidRow>,
    pub mid_groups: Table<AsterMidGroupsRow>,
    pub previews: Table<AsterPreviewRow>,
    pub stages: Table<AsterStageRow>,
}

impl AsterTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            littles: super::activity::table(pack, LITTLE_EXCEL, errors),
            missions: super::activity::table(pack, MISSION_EXCEL, errors),
            mids: super::activity::table(pack, MID_EXCEL, errors),
            mid_groups: super::activity::table(pack, MID_GROUPS_EXCEL, errors),
            previews: super::activity::table(pack, PREVIEW_EXCEL, errors),
            stages: super::activity::table(pack, STAGE_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 6] {
        [
            self.littles.len(),
            self.missions.len(),
            self.mids.len(),
            self.mid_groups.len(),
            self.previews.len(),
            self.stages.len(),
        ]
    }

    /// Official `aster_mid_group_camp_map_`: a camp's group and its battle groups.
    pub fn camp_of_group(&self, group_id: u32) -> Option<u32> {
        let mut camps = self.mid_groups.iter();
        let camp = camps
            .find(|camp| camp.group_id == group_id || camp.battle_group_vec.contains(&group_id));

        camp.map(|camp| camp.id)
    }

    /// Official `aster_little_first_stage_id_`: the one stage no stage leads to.
    pub fn first_little_stage(&self) -> Option<u32> {
        let led = |stage: u32| {
            let mut all = self.littles.iter();
            all.any(|row| row.next_stage_id_vec.contains(&stage))
        };
        let unled = self.littles.iter().filter(|row| !led(row.stage_id));
        let unled: Vec<u32> = unled.map(|row| row.stage_id).collect();

        // Official refuses the config unless exactly one stage starts the chain.
        match unled[..] {
            [first] => Some(first),
            _ => None,
        }
    }

    /// Official `findAsterLittleNextStageId`: the first listed next stage, 0 without one.
    pub fn next_little_stage(&self, stage_id: u32) -> u32 {
        let row = self.littles.get(stage_id);
        let next = row.and_then(|row| row.next_stage_id_vec.first());

        next.copied().unwrap_or(0)
    }

    /// Official `isAsterLittleLastStage`: a stage leading nowhere.
    pub fn is_last_little_stage(&self, stage_id: u32) -> bool {
        let row = self.littles.get(stage_id);
        row.is_some_and(|row| row.next_stage_id_vec.is_empty())
    }

    /// Official `getAsterLittleStageWatcherSet`: its missions' watchers, ascending.
    pub fn little_stage_watchers(&self, stage_id: u32) -> Vec<u32> {
        let Some(row) = self.littles.get(stage_id) else {
            return Vec::new();
        };
        let missions = row.mission_vec.iter();
        let watchers = missions.filter_map(|&mission| self.missions.get(mission));

        ascending(watchers.map(|mission| mission.watcher_id))
    }

    /// Official `getPhaseWatcherSet`: the phase's missions' watchers, ascending.
    pub fn phase_watchers(&self, phase: u32) -> Vec<u32> {
        let missions = self
            .missions
            .iter()
            .filter(|mission| mission.phase == phase);

        ascending(missions.map(|mission| mission.watcher_id))
    }

    /// Official `getPhaseByWatcher`: 0 for a watcher no mission names.
    pub fn phase_of_watcher(&self, watcher_id: u32) -> u32 {
        let mut missions = self.missions.iter();
        let mission = missions.find(|mission| mission.watcher_id == watcher_id);

        mission.map_or(0, |mission| mission.phase)
    }

    /// Official `getAsterWatcherSet`: every mission's watcher, ascending.
    pub fn watchers(&self) -> Vec<u32> {
        let missions = self.missions.iter();

        ascending(missions.map(|mission| mission.watcher_id))
    }

    /// The missions' watchers of the phases the activity has a stage row for, ascending.
    pub fn activity_watchers(&self, activity_id: u32) -> Vec<u32> {
        let stages = self
            .stages
            .iter()
            .filter(|row| row.activity_id == activity_id);
        let phases: BTreeSet<u32> = stages.map(|row| row.chapter_id).collect();
        let missions = self.missions.iter();
        let own = missions.filter(|mission| phases.contains(&mission.phase));

        ascending(own.map(|mission| mission.watcher_id))
    }

    /// Official `getAsterPhaseOpenDay`: the activity's stage of that chapter, 0 without one.
    pub fn phase_open_day(&self, activity_id: u32, phase: u32) -> u32 {
        let mut stages = self.stages.iter();
        let stage = stages.find(|row| row.activity_id == activity_id && row.chapter_id == phase);
        stage.map_or(0, |row| row.openday)
    }
}

fn ascending(ids: impl Iterator<Item = u32>) -> Vec<u32> {
    ids.collect::<BTreeSet<_>>().into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn a_camp_is_found_by_its_group_or_any_battle_group() {
        let tables = AsterTables {
            mid_groups: rows(
                r#"[{"battleGroupVec": [302001058], "groupId": 302001020, "id": 1011},
                    {"battleGroupVec": [302001065, 302001066], "groupId": 302001021, "id": 1012}]"#,
            ),
            ..AsterTables::default()
        };

        assert_eq!(tables.camp_of_group(302_001_020), Some(1011));
        assert_eq!(tables.camp_of_group(302_001_058), Some(1011));
        assert_eq!(tables.camp_of_group(302_001_066), Some(1012));
        assert_eq!(tables.camp_of_group(302_001_099), None);
    }

    fn little_tables() -> AsterTables {
        AsterTables {
            littles: rows(
                r#"[{"stageId": 2, "openDay": 2, "missionVec": [4, 5]},
                    {"stageId": 1, "nextStageIdVec": [2], "openDay": 1, "missionVec": [1, 2, 9]}]"#,
            ),
            missions: rows(
                r#"[{"missionId": 1, "phase": 1, "watcherId": 1200102},
                    {"missionId": 2, "phase": 1, "watcherId": 1200101},
                    {"missionId": 4, "phase": 1, "watcherId": 1200104},
                    {"missionId": 5, "phase": 2, "watcherId": 1200110}]"#,
            ),
            ..AsterTables::default()
        }
    }

    #[test]
    fn the_little_stages_run_from_the_unled_one_to_the_one_leading_nowhere() {
        let tables = little_tables();

        assert_eq!(tables.first_little_stage(), Some(1));
        assert_eq!(tables.next_little_stage(1), 2);
        assert_eq!(tables.next_little_stage(2), 0);
        assert_eq!(tables.next_little_stage(3), 0);
        assert!(!tables.is_last_little_stage(1));
        assert!(tables.is_last_little_stage(2));
        assert_eq!(AsterTables::default().first_little_stage(), None);
    }

    #[test]
    fn a_stage_and_a_phase_name_their_missions_watchers() {
        let tables = little_tables();

        assert_eq!(tables.little_stage_watchers(1), [1_200_101, 1_200_102]);
        assert_eq!(tables.little_stage_watchers(3), [0u32; 0]);
        assert_eq!(tables.phase_watchers(1), [1_200_101, 1_200_102, 1_200_104]);
        assert_eq!(tables.phase_watchers(2), [1_200_110]);
        assert_eq!(tables.phase_of_watcher(1_200_110), 2);
        assert_eq!(tables.phase_of_watcher(1_200_130), 0);
        assert_eq!(tables.watchers().len(), 4);
    }

    #[test]
    fn a_phase_opens_on_its_chapters_day() {
        let tables = AsterTables {
            stages: rows(
                r#"[{"activityId": 2001, "chapterId": 1, "id": 1, "openday": 1},
                    {"activityId": 2001, "chapterId": 2, "id": 2, "openday": 3},
                    {"activityId": 2002, "chapterId": 3, "id": 3, "openday": 7}]"#,
            ),
            ..AsterTables::default()
        };

        assert_eq!(tables.phase_open_day(2001, 2), 3);
        assert_eq!(tables.phase_open_day(2001, 3), 0);
        assert_eq!(tables.phase_open_day(2002, 3), 7);
    }

    #[test]
    fn an_activity_owns_the_mission_watchers_of_its_stages_phases() {
        let tables = AsterTables {
            stages: rows(
                r#"[{"activityId": 2001, "chapterId": 1, "id": 1, "openday": 1},
                    {"activityId": 2002, "chapterId": 2, "id": 2, "openday": 3}]"#,
            ),
            ..little_tables()
        };

        assert_eq!(
            tables.activity_watchers(2001),
            [1_200_101, 1_200_102, 1_200_104]
        );
        assert_eq!(tables.activity_watchers(2002), [1_200_110]);
        assert_eq!(tables.activity_watchers(2003), [0u32; 0]);
    }
}
