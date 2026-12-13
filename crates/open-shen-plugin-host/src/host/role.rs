//! What a role with neither worlds nor gate workers asks of its plugins' service instances.

use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use open_shen_bootstrap::PluginsConfig;
use open_shen_transport::{Broker, BrokerError};
use open_shen_types::UnixMillis;
use tracing::info;

use crate::host::PluginHost;
use crate::instance::Clock;
use crate::plugin::LoadedPlugin;
use crate::plugin::series::DEFERRED_DROPPED;
use crate::wit::events::{Check, CheckKind, Event, EventKind, Replacement, Verdict};

/// Past this a service instance's verdict counts as lost, and the action goes ahead.
const CHECK_WAIT: Duration = Duration::from_secs(1);

impl PluginHost {
    /// Loads the role's plugins on a blocking thread and links them to `broker`.
    ///
    /// None when no plugin loaded, so the role never asks.
    pub async fn start(
        config: &PluginsConfig,
        broker: &Broker,
        raised: &'static [EventKind],
    ) -> Result<Option<Arc<Self>>, BrokerError> {
        if config.enabled.is_empty() {
            return Ok(None);
        }

        let (config, identity) = (config.clone(), broker.identity().clone());
        let clock: Clock = Arc::new(|| UnixMillis::now().0);
        let loading =
            tokio::task::spawn_blocking(move || Self::new(&config, &identity, clock, raised));
        // Nothing aborts the load, so a join error is a panic.
        let host = loading
            .await
            .unwrap_or_else(|error| std::panic::resume_unwind(error.into_panic()));
        let role = broker.identity().kind.label();
        // Info, not warn: in one process most roles have no plugin of their own.
        if host.is_empty() {
            info!("no enabled plugin runs in {role}");
            return Ok(None);
        }

        info!(count = host.plugins().len(), "plugins loaded for {role}");
        host.connect(broker, None).await?;

        Ok(Some(Arc::new(host)))
    }

    /// Queues the event for each listener's service instance; nothing is built unheard.
    pub fn raise(&self, kind: EventKind, build: impl FnOnce() -> Event) {
        raise(&self.plugins, kind, build);
    }

    pub fn listens(&self, kind: EventKind) -> bool {
        self.plugins
            .iter()
            .any(|plugin| plugin.with_registrations(|r| r.event_mode(kind).is_some()))
    }

    pub fn answers(&self, kind: CheckKind) -> bool {
        self.plugins
            .iter()
            .any(|plugin| plugin.with_registrations(|r| r.answers_check(kind)))
    }

    /// Asks each answering service instance, highest priority first, until one denies.
    ///
    /// Blocks up to `CHECK_WAIT` per plugin. Ok holds the check with each replacement applied.
    pub fn ask_blocking(&self, mut check: Check) -> Result<Check, String> {
        let kind = kind_of(&check);
        for plugin in &self.plugins {
            if !plugin.with_registrations(|r| r.answers_check(kind)) {
                continue;
            }
            let Some(service) = self.service(plugin.id()) else {
                continue;
            };

            let (answer, verdict) = mpsc::channel();
            let asked = check.clone();
            let posted = service.run(move |instance| {
                let _ = answer.send(instance.on_check(&asked));
            });
            if posted.is_err() {
                continue;
            }

            // A full queue, a fault or a late verdict allows, so a broken plugin locks no one out.
            match verdict.recv_timeout(CHECK_WAIT) {
                Ok(Verdict::Deny(reason)) => return Err(reason),
                Ok(Verdict::Replace(replacement)) => replace(&mut check, replacement),
                Ok(Verdict::Allow) | Err(_) => {}
            }
        }

        Ok(check)
    }

    /// `ask_blocking` on a blocking thread, so no async worker waits on a plugin.
    pub async fn ask(self: &Arc<Self>, check: Check) -> Result<Check, String> {
        if !self.answers(kind_of(&check)) {
            return Ok(check);
        }

        let host = Arc::clone(self);
        let asked = tokio::task::spawn_blocking(move || host.ask_blocking(check));
        // Nothing aborts the ask, so a join error is a panic.
        asked
            .await
            .unwrap_or_else(|error| std::panic::resume_unwind(error.into_panic()))
    }
}

