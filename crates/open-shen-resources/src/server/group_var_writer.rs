use open_shen_types::{ConfigId, GroupId};
use serde::Deserialize;

use crate::error::PackError;
use crate::table::{MultiTable, Row};

/// When `event` fires on member `configId` of the group, global var `varId` is written.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroupVarWriterRow {
    pub group_id: GroupId,
    pub event: GroupVarEvent,
    pub config_id: ConfigId,
    /// The gadget's new state for `gadget_state`, else 0.
    pub param: i32,
    pub var_id: u32,
    pub op: GroupVarOp,
    pub value: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupVarEvent {
    GadgetState,
    MonsterDie,
    GadgetDie,
    MonsterLive,
    GadgetCreate,
    GroupLoad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupVarOp {
    Set,
    Add,
}

impl Row for GroupVarWriterRow {
    type Key = GroupId;
    fn key(&self) -> GroupId {
        self.group_id
    }
}

/// A `param` off `gadget_state`, or a `configId` on `group_load`, fails the load.
pub(crate) fn group_var_writers(
    path: &str,
    rows: Vec<GroupVarWriterRow>,
) -> Result<MultiTable<GroupVarWriterRow>, PackError> {
    for (row, writer) in rows.iter().enumerate() {
        let message = match writer.event {
            GroupVarEvent::GroupLoad if writer.config_id.0 != 0 => "group_load names no member",
            GroupVarEvent::GadgetState => continue,
            _ if writer.param != 0 => "only gadget_state takes a param",
            _ => continue,
        };
        let path = path.to_owned();
        return Err(PackError::Invalid {
            path,
            row,
            message: message.to_owned(),
        });
    }

    Ok(MultiTable::from_rows(path, rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/GroupQuestVarWriter.json";

    const ROWS: &str = r#"[
        {"groupId": 610301006, "event": "gadget_state", "configId": 6001, "param": 201,
         "varId": 7006702, "op": "set", "value": 1},
        {"groupId": 133604092, "event": "monster_die", "configId": 92001, "param": 0,
         "varId": 7609101, "op": "set", "value": 1},
        {"groupId": 251327003, "event": "gadget_state", "configId": 3021, "param": 201,
         "varId": 90700002, "op": "add", "value": 1}
    ]"#;

    fn writers(json: &str) -> Result<MultiTable<GroupVarWriterRow>, PackError> {
        group_var_writers(PATH, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn group_var_writer_rows_are_keyed_by_group() {
        let table = writers(ROWS).unwrap();

        let set = &table.get(GroupId(610301006))[0];
        assert_eq!(set.event, GroupVarEvent::GadgetState);
        assert_eq!((set.config_id, set.param), (ConfigId(6001), 201));
        assert_eq!(
            (set.var_id, set.op, set.value),
            (7006702, GroupVarOp::Set, 1)
        );
        let died = &table.get(GroupId(133604092))[0];
        assert_eq!(died.event, GroupVarEvent::MonsterDie);
        assert_eq!(died.config_id, ConfigId(92001));
        let added = &table.get(GroupId(251327003))[0];
        assert_eq!((added.var_id, added.op), (90700002, GroupVarOp::Add));
        assert!(table.get(GroupId(7)).is_empty());
    }

    #[test]
    fn every_event_name_parses() {
        let names = [
            ("gadget_state", GroupVarEvent::GadgetState),
            ("monster_die", GroupVarEvent::MonsterDie),
            ("gadget_die", GroupVarEvent::GadgetDie),
            ("monster_live", GroupVarEvent::MonsterLive),
            ("gadget_create", GroupVarEvent::GadgetCreate),
            ("group_load", GroupVarEvent::GroupLoad),
        ];
        for (name, event) in names {
            assert_eq!(
                serde_json::from_str::<GroupVarEvent>(&format!("\"{name}\"")).unwrap(),
                event
            );
        }
    }

    #[test]
    fn a_group_var_writer_with_a_field_the_resource_lacks_is_refused() {
        let json = r#"{"groupId": 1, "event": "group_load", "configId": 0, "param": 0,
            "varId": 2, "op": "set", "value": 1, "sceneId": 3}"#;
        let error = serde_json::from_str::<GroupVarWriterRow>(json).unwrap_err();
        assert!(error.to_string().contains("sceneId"), "{error}");
    }

    #[test]
    fn a_param_on_an_event_other_than_gadget_state_fails_the_load() {
        let json = r#"[{"groupId": 1, "event": "gadget_die", "configId": 5, "param": 201,
            "varId": 2, "op": "set", "value": 1}]"#;
        let error = writers(json).unwrap_err();
        assert!(
            matches!(&error, PackError::Invalid { path, row: 0, .. } if path == PATH),
            "{error:?}"
        );
    }

    #[test]
    fn a_member_on_group_load_fails_the_load() {
        let json = r#"[{"groupId": 1, "event": "gadget_die", "configId": 5, "param": 0,
            "varId": 2, "op": "add", "value": 1},
            {"groupId": 1, "event": "group_load", "configId": 5, "param": 0,
            "varId": 2, "op": "set", "value": 1}]"#;
        let error = writers(json).unwrap_err();
        assert!(
            matches!(&error, PackError::Invalid { row: 1, .. }),
            "{error:?}"
        );
    }

    #[test]
    fn rows_of_one_group_keep_file_order() {
        let json = r#"[{"groupId": 1, "event": "gadget_die", "configId": 5, "param": 0,
            "varId": 2, "op": "add", "value": 1},
            {"groupId": 1, "event": "group_load", "configId": 0, "param": 0,
            "varId": 3, "op": "set", "value": 1}]"#;
        let table = writers(json).unwrap();
        let vars: Vec<u32> = table.get(GroupId(1)).iter().map(|row| row.var_id).collect();
        assert_eq!(vars, [2, 3]);
    }
}
