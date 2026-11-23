//! Follows sdk's `clock/<region>` setting into the runtime clock's offset.

use std::time::Duration;

use open_shen_transport::catalogue::sdk;
use open_shen_transport::proto::{ListSettingsReq, ListSettingsRsp, SettingChangedNotify};
use open_shen_transport::{
    Broker, BrokerError, ClockSetting, Context, Scope, Subscription, clock_key,
};
use open_shen_types::Retcode;
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use super::RuntimeClock;

const RELOAD_INTERVAL: Duration = Duration::from_secs(60);

/// Lists the setting at once and every 60 s, applying each change between, until `stop`.
pub(crate) async fn follow(
    broker: Broker,
    clock: RuntimeClock,
    mut changes: Subscription<SettingChangedNotify>,
    stop: CancellationToken,
) {
    let Scope::Region(region) = broker.scope() else {
        warn!("a game outside a region has no region clock to follow");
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
                    apply(&clock, &value_json);
                }
            }
            change = changes.next(), if feed => match change {
                Some(change) => {
                    let setting = change.message.setting.filter(|setting| setting.key == key);
                    if let Some(setting) = setting {
                        apply(&clock, &setting.value_json);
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
fn apply(clock: &RuntimeClock, value_json: &str) {
    let offset_ms = match ClockSetting::offset_of(value_json) {
        Ok(offset_ms) => offset_ms,
        Err(error) => {
            warn!("the clock setting {value_json:?} does not read, the offset stays: {error}");
            return;
        }
    };
    if clock.set_offset_ms(offset_ms) == offset_ms {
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
