use std::collections::HashMap;

use serde::Deserialize;

use crate::error::PackError;
use crate::excel::activity::ActivityCondRow;
use crate::excel::quest_type::TypeName;
use crate::server::activity_exec::NewActivityActionType;

/// 3.4's `NewActivityCondDefaultState`: the cond's state before anything sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum ActivityCondDefaultState {
    #[serde(rename = "NEW_ACTIVITY_COND_DEFAULT_STATE_TRUE")]
    Active,
    #[serde(rename = "NEW_ACTIVITY_COND_DEFAULT_STATE_FALSE")]
    Inactive,
}

/// 3.4's `NewActivityExec` of a cond's `meetExec` or `expireExec`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityCondExec {
    #[serde(rename = "type")]
    pub exec_type: TypeName<NewActivityActionType>,
    #[serde(default)]
    pub param: Vec<String>,
}

/// The `NewActivityCondExcelConfigData` server columns 7.2 strips.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ActivityCondServerRow {
    cond_id: u32,
    default_state: ActivityCondDefaultState,
    #[serde(default)]
    is_only_meet_once: bool,
    #[serde(default)]
    meet_exec: Vec<ActivityCondExec>,
    #[serde(default)]
    expire_exec: Vec<ActivityCondExec>,
}

/// Writes each server row onto its excel cond; a cond the excel lacks, or one given twice, fails.
pub(crate) fn apply_cond_server_rows(
    path: &str,
    conds: &mut [ActivityCondRow],
    rows: Vec<ActivityCondServerRow>,
) -> Result<(), PackError> {
    let slots: HashMap<u32, usize> = conds
        .iter()
        .enumerate()
        .map(|(slot, cond)| (cond.cond_id, slot))
        .collect();
    let mut written = vec![false; conds.len()];
    for (row, server) in rows.into_iter().enumerate() {
        let invalid = |message| PackError::Invalid {
            path: path.to_owned(),
            row,
            message,
        };
        let Some(&slot) = slots.get(&server.cond_id) else {
            return Err(invalid(format!("cond {} has no excel row", server.cond_id)));
        };
        if std::mem::replace(&mut written[slot], true) {
            return Err(invalid(format!("cond {} is given twice", server.cond_id)));
        }

        let cond = &mut conds[slot];
        cond.default_state = Some(server.default_state);
        cond.is_only_meet_once = server.is_only_meet_once;
        cond.meet_exec = server.meet_exec;
        cond.expire_exec = server.expire_exec;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/NewActivityCondExcelConfigData.json";

    fn cond(cond_id: u32) -> ActivityCondRow {
        ActivityCondRow {
            cond_id,
            ..ActivityCondRow::default()
        }
    }

    fn rows(json: &str) -> Vec<ActivityCondServerRow> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_server_row_writes_its_state_flag_and_execs_onto_the_excel_cond() {
        let mut conds = vec![cond(10011), cond(10013)];
        let server = rows(
            r#"[{"condId": 10013, "defaultState": "NEW_ACTIVITY_COND_DEFAULT_STATE_FALSE",
                 "isOnlyMeetOnce": true,
                 "meetExec": [{"type": "NEW_ACTIVITY_ACTION_ACCEPT_QUEST", "param": ["4000201"]}],
                 "expireExec": [{"type": "NEW_ACTIVITY_ACTION_UNLOCK_FLEUR_FAIR_DUNGEON"}]}]"#,
        );

        apply_cond_server_rows(PATH, &mut conds, server).unwrap();

        assert_eq!(conds[0].default_state, None);
        let written = &conds[1];
        assert_eq!(
            written.default_state,
            Some(ActivityCondDefaultState::Inactive)
        );
        assert!(written.is_only_meet_once);
        assert_eq!(written.meet_exec[0].param, ["4000201"]);
        assert_eq!(
            written.expire_exec[0].exec_type,
            TypeName::Known(NewActivityActionType::UnlockFleurFairDungeon)
        );
    }

    #[test]
    fn a_server_row_for_a_cond_the_excel_lacks_fails_naming_the_row() {
        let mut conds = vec![cond(10011)];
        let server = rows(
            r#"[{"condId": 10011, "defaultState": "NEW_ACTIVITY_COND_DEFAULT_STATE_TRUE"},
                {"condId": 4242, "defaultState": "NEW_ACTIVITY_COND_DEFAULT_STATE_TRUE"}]"#,
        );

        let error = apply_cond_server_rows(PATH, &mut conds, server).unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/NewActivityCondExcelConfigData.json: row 1: cond 4242 has no excel row"
        );
    }

    #[test]
    fn a_cond_given_twice_fails() {
        let mut conds = vec![cond(10011)];
        let server = rows(
            r#"[{"condId": 10011, "defaultState": "NEW_ACTIVITY_COND_DEFAULT_STATE_TRUE"},
                {"condId": 10011, "defaultState": "NEW_ACTIVITY_COND_DEFAULT_STATE_FALSE"}]"#,
        );

        assert!(apply_cond_server_rows(PATH, &mut conds, server).is_err());
    }

    #[test]
    fn a_misspelt_column_is_refused() {
        let json = r#"[{"condId": 1, "defaultState": "NEW_ACTIVITY_COND_DEFAULT_STATE_TRUE",
                        "meetExecs": []}]"#;

        assert!(serde_json::from_str::<Vec<ActivityCondServerRow>>(json).is_err());
    }
}