pub(crate) fn raise(plugins: &[Arc<LoadedPlugin>], kind: EventKind, build: impl FnOnce() -> Event) {
    let listening: Vec<&Arc<LoadedPlugin>> = plugins
        .iter()
        .filter(|plugin| plugin.with_registrations(|r| r.event_mode(kind).is_some()))
        .collect();
    if listening.is_empty() {
        return;
    }

    let event = build();
    for plugin in listening {
        let event = event.clone();
        let queued = plugin.run_on_service(move |instance| {
            // A fault is logged and counted by the instance.
            let _ = instance.on_event(&event);
        });
        if queued.is_err() {
            let id = plugin.id().to_string();
            metrics::counter!(DEFERRED_DROPPED, "plugin" => id).increment(1);
        }
    }
}

fn kind_of(check: &Check) -> CheckKind {
    match check {
        Check::SceneEnter(_) => CheckKind::SceneEnter,
        Check::GachaPull(_) => CheckKind::GachaPull,
        Check::ChatSend(_) => CheckKind::ChatSend,
        Check::CommandRun(_) => CheckKind::CommandRun,
        Check::SessionToken(_) => CheckKind::SessionToken,
        Check::AccountLogin(_) => CheckKind::AccountLogin,
        Check::AccountRegister(_) => CheckKind::AccountRegister,
        Check::RegionList(_) => CheckKind::RegionList,
        Check::RegionCurrent(_) => CheckKind::RegionCurrent,
        Check::MailSend(_) => CheckKind::MailSend,
    }
}

