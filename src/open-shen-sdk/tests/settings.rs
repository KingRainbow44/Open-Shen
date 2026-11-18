use std::sync::Arc;

use open_shen_data::{DatabaseConfig, Store};
use open_shen_sdk::settings::{SettingError, SettingKey, Settings};
use open_shen_types::UnixMillis;

const NOW: UnixMillis = UnixMillis(1_000_000_000);

async fn settings() -> Settings {
    let config = DatabaseConfig {
        url: "sqlite::memory:".into(),
        ..DatabaseConfig::default()
    };
    Settings::new(Arc::new(Store::connect(&config).await.unwrap()))
}

fn key(text: &str) -> SettingKey {
    SettingKey::parse(text).unwrap()
}

#[tokio::test]
async fn a_setting_put_is_listed_by_prefix() {
    let settings = settings().await;
    let window = r#"{"begin":1763300000,"end":1763303600}"#;
    let put = settings
        .put(&key("maintenance/dev"), Some(window), "console 1", NOW)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (put.value.as_str(), put.updated_by.as_str()),
        (window, "console 1")
    );
    settings
        .put(&key("maintenance/eu"), Some("{}"), "console 1", NOW)
        .await
        .unwrap();
    settings
        .put(&key("other"), Some("1"), "console 1", NOW)
        .await
        .unwrap();
    let listed: Vec<String> = settings
        .list("maintenance/")
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.key)
        .collect();
    assert_eq!(listed, ["maintenance/dev", "maintenance/eu"]);
    assert_eq!(settings.list("").await.unwrap().len(), 3);
    assert_eq!(settings.list("maintenance/dev").await.unwrap()[0], put);
}

#[tokio::test]
async fn an_empty_setting_value_deletes_it() {
    let settings = settings().await;
    let maintenance = key("maintenance/dev");
    settings
        .put(&maintenance, Some("{}"), "console 1", NOW)
        .await
        .unwrap();
    let deleted = settings.put(&maintenance, None, "console 1", NOW).await;
    assert!(deleted.unwrap().is_none());
    assert!(settings.list("").await.unwrap().is_empty());
}

#[tokio::test]
async fn a_refused_value_leaves_the_stored_one() {
    let settings = settings().await;
    let maintenance = key("maintenance/dev");
    settings
        .put(&maintenance, Some("{}"), "console 1", NOW)
        .await
        .unwrap();
    let refused = settings
        .put(&maintenance, Some("{"), "console 1", NOW)
        .await;
    assert!(matches!(refused, Err(SettingError::NotJson(_))));
    assert_eq!(settings.list("").await.unwrap()[0].value, "{}");
}
