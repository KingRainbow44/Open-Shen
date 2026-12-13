//! The `host` imports: the plugin's context, its subscriptions, timers, logs and local posts.

use std::time::Instant;

use rand_core::Rng;

use crate::imports::game;
use crate::imports::messages::{ToWorld, check_sizes, service_kind};
use crate::imports::peers::{region, wit_service};
use crate::instance::service::timer_delay;
use crate::instance::state::InstanceState;
use crate::plugin::registrations::{check_node, event_node};
use crate::wit::events::{CheckKind, EventKind, Mode};
use crate::wit::host::{self, LocalTarget, LogLevel, PluginContext, TimerRepeat};
use crate::wit::messages::{Message, Sender};
use crate::wit::types::{self, HostError, InstanceKind, Peer, SandboxGrants};

impl InstanceState {
    /// The operator's folders and network reach the service instance only, the environment all.
    fn sandbox_grants(&self) -> SandboxGrants {
        let grants = self.plugin().sandbox.grants();
        if matches!(self.kind(), InstanceKind::Service) {
            return grants;
        }

        SandboxGrants {
            filesystem: Vec::new(),
            network: Vec::new(),
            env: grants.env,
        }
    }

    fn sender(&self) -> Sender {
        let identity = self.plugin().identity();
        Sender {
            plugin: self.plugin().id().to_string(),
            service: wit_service(identity.kind),
            server_id: identity.id.get(),
            region: region(&identity.scope),
            incarnation: identity.incarnation.get(),
            world: self.world,
        }
    }
}

impl host::Host for InstanceState {
    fn context(&mut self) -> PluginContext {
        let identity = self.plugin().identity();
        let manifest = self.code().manifest();
        PluginContext {
            plugin: manifest.id.to_string(),
            plugin_version: manifest.version.clone(),
            api: manifest.api.to_string(),
            service: wit_service(identity.kind),
            server_id: identity.id.get(),
            region: region(&identity.scope),
            incarnation: identity.incarnation.get(),
            instance: self.kind(),
            world: self.world,
            sandbox: self.sandbox_grants(),
        }
    }

    fn peers(&mut self, kind: types::ServiceKind) -> Vec<Peer> {
        self.plugin().messaging.peers().of(service_kind(kind))
    }

    fn subscribe(&mut self, kind: EventKind, mode: Mode) -> Result<(), HostError> {
        self.registering()?;
        let node = event_node(kind);
        self.require(node)?;
        if !self.plugin().raises(kind) {
            let service = self.plugin().identity().kind.label();
            return Err(HostError::Unavailable(format!(
                "{service} never raises `{node}`"
            )));
        }
        self.code().registrations_mut().subscribe(kind, mode);

        Ok(())
    }

    fn subscribe_check(&mut self, kind: CheckKind) -> Result<(), HostError> {
        self.registering()?;
        self.require(check_node(kind))?;
        self.code().registrations_mut().subscribe_check(kind);

        Ok(())
    }

    fn log(&mut self, level: LogLevel, message: String) {
        self.plugin().log.line(level, &message);
    }

    fn now_ms(&mut self) -> u64 {
        (self.clock)()
    }

    fn random_u64(&mut self) -> u64 {
        self.rng.next_u64()
    }

    /// A world or thread instance's timer runs on the world's clock, through the game.
    fn set_timer(
        &mut self,
        delay_ms: u64,
        repeat: TimerRepeat,
        tag: u64,
    ) -> Result<u64, HostError> {
        if !matches!(self.kind(), InstanceKind::Service) {
            return (game::imports(self.kind())?.set_timer)(delay_ms, repeat, tag);
        }

        let delay = timer_delay(delay_ms, repeat);
        self.timers
            .set(Instant::now(), delay, repeat, tag)
            .ok_or_else(|| HostError::LimitReached("timers".into()))
    }

    fn cancel_timer(&mut self, id: u64) {
        match game::imports(self.kind()) {
            Ok(imports) => (imports.cancel_timer)(id),
            Err(_) => self.timers.cancel(id),
        }
    }

    fn post_local(
        &mut self,
        to: LocalTarget,
        channel: String,
        payload: Vec<u8>,
    ) -> Result<(), HostError> {
        check_sizes(&channel, &payload)?;
        self.mutate()?;

        let message = Message { sender: self.sender(), channel, payload };
        match to {
            LocalTarget::Service => self.plugin().post_to_service(message),
            LocalTarget::World(world) => {
                self.plugin()
                    .post_to_world(world, None, ToWorld::Message(message))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_bootstrap::MountConfig;

    use super::*;
    use crate::instance::service::REPEAT_FLOOR;
    use crate::testing::{Loaded, open_network, state};
    use crate::wit::host::Host as _;

    #[test]
    fn only_the_service_instance_is_told_of_the_operators_folders_and_network() {
        let loaded = Loaded::with("state-context-sandbox", "noop", &[], |operator| {
            open_network(operator);
            operator.sandbox.env = vec!["OPEN_SHEN_UNSET".into()];
            operator.sandbox.filesystem = vec![MountConfig {
                path: std::env::temp_dir(),
                mount: "/tmp".into(),
                write: false,
            }];
        });
        let told = |kind| state(&loaded.host, "noop", kind).context().sandbox;

        for kind in [
            InstanceKind::World(1),
            InstanceKind::Thread(1),
            InstanceKind::Worker(0),
        ] {
            let sandbox = told(kind);
            assert!(sandbox.filesystem.is_empty(), "{kind:?}");
            assert!(sandbox.network.is_empty(), "{kind:?}");
            assert_eq!(sandbox.env, ["OPEN_SHEN_UNSET"], "{kind:?}");
        }
        let service = told(InstanceKind::Service);
        assert_eq!(service.filesystem.len(), 1);
        assert_eq!(service.network, ["*"]);
    }

    #[test]
    fn a_service_instances_repeating_timer_waits_at_least_the_repeat_floor() {
        let loaded = Loaded::new("state-timer-floor", "noop", &[]);
        let mut service = state(&loaded.host, "noop", InstanceKind::Service);
        let armed = Instant::now();

        service.set_timer(1, TimerRepeat::Every, 7).unwrap();

        let due = service.timers.next_due().unwrap();
        assert!(due >= armed + REPEAT_FLOOR);
        service.timers.take_due(due);
        assert_eq!(service.timers.next_due(), Some(due + REPEAT_FLOOR));
    }
}
