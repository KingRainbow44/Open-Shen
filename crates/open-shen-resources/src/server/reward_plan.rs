use std::collections::BTreeSet;

use serde::Deserialize;

use crate::error::PackError;
use crate::excel::shop::BattlePassScheduleRow;
use crate::server::reliquary_weight::slots;

/// `{"scheduleId": 2101, "plan": 1, "options": [{"optionValue": 1, ...}]}`, one option per tier.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RewardPlanRow {
    schedule_id: u32,
    plan: u32,
    options: Vec<RewardPlanOption>,
}

/// The 7.2 `BattlePassRewardPlanOption`, named after the base proto's fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RewardPlanOption {
    pub option_value: u32,
    pub option_flag: bool,
    pub battle_pass_plan: u32,
}

/// What a never-chosen account is sent: the notifies' `battle_pass_plan` and the options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RewardPlan {
    pub plan: u32,
    pub options: Vec<RewardPlanOption>,
}

/// A schedule the excel lacks, one planned twice, a plan without options, or an option value
/// outside `bands` fails naming the row: the 7.2 client draws nothing for an unknown band.
pub(crate) fn attach_reward_plans(
    path: &str,
    schedules: &mut [BattlePassScheduleRow],
    rows: Vec<RewardPlanRow>,
    bands: &BTreeSet<u32>,
) -> Result<(), PackError> {
    if let Some(row) = rows.iter().position(|row| row.options.is_empty()) {
        return Err(PackError::Invalid {
            path: path.to_owned(),
            row,
            message: "has no options".to_owned(),
        });
    }
    if let Some((row, value)) = first_unknown_band(&rows, bands) {
        return Err(PackError::Invalid {
            path: path.to_owned(),
            row,
            message: format!("option value {value} is not a level band"),
        });
    }

    let ids = rows.iter().map(|row| row.schedule_id);
    let slots = slots(path, schedules.iter().map(|schedule| schedule.id), ids)?;
    for (slot, row) in slots.into_iter().zip(rows) {
        let plan = RewardPlan {
            plan: row.plan,
            options: row.options,
        };
        schedules[slot].reward_plan = Some(plan);
    }

    Ok(())
}

/// The first row with an option whose `option_value` is no band, and that value.
fn first_unknown_band(rows: &[RewardPlanRow], bands: &BTreeSet<u32>) -> Option<(usize, u32)> {
    for (row, plan) in rows.iter().enumerate() {
        let mut values = plan.options.iter().map(|option| option.option_value);
        if let Some(value) = values.find(|value| !bands.contains(value)) {
            return Some((row, value));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/BattlePassRewardPlan.json";

    fn schedules() -> Vec<BattlePassScheduleRow> {
        [2101, 7200]
            .map(|id| BattlePassScheduleRow {
                id,
                ..BattlePassScheduleRow::default()
            })
            .into()
    }

    fn planned(json: &str) -> Result<Vec<Option<RewardPlan>>, PackError> {
        let mut schedules = schedules();
        let bands = BTreeSet::from([1, 2, 3, 4, 5]);
        let rows = serde_json::from_str(json).unwrap();
        attach_reward_plans(PATH, &mut schedules, rows, &bands)?;
        Ok(schedules.into_iter().map(|row| row.reward_plan).collect())
    }

    fn option(tier: u32, plan: u32) -> String {
        format!(r#"{{"optionValue": {tier}, "optionFlag": false, "battlePassPlan": {plan}}}"#)
    }

    #[test]
    fn a_plan_lands_on_its_schedule_and_the_rest_stay_without_one() {
        let json = format!(
            r#"[{{"scheduleId": 7200, "plan": 2, "options": [{}, {}]}}]"#,
            option(1, 2),
            option(2, 3)
        );

        let plans = planned(&json).unwrap();

        let tier = |option_value, battle_pass_plan| RewardPlanOption {
            option_value,
            option_flag: false,
            battle_pass_plan,
        };
        let expected = RewardPlan {
            plan: 2,
            options: vec![tier(1, 2), tier(2, 3)],
        };
        assert_eq!(plans, [None, Some(expected)]);
    }

    #[test]
    fn a_schedule_planned_twice_names_file_and_row() {
        let row = format!(
            r#"{{"scheduleId": 2101, "plan": 1, "options": [{}]}}"#,
            option(1, 1)
        );

        let error = planned(&format!("[{row}, {row}]")).unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/BattlePassRewardPlan.json: row 1: duplicate key 2101"
        );
    }

    #[test]
    fn a_plan_for_a_schedule_the_excel_lacks_fails_the_load() {
        let json = format!(
            r#"[{{"scheduleId": 2102, "plan": 1, "options": [{}]}}]"#,
            option(1, 1)
        );

        let error = planned(&json).unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/BattlePassRewardPlan.json: row 0: id 2102 has no excel row"
        );
    }

    #[test]
    fn a_plan_without_options_fails_the_load() {
        let error = planned(r#"[{"scheduleId": 2101, "plan": 1, "options": []}]"#).unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/BattlePassRewardPlan.json: row 0: has no options"
        );
    }

    #[test]
    fn an_option_value_that_is_no_level_band_fails_the_load() {
        let good = format!(
            r#"{{"scheduleId": 7200, "plan": 1, "options": [{}]}}"#,
            option(5, 1)
        );
        let bad = format!(
            r#"{{"scheduleId": 2101, "plan": 1, "options": [{}, {}]}}"#,
            option(1, 1),
            option(10, 1)
        );

        let error = planned(&format!("[{good}, {bad}]")).unwrap_err();
        let zero = planned(&format!(
            r#"[{{"scheduleId": 2101, "plan": 1, "options": [{}]}}]"#,
            option(0, 1)
        ));

        assert_eq!(
            error.to_string(),
            "Server/BattlePassRewardPlan.json: row 1: option value 10 is not a level band"
        );
        assert!(zero.is_err());
    }

    #[test]
    fn a_wire_numbered_or_misspelt_option_field_is_refused() {
        let numbered = r#"[{"scheduleId": 2101, "plan": 1, "options": [{"11": 1}]}]"#;
        let typo = r#"[{"scheduleId": 2101, "plan": 1, "options": [{"optionValue": 1,
            "optionFlag": false, "battlePassPlans": 1}]}]"#;

        assert!(serde_json::from_str::<Vec<RewardPlanRow>>(numbered).is_err());
        assert!(serde_json::from_str::<Vec<RewardPlanRow>>(typo).is_err());
    }
}
