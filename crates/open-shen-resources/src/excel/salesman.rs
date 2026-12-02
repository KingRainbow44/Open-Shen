//! The salesman MP tables behind its days, their costs and its rewards.

use open_shen_types::ItemCount;
use serde::Deserialize;

use super::item_counts;
use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const SALESMAN_EXCEL: &str = "ExcelBinOutput/ActivitySalesmanExcelConfigData.json";
const DAILY_EXCEL: &str = "ExcelBinOutput/ActivitySalesmanDailyExcelConfigData.json";

/// `ActivitySalesmanExcelConfigData`, one per salesman schedule.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SalesmanRow {
    pub schedule_id: u32,
    /// One per day of the schedule, from day 1.
    pub daily_config_id_list: Vec<u32>,
    /// Reward ids; each day draws one not drawn before.
    pub normal_reward_id_list: Vec<u32>,
    pub special_reward: SalesmanSpecialReward,
}

impl Row for SalesmanRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SalesmanSpecialReward {
    pub id: u32,
    pub obtain_method: SalesmanObtainMethod,
    /// `"5"` under day accumulation; probabilities like `"0.14,0.14,1"` otherwise.
    pub obtain_param: String,
    pub preview_id: u32,
    pub reward_type: SalesmanRewardType,
}

impl SalesmanSpecialReward {
    /// Official `strToNum` of `obtain_param`: the delivered days the reward needs.
    pub fn day_count(&self) -> Option<u32> {
        self.obtain_param.parse().ok()
    }
}

/// Official `SalesmanSpecialRewardObtainMethod`; 7.2 leaves the first out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum SalesmanObtainMethod {
    #[serde(rename = "METHOD_DAY_ACCUMULATION")]
    DayAccumulation,
    #[default]
    #[serde(rename = "METHOD_DAY_PROBABILITY", other)]
    DayProbability,
}

/// Official `SalesmanSpecialRewardType`; 7.2 leaves the first out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum SalesmanRewardType {
    #[serde(rename = "SPECIAL_MATERIAL")]
    Material,
    #[serde(rename = "SPECIAL_DROP")]
    Drop,
    #[default]
    #[serde(rename = "SPECIAL_REWARD", other)]
    Reward,
}

/// `ActivitySalesmanDailyExcelConfigData`: what one day's delivery costs.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SalesmanDailyRow {
    pub daily_config_id: u32,
    /// `[{}]` padding dropped.
    #[serde(deserialize_with = "item_counts")]
    pub cost_item_list: Vec<ItemCount>,
}

impl Row for SalesmanDailyRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.daily_config_id
    }
}

#[derive(Debug, Default)]
pub struct SalesmanTables {
    pub salesmen: Table<SalesmanRow>,
    pub dailies: Table<SalesmanDailyRow>,
}

impl SalesmanTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            salesmen: super::activity::table(pack, SALESMAN_EXCEL, errors),
            dailies: super::activity::table(pack, DAILY_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 2] {
        [self.salesmen.len(), self.dailies.len()]
    }

    /// Official `findDailyConfig`: the `day_index`th (from 1) daily id of the schedule's row.
    pub fn daily(&self, schedule_id: u32, day_index: u32) -> Option<&SalesmanDailyRow> {
        let row = self.salesmen.get(schedule_id)?;
        let place = usize::try_from(day_index.checked_sub(1)?).ok()?;
        let daily_id = row.daily_config_id_list.get(place)?;
        self.dailies.get(*daily_id)
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::ItemId;

    use super::*;

    fn tables() -> SalesmanTables {
        let salesman = r#"{"dailyConfigIdList": [8, 9], "normalRewardIdList": [3005001, 3005002],
            "scheduleId": 5012001, "specialProbList": [0.14, 1.0], "specialReward": {"id":
            200010001, "obtainMethod": "METHOD_DAY_ACCUMULATION", "obtainParam": "5",
            "previewId": 30400, "rewardType": "SPECIAL_DROP"}}"#;
        let daily = r#"{"costItemList": [{"count": 5, "id": 100001}, {}, {}],
            "dailyConfigId": 9, "introTextMapHash": 1, "tracePosition": "Activity_5012_02"}"#;

        SalesmanTables {
            salesmen: Table::from_rows("salesmen", vec![serde_json::from_str(salesman).unwrap()])
                .unwrap(),
            dailies: Table::from_rows("dailies", vec![serde_json::from_str(daily).unwrap()])
                .unwrap(),
        }
    }

    #[test]
    fn the_salesman_rows_read_their_7_2_shapes() {
        let probability = r#"{"dailyConfigIdList": [1], "scheduleId": 5003001,
            "specialReward": {"id": 470007, "obtainParam": "0.14,1"}}"#;

        let tables = tables();
        let accumulated = tables.salesmen.get(5012001).unwrap();
        let probability: SalesmanRow = serde_json::from_str(probability).unwrap();

        assert_eq!(accumulated.daily_config_id_list, [8, 9]);
        assert_eq!(accumulated.normal_reward_id_list, [3005001, 3005002]);
        let special = &accumulated.special_reward;
        assert_eq!((special.id, special.preview_id), (200010001, 30400));
        assert_eq!(special.obtain_method, SalesmanObtainMethod::DayAccumulation);
        assert_eq!(special.reward_type, SalesmanRewardType::Drop);
        let special = &probability.special_reward;
        assert_eq!(special.obtain_method, SalesmanObtainMethod::DayProbability);
        assert_eq!(special.reward_type, SalesmanRewardType::Reward);
        let cost = &tables.dailies.get(9).unwrap().cost_item_list;
        assert_eq!(
            cost,
            &[ItemCount {
                item: ItemId(100001),
                count: 5
            }]
        );
    }

    #[test]
    fn a_day_names_its_daily_row_by_its_place_in_the_schedule() {
        let tables = tables();

        let second = tables.daily(5012001, 2).map(|row| row.daily_config_id);

        assert_eq!(second, Some(9));
        assert!(tables.daily(5012001, 1).is_none());
        assert!(tables.daily(5012001, 0).is_none());
        assert!(tables.daily(5012001, 3).is_none());
        assert!(tables.daily(5012002, 2).is_none());
    }

    #[test]
    fn the_day_count_reads_a_whole_number_param_only() {
        let reward = |param: &str| SalesmanSpecialReward {
            obtain_param: param.into(),
            ..SalesmanSpecialReward::default()
        };

        assert_eq!(reward("5").day_count(), Some(5));
        assert_eq!(reward("0.14,0.14,1").day_count(), None);
        assert_eq!(reward("").day_count(), None);
    }
}
