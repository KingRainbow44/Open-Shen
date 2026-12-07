use std::sync::Arc;

use open_shen_data::{DataError, SettingRow, Store};
use open_shen_types::UnixMillis;

const MAX_KEY_LEN: usize = 128;
const MAX_VALUE_LEN: usize = 16 * 1024;

/// `[a-z0-9_.-]+` segments joined by `/`, at most 128 bytes: `maintenance/<region>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingKey(String);

/// Runtime settings in sdk's database, stored and served without interpreting a value.
#[derive(Clone)]
pub struct Settings {
    store: Arc<Store>,
}

#[derive(Debug, thiserror::Error)]
pub enum SettingError {
    #[error("value is not JSON: {0}")]
    NotJson(String),
    #[error("value is {0} bytes, over 16 KiB")]
    TooLarge(usize),
    #[error("storage: {0}")]
    Store(#[from] DataError),
}

impl SettingKey {
    pub fn parse(raw: &str) -> Option<Self> {
        let shaped = raw.len() <= MAX_KEY_LEN
            && raw
                .split('/')
                .all(|segment| !segment.is_empty() && segment.bytes().all(is_key_byte));
        shaped.then(|| Self(raw.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Settings {
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }

    /// Keys starting with `prefix`, in key order.
    ///
    /// `""` lists every setting.
    pub async fn list(&self, prefix: &str) -> Result<Vec<SettingRow>, DataError> {
        self.store.list_settings(prefix).await
    }

    /// `value` must parse as JSON and be at most 16 KiB.
    ///
    /// The row comes back with its stored stamp.
    pub async fn put(
        &self,
        key: &SettingKey,
        value: &str,
        by: &str,
        now: UnixMillis,
    ) -> Result<SettingRow, SettingError> {
        check_value(value)?;

        let mut row = SettingRow {
            key: key.as_str().to_owned(),
            value: value.to_owned(),
            updated_at: now,
            updated_by: by.to_owned(),
        };
        row.updated_at = self.store.put_setting(&row).await?;

        Ok(row)
    }

    /// The stored stamp, never below the row's last.
    ///
    /// `None` when no such setting was stored.
    pub async fn delete(
        &self,
        key: &SettingKey,
        by: &str,
        now: UnixMillis,
    ) -> Result<Option<UnixMillis>, DataError> {
        self.store.delete_setting(key.as_str(), by, now).await
    }
}

fn check_value(value: &str) -> Result<(), SettingError> {
    if value.len() > MAX_VALUE_LEN {
        return Err(SettingError::TooLarge(value.len()));
    }

    serde_json::from_str::<serde::de::IgnoredAny>(value)
        .map(drop)
        .map_err(|error| SettingError::NotJson(error.to_string()))
}

fn is_key_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_.-".contains(&byte)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_keys_accept_slash_separated_segments_only() {
        for good in [
            "maintenance/dev",
            "a",
            "feature.flags/eu-1/x_y",
            &"a".repeat(128),
        ] {
            assert_eq!(SettingKey::parse(good).unwrap().as_str(), good);
        }
        for bad in [
            "",
            "/maintenance",
            "maintenance/",
            "maintenance//dev",
            "Maintenance/dev",
            "maintenance dev",
            "maintenance\\dev",
            &"a".repeat(129),
        ] {
            assert!(SettingKey::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_value_that_is_not_json_or_over_16_kib_is_refused() {
        assert!(check_value(r#"{"begin": 1763300000, "end": 1763303600}"#).is_ok());
        assert!(check_value("true").is_ok());
        assert!(matches!(
            check_value("{not json"),
            Err(SettingError::NotJson(_))
        ));
        assert!(matches!(check_value(""), Err(SettingError::NotJson(_))));
        let padding = "a".repeat(MAX_VALUE_LEN - 2);
        assert!(check_value(&format!("\"{padding}\"")).is_ok());
        let over = format!("\"{padding}a\"");
        assert!(matches!(
            check_value(&over),
            Err(SettingError::TooLarge(16_385))
        ));
    }
}
