//! The delivery activity's days, its quests and the watchers that fail them.

use open_shen_types::{MainQuestId, QuestId};
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::watcher::TriggerConfig;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const DELIVERY_EXCEL: &str = "ExcelBinOutput/ActivityDeliveryExcelConfigData.json";
const DAILY_EXCEL: &str = "ExcelBinOutput/ActivityDeliveryDailyExcelConfigData.json";
const WATCHER_EXCEL: &str = "ExcelBinOutput/ActivityDeliveryWatcherDataConfigData.json";

/// `ActivityDeliveryExcelConfigData`, one per delivery schedule.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeliveryRow {
    pub schedule_id: u32,
    /// The daily row of each day, the first day first.
    pub daily_config_id_list: Vec<u32>,
}

impl Row for DeliveryRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

/// `ActivityDeliveryDailyExcelConfigData`, one day's deliveries.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeliveryDayRow {
    pub daily_config_id: u32,
    pub delivery_quest_config: Vec<DeliveryQuest>,
}

impl Row for DeliveryDayRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.daily_config_id
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeliveryQuest {
    pub delivery_quest_id: QuestId,
    pub parent_quest_id: MainQuestId,
    /// The hidden step its day's activity cond accepts; only the client's quest Lua reports it.
    pub start_quest_id: QuestId,
    /// The take-order step; the talk that finishes it has the same id.
    pub talk_quest_id: QuestId,
    /// `ActivityDeliveryWatcherDataConfigData` ids whose progress fails the quest.
    pub watcher_id: Vec<u32>,
}

/// `ActivityDeliveryWatcherDataConfigData`, a watcher outside the activity watcher table.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeliveryWatcherRow {
    pub id: u32,
    pub trigger_config: TriggerConfig,
    pub progress: u32,
}

impl Row for DeliveryWatcherRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct DeliveryTables {
    pub schedules: Table<DeliveryRow>,
    pub days: Table<DeliveryDayRow>,
    pub watchers: Table<DeliveryWatcherRow>,
}

