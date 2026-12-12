//! Counts each player's logins in the key-value table and tells the player the count.

use open_shen_plugin_sdk::prelude::*;

/// Each player's count lives under this prefix, watched so a check could read it locally.
const LOGINS: &str = "logins/";
/// A posted message on this channel counts its payload as a key, answering in `COUNT_KEY`.
const COUNT: &str = "count";
const COUNT_KEY: &str = "count";
/// Writes that may lose to another server's before the count gives up.
const ATTEMPTS: u32 = 8;

struct KvCounter;

impl Plugin for KvCounter {
    fn init(cx: &Init) -> Result<(), String> {
        cx.listen(EventKind::PlayerLoggedIn, Mode::Sync)?;
        storage::kv_watch(LOGINS).map_err(|error| format!("{error:?}"))
    }

    fn on_event(event: Event) {
        let Event::PlayerLoggedIn(login) = event else {
            return;
        };

        spawn(async move {
            let uid = login.uid;
            let line = match count(&format!("{LOGINS}{uid}")).await {
                Ok(logins) => format!("Login number {logins}."),
                Err(error) => {
                    host::log(
                        LogLevel::Warn,
                        &format!("logins of {uid} not counted: {error:?}"),
                    );
                    return;
                }
            };
            if let Err(error) = game::send_system_message(uid, &line) {
                host::log(LogLevel::Warn, &format!("no count for {uid}: {error:?}"));
            }
        });
    }

    fn on_message(message: Message) {
        if message.channel != COUNT {
            return;
        }

        spawn(async move {
            let key = String::from_utf8_lossy(&message.payload).into_owned();
            let answer = match count(&key).await {
                Ok(count) => count.to_string(),
                Err(error) => format!("{error:?}"),
            };
            let _ = storage::local_set(COUNT_KEY, Some(answer.as_bytes()));
        });
    }
}

/// Adds one to the count under `key` with `kv-cas`, retrying when another write got there first.
async fn count(key: &str) -> Result<u64, HostError> {
    for _ in 0..ATTEMPTS {
        let row = later::kv_get(key).await?;
        let (expected, count) = match row {
            Some(row) => (Some(row.version), parse(&row.value) + 1),
            None => (None, 1),
        };
        if later::kv_cas(key, expected, Some(&count.to_le_bytes())).await? {
            return Ok(count);
        }
    }

    Err(HostError::Failed(format!("{key} kept changing")))
}

/// A count another build wrote in some other shape starts over.
fn parse(value: &[u8]) -> u64 {
    value.try_into().map_or(0, u64::from_le_bytes)
}

export_plugin!(KvCounter);
