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
        .put(&key("maintenance/dev"), window, "console 1", NOW)
        .await
        .unwrap();
    assert_eq!(
        (put.value.as_str(), put.updated_by.as_str()),
        (window, "console 1")
    );

    settings
        .put(&key("maintenance/eu"), "{}", "console 1", NOW)
        .await
        .unwrap();
    settings
        .put(&key("other"), "1", "console 1", NOW)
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
async fn a_delete_says_whether_the_setting_existed() {
    let settings = settings().await;
    let maintenance = key("maintenance/dev");
    settings
        .put(&maintenance, "{}", "console 1", NOW)
        .await
        .unwrap();
    let deleted = settings.delete(&maintenance, "console 1", NOW).await;
    assert!(deleted.unwrap().is_some());
    assert!(settings.list("").await.unwrap().is_empty());
    let again = settings.delete(&maintenance, "console 1", NOW).await;
    assert_eq!(again.unwrap(), None);
}

#[tokio::test]
async fn a_refused_value_leaves_the_stored_one() {
    let settings = settings().await;
    let maintenance = key("maintenance/dev");
    settings
        .put(&maintenance, "{}", "console 1", NOW)
        .await
        .unwrap();
    let refused = settings.put(&maintenance, "{", "console 1", NOW).await;
    assert!(matches!(refused, Err(SettingError::NotJson(_))));
    assert_eq!(settings.list("").await.unwrap()[0].value, "{}");
}