/// A replacement the check defines no payload for is ignored, as the game ignores one.
fn replace(check: &mut Check, replacement: Replacement) {
    match (check, replacement) {
        (Check::ChatSend(line), Replacement::Text(text)) => line.text = text,
        (Check::RegionList(list), Replacement::Regions(regions)) => list.regions = regions,
        (Check::RegionCurrent(current), Replacement::Gate(gate)) => current.gate = gate,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::{Identity, InProcessBus, Scope, ServerId, ServiceKind};

    use super::*;
    use crate::fixtures::{Fixtures, command};
    use crate::testing::broker;
    use crate::wit::events::{Account, RegionEntry, RegionListRequest};

    /// Every `service_rules` registers its `heard` command.
    const HEARD: &str = "command.register";
    const LOGIN: &str = "check.sdk.account.login";
    const REGIONS: &str = "check.dispatch.region.list";
    const REGISTERED: &str = "event.sdk.account.registered";

    fn sdk() -> Identity {
        Identity::new(Scope::Global, ServiceKind::Sdk, ServerId::new(1).unwrap()).unwrap()
    }

    fn account(name: &str) -> Check {
        Check::AccountLogin(Account {
            account_id: "7".into(),
            name: name.into(),
            address: "10.1.2.3".into(),
        })
    }

    fn regions(names: &[&str]) -> Check {
        let entry = |name: &&str| RegionEntry {
            name: (*name).to_owned(),
            title: (*name).to_owned(),
            dispatch_url: String::new(),
        };
        Check::RegionList(RegionListRequest {
            address: "10.1.2.3".into(),
            version: "OSRELWin7.2.0".into(),
            regions: names.iter().map(entry).collect(),
        })
    }

    fn names(check: &Check) -> Vec<&str> {
        let Check::RegionList(list) = check else {
            panic!("{check:?}");
        };

        list.regions
            .iter()
            .map(|region| region.name.as_str())
            .collect()
    }

    #[test]
    fn the_first_deny_stops_the_chain() {
        let fixtures = Fixtures::new("role-deny")
            .add(
                "a_first",
                "service_rules",
                "sdk",
                &[HEARD, LOGIN],
                "deny login bob",
            )
            .add("b_second", "service_rules", "sdk", &[HEARD, LOGIN], "panic");
        let host = fixtures.host(&sdk(), &[]);

        // Six faults in a minute would trip the panicking plugin's breaker, had it been asked.
        for _ in 0..6 {
            let bob = host.ask_blocking(account("bob"));
            assert_eq!(bob.unwrap_err(), "this account may not log in");
        }

        assert!(!host.plugins()[1].is_disabled());
    }

    #[test]
    fn each_plugin_is_asked_with_the_replacement_before_it() {
        let fixtures = Fixtures::new("role-replace")
            .add(
                "a_first",
                "service_rules",
                "dispatch",
                &[HEARD, REGIONS],
                "hide region eu",
            )
            .add(
                "b_second",
                "service_rules",
                "dispatch",
                &[HEARD, REGIONS],
                "hide region us",
            );
        let dispatch = Identity::new(
            Scope::Global,
            ServiceKind::Dispatch,
            ServerId::new(1).unwrap(),
        )
        .unwrap();
        let host = fixtures.host(&dispatch, &[]);

        let asked = host.ask_blocking(regions(&["eu", "dev", "us"])).unwrap();

        assert_eq!(names(&asked), ["dev"]);
    }

    #[test]
    fn a_trapping_plugin_allows_and_the_next_is_still_asked() {
        let fixtures = Fixtures::new("role-trap")
            .add("a_first", "service_rules", "sdk", &[HEARD, LOGIN], "panic")
            .add(
                "b_second",
                "service_rules",
                "sdk",
                &[HEARD, LOGIN],
                "deny login bob",
            );
        let host = fixtures.host(&sdk(), &[]);

        assert!(host.ask_blocking(account("alice")).is_ok());
        assert!(host.ask_blocking(account("bob")).is_err());
    }

    #[test]
    fn no_answering_plugin_allows_without_asking() {
        let fixtures =
            Fixtures::new("role-none").add("rules", "service_rules", "sdk", &[HEARD], "");
        let host = fixtures.host(&sdk(), &[]);

        assert!(!host.answers(CheckKind::AccountLogin));
        assert!(host.ask_blocking(account("bob")).is_ok());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_async_ask_answers_as_the_blocking_one() {
        let fixtures = Fixtures::new("role-async").add(
            "rules",
            "service_rules",
            "sdk",
            &[HEARD, LOGIN],
            "deny login bob",
        );
        let host = Arc::new(fixtures.host(&sdk(), &[]));

        assert!(host.ask(account("bob")).await.is_err());
        assert!(host.ask(account("alice")).await.is_ok());
    }

    #[test]
    fn a_raised_event_reaches_the_listening_service_instance() {
        let raised = &[EventKind::AccountRegistered];
        let fixtures = Fixtures::new("role-raise").add(
            "rules",
            "service_rules",
            "sdk",
            &[HEARD, REGISTERED],
            "",
        );
        let host = fixtures.host(&sdk(), raised);
        let registered = Account {
            account_id: "7".into(),
            name: "bob".into(),
            address: "10.1.2.3".into(),
        };

        host.raise(EventKind::AccountRegistered, || {
            Event::AccountRegistered(registered)
        });

        assert_eq!(
            command(&host, "rules", "heard"),
            "registered bob from 10.1.2.3"
        );
    }

    #[test]
    fn an_event_no_plugin_listens_to_is_never_built() {
        let fixtures =
            Fixtures::new("role-unheard").add("rules", "service_rules", "sdk", &[HEARD], "");
        let host = fixtures.host(&sdk(), &[EventKind::AccountRegistered]);

        host.raise(EventKind::AccountRegistered, || {
            unreachable!("no plugin listens")
        });
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_role_with_nothing_enabled_starts_no_host() {
        let config = PluginsConfig::default();
        let bus = InProcessBus::new();

        let started = PluginHost::start(&config, &broker(&bus, 1), &[])
            .await
            .unwrap();

        assert!(started.is_none());
    }
}
