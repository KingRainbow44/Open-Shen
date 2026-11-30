use std::collections::HashMap;

use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer};
use tracing::warn;

use crate::error::PackError;

pub(crate) const SERVER_MESSAGE_EXCEL: &str = "ExcelBinOutput/ServerMessageExcelConfigData.json";

/// `ServerMessageExcelConfigData`; `luaKeys` is a server-only column the pack seeds from 3.4.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerMessageRow {
    pub id: u32,
    /// `"GUEST_CHALLENGING"`, several joined by `,`, or a list; anything else reads as none.
    #[serde(deserialize_with = "lua_keys")]
    pub lua_keys: Vec<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum LuaKeys {
    Joined(String),
    Listed(Vec<String>),
    Malformed(IgnoredAny),
}

fn lua_keys<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    let keys = match LuaKeys::deserialize(deserializer)? {
        LuaKeys::Joined(keys) => keys.split(',').map(str::to_owned).collect(),
        LuaKeys::Listed(keys) => keys,
        LuaKeys::Malformed(_) => {
            warn!("a server message's luaKeys is neither a string nor a list; read as none");
            Vec::new()
        }
    };

    Ok(keys)
}

/// Official `ReminderExcelConfigMgr::key_to_message_map`.
#[derive(Debug, Default)]
pub struct ServerMessages {
    by_lua_key: HashMap<String, u32>,
}

impl ServerMessages {
    /// A key on two rows fails the load, as official `rewriteServerMessageExcelConfig` does.
    pub fn from_rows(path: &str, rows: &[ServerMessageRow]) -> Result<Self, PackError> {
        let mut by_lua_key = HashMap::new();
        for (row, server_message) in rows.iter().enumerate() {
            let keys = server_message.lua_keys.iter();
            for key in keys.filter(|key| !key.is_empty()) {
                let Some(first) = by_lua_key.insert(key.clone(), server_message.id) else {
                    continue;
                };
                let message = format!("lua key {key} is also server message {first}");
                let path = path.to_owned();
                return Err(PackError::Invalid { path, row, message });
            }
        }

        Ok(Self { by_lua_key })
    }

    pub fn by_lua_key(&self, key: &str) -> Option<u32> {
        self.by_lua_key.get(key).copied()
    }

    pub fn len(&self) -> usize {
        self.by_lua_key.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_lua_key.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(json: &str) -> Vec<ServerMessageRow> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn each_lua_key_of_a_row_names_its_message() {
        let rows = rows(
            r#"[{"id": 1, "luaKeys": "GUEST_CHALLENGING"},
                {"id": 6, "luaKeys": "ROGUE_FREE_TRIGGER_RUNE,ROGUE_FREE_REFRESH_CARD"},
                {"id": 9, "contentTextMapHash": 727357184}]"#,
        );
        let messages = ServerMessages::from_rows(SERVER_MESSAGE_EXCEL, &rows).unwrap();

        assert_eq!(messages.by_lua_key("GUEST_CHALLENGING"), Some(1));
        assert_eq!(messages.by_lua_key("ROGUE_FREE_TRIGGER_RUNE"), Some(6));
        assert_eq!(messages.by_lua_key("ROGUE_FREE_REFRESH_CARD"), Some(6));
        assert_eq!(messages.by_lua_key(""), None);
        assert_eq!(messages.len(), 3);
    }

    #[test]
    fn a_lua_key_list_reads_as_its_joined_string_does() {
        let rows = rows(
            r#"[{"id": 6, "luaKeys": ["ROGUE_FREE_TRIGGER_RUNE", "ROGUE_FREE_REFRESH_CARD"]}]"#,
        );
        let messages = ServerMessages::from_rows(SERVER_MESSAGE_EXCEL, &rows).unwrap();

        assert_eq!(messages.by_lua_key("ROGUE_FREE_TRIGGER_RUNE"), Some(6));
        assert_eq!(messages.by_lua_key("ROGUE_FREE_REFRESH_CARD"), Some(6));
        assert_eq!(messages.len(), 2);
    }

    #[test]
    fn a_malformed_lua_keys_value_reads_as_no_keys_and_keeps_the_rest() {
        let rows = rows(
            r#"[{"id": 1, "luaKeys": 7}, {"id": 2, "luaKeys": [3]},
                {"id": 9, "luaKeys": "HOMEOWRLD_DUPLICATE_GALLERY"}]"#,
        );
        let messages = ServerMessages::from_rows(SERVER_MESSAGE_EXCEL, &rows).unwrap();

        assert_eq!(messages.by_lua_key("HOMEOWRLD_DUPLICATE_GALLERY"), Some(9));
        assert_eq!(messages.len(), 1);
    }

    #[test]
    fn a_lua_key_on_two_rows_is_an_error_naming_the_key() {
        let rows = rows(
            r#"[{"id": 1, "luaKeys": "LEVEL_SETTLING"}, {"id": 3, "luaKeys": "LEVEL_SETTLING"}]"#,
        );
        let error = ServerMessages::from_rows(SERVER_MESSAGE_EXCEL, &rows).unwrap_err();

        assert!(error.to_string().contains("LEVEL_SETTLING"), "{error}");
    }
}