impl DeliveryTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            schedules: super::activity::table(pack, DELIVERY_EXCEL, errors),
            days: super::activity::table(pack, DAILY_EXCEL, errors),
            watchers: super::activity::table(pack, WATCHER_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 3] {
        [self.schedules.len(), self.days.len(), self.watchers.len()]
    }

    /// Official `findDeliveryDailyConfig`: the row of `day_index`, from 1; none past the list.
    pub fn day(&self, schedule_id: u32, day_index: u32) -> Option<&DeliveryDayRow> {
        let index = usize::try_from(day_index.checked_sub(1)?).ok()?;
        let schedule = self.schedules.get(schedule_id)?;
        let daily_config_id = schedule.daily_config_id_list.get(index)?;

        self.days.get(*daily_config_id)
    }

    /// Every daily row the schedule lists, the first day first.
    pub fn days_of(&self, schedule_id: u32) -> impl Iterator<Item = &DeliveryDayRow> {
        let schedule = self.schedules.get(schedule_id);
        let listed = schedule.map_or(&[][..], |row| &row.daily_config_id_list[..]);

        listed.iter().filter_map(|id| self.days.get(*id))
    }

    /// Official `daily_delivery_watcher_quest_map` over `findDeliveryQuestIdVecByDayIndex`.
    pub fn quests_failed_by(&self, schedule_id: u32, day_index: u32, watcher: u32) -> Vec<QuestId> {
        let Some(day) = self.day(schedule_id, day_index) else {
            return Vec::new();
        };

        let listing = day.delivery_quest_config.iter();
        let listing = listing.filter(|quest| quest.watcher_id.contains(&watcher));
        listing.map(|quest| quest.delivery_quest_id).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quest(id: u32, watchers: &[u32]) -> DeliveryQuest {
        DeliveryQuest {
            delivery_quest_id: QuestId(id),
            talk_quest_id: QuestId(id - 1),
            watcher_id: watchers.to_vec(),
            ..DeliveryQuest::default()
        }
    }

    fn tables() -> DeliveryTables {
        let schedule = DeliveryRow {
            schedule_id: 5006001,
            daily_config_id_list: vec![1, 2],
        };
        let days = vec![
            DeliveryDayRow {
                daily_config_id: 1,
                delivery_quest_config: vec![
                    quest(4112102, &[5006002, 5006003]),
                    quest(4114102, &[5006004]),
                    quest(4114202, &[5006002, 5006004]),
                ],
            },
            DeliveryDayRow {
                daily_config_id: 2,
                delivery_quest_config: vec![quest(4114302, &[5006002])],
            },
        ];
        DeliveryTables {
            schedules: Table::from_rows(DELIVERY_EXCEL, vec![schedule]).unwrap(),
            days: Table::from_rows(DAILY_EXCEL, days).unwrap(),
            ..DeliveryTables::default()
        }
    }

    #[test]
    fn the_rows_read_their_7_2_shapes() {
        let schedule = r#"{"dailyConfigIdList": [1, 2, 3], "needPlayerLevel": 20,
            "scheduleId": 5006001}"#;
        let day = r#"{"dailyConfigId": 1, "dailyRewardId": 3001010, "deliveryQuestConfig": [
            {"deliveryQuestId": 4112102, "itemId": 100646, "parentQuestId": 41121,
             "startQuestId": 4112104, "talkQuestId": 4112101,
             "watcherId": [5006002, 5006003, 5006004]}], "taskDesc": [3495176708]}"#;
        let watcher = r#"{"id": 5006005, "progress": 1, "triggerConfig": {"paramList":
            ["32768", ""], "triggerType": "TRIGGER_CUR_AVATAR_ABILITY_STATE"}}"#;

        let schedule: DeliveryRow = serde_json::from_str(schedule).unwrap();
        let day: DeliveryDayRow = serde_json::from_str(day).unwrap();
        let watcher: DeliveryWatcherRow = serde_json::from_str(watcher).unwrap();

        assert_eq!(schedule.schedule_id, 5006001);
        assert_eq!(schedule.daily_config_id_list, [1, 2, 3]);
        let quest = &day.delivery_quest_config[0];
        assert_eq!(quest.delivery_quest_id, QuestId(4112102));
        assert_eq!(quest.parent_quest_id, MainQuestId(41121));
        assert_eq!(quest.talk_quest_id, QuestId(4112101));
        assert_eq!(quest.start_quest_id, QuestId(4112104));
        assert_eq!(quest.watcher_id, [5006002, 5006003, 5006004]);
        assert_eq!((watcher.id, watcher.progress), (5006005, 1));
        assert_eq!(&*watcher.trigger_config.params[0], "32768");
    }

    #[test]
    fn a_day_is_found_from_one_and_the_schedule_lists_its_days_in_order() {
        let tables = tables();
        let talks = |day: &DeliveryDayRow| {
            let quests = day.delivery_quest_config.iter();
            quests.map(|quest| quest.talk_quest_id).collect::<Vec<_>>()
        };

        assert_eq!(
            tables.day(5006001, 2).map(talks),
            Some(vec![QuestId(4114301)])
        );
        assert!(tables.day(5006001, 0).is_none());
        assert!(tables.day(5006001, 3).is_none());
        assert!(tables.day(5006999, 1).is_none());
        let listed: Vec<u32> = tables
            .days_of(5006001)
            .map(|day| day.daily_config_id)
            .collect();
        assert_eq!(listed, [1, 2]);
        assert_eq!(tables.days_of(5006999).count(), 0);
    }

    #[test]
    fn a_watcher_fails_the_quests_of_that_day_that_list_it() {
        let tables = tables();

        let day_one = tables.quests_failed_by(5006001, 1, 5006002);
        assert_eq!(day_one, [QuestId(4112102), QuestId(4114202)]);
        assert_eq!(
            tables.quests_failed_by(5006001, 2, 5006002),
            [QuestId(4114302)]
        );
        assert!(tables.quests_failed_by(5006001, 2, 5006004).is_empty());
        assert!(tables.quests_failed_by(5006001, 0, 5006002).is_empty());
        assert!(tables.quests_failed_by(5006001, 3, 5006002).is_empty());
        assert!(tables.quests_failed_by(5006999, 1, 5006002).is_empty());
    }
}
