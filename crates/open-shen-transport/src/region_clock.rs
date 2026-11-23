//! The region's admin clock offset, followed from sdk's `clock/<region>` setting.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use open_shen_types::{Retcode, UnixMillis};
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::catalogue::sdk;
use crate::proto::{ListSettingsReq, ListSettingsRsp, SettingChangedNotify};
use crate::{Broker, BrokerError, ClockSetting, Context, Scope, Subscription, clock_key};

const RELOAD_INTERVAL: Duration = Duration::from_secs(60);

/// Shared by every clone, so one setting moves every reader.
#[derive(Clone, Debug, Default)]
pub struct ClockOffset(Arc<AtomicI64>);

impl ClockOffset {
    pub fn get(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }

    /// Returns the offset it replaces.
    pub fn swap(&self, offset_ms: i64) -> i64 {
        self.0.swap(offset_ms, Ordering::Relaxed)
    }

    /// Saturates at 1970, which `UnixMillis` cannot go below.
    pub fn shift(&self, at: UnixMillis) -> UnixMillis {
        UnixMillis(at.0.saturating_add_signed(self.get()))
    }

    /// The system clock plus the offset: what the region's game rules read as now.
    pub fn now(&self) -> UnixMillis {
        self.shift(UnixMillis::now())
    }
}

/// Lists the setting at once and every 60 s, applying each change between, until `stop`.
pub async fn follow_clock(
    broker: Broker,
    offset: ClockOffset,
    mut changes: Subscription<SettingChangedNotify>,
    stop: CancellationToken,
) {
    let Scope::Region(region) = broker.scope() else {
        warn!("a process outside a region has no region clock to follow");
        return;
    };
    let key = clock_key(region);
    let route = broker.route(&sdk::SETTING_LIST);
    let request = ListSettingsReq {
        prefix: key.clone(),
        ..ListSettingsReq::default()
    };
    let context = Context::default();

    let mut reload = tokio::time::interval(RELOAD_INTERVAL);
    reload.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut feed = true;
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            _ = reload.tick() => {
                let listed = tokio::select! {
                    () = stop.cancelled() => return,
                    listed = broker.request(&route, &request, &context) => listed,
                };
                if let Some(value_json) = listed_value(&key, listed) {
                    apply(&offset, &value_json);
                }
            }
            change = changes.next(), if feed => match change {
                Some(change) => {
                    let setting = change.message.setting.filter(|setting| setting.key == key);
                    if let Some(setting) = setting {
                        apply(&offset, &setting.value_json);
                    }
                }
                None => {
                    warn!("sdk's setting change feed ended; the clock follows the 60 s list only");
                    feed = false;
                }
            },
        }
    }
}

/// The stored value, empty when none is; `None` when sdk did not answer, so the offset stays.
fn listed_value(key: &str, listed: Result<ListSettingsRsp, BrokerError>) -> Option<String> {
    let reply = match listed {
        Ok(reply) if Retcode(reply.retcode) == Retcode::SUCC => reply,
        Ok(reply) => {
            warn!("sdk answered the clock list with {}", reply.retcode);
            return None;
        }
        Err(error) => {
            warn!("sdk did not list the clock: {error}");
            return None;
        }
    };

    let stored = reply
        .settings
        .into_iter()
        .find(|setting| setting.key == key);
    Some(stored.map(|setting| setting.value_json).unwrap_or_default())
}

/// A change to a non-zero offset logs at `warn!`; an unreadable value keeps the offset.
fn apply(offset: &ClockOffset, value_json: &str) {
    let offset_ms = match ClockSetting::offset_of(value_json) {
        Ok(offset_ms) => offset_ms,
        Err(error) => {
            warn!("the clock setting {value_json:?} does not read, the offset stays: {error}");
            return;
        }
    };
    if offset.swap(offset_ms) == offset_ms {
        return;
    }

    if offset_ms == 0 {
        info!("the region clock is back to real time");
    } else {
        warn!(
            "the region clock runs {:+}s from real time, so game rules read a moved clock",
            offset_ms / 1000
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_clone_reads_one_offset_and_a_shift_never_goes_below_1970() {
        let offset = ClockOffset::default();
        let reader = offset.clone();

        assert_eq!(offset.swap(-400), 0);
        let back = reader.shift(UnixMillis(1_000));
        offset.swap(i64::MIN);

        assert_eq!(back, UnixMillis(600));
        assert_eq!(reader.shift(UnixMillis(1_000)), UnixMillis(0));
        assert_eq!(reader.get(), i64::MIN);
    }

    #[test]
    fn an_unreadable_setting_keeps_the_offset_and_an_empty_one_is_real_time() {
        let offset = ClockOffset::default();

        apply(&offset, r#"{"offset_ms":86400000}"#);
        apply(&offset, r#"{"offset_ms":1.5}"#);
        let kept = offset.get();
        apply(&offset, "");

        assert_eq!(kept, 86_400_000);
        assert_eq!(offset.get(), 0);
    }
}
