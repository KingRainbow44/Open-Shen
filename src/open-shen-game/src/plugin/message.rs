//! Plugin messages and request replies on their way to a world instance.

use std::sync::Arc;

use open_shen_ecs::prelude::World;
use open_shen_plugin_host::wit::types::HostError;
use open_shen_plugin_host::{PluginId, ToWorld, WorldPost};
use open_shen_transport::{Broker, BrokerError};

use super::{GamePlugins, world};
use crate::runtime::{InboundError, WorldCall, WorldDirectory};

impl GamePlugins {
    /// Links the plugins to the broker, posting to the worlds `directory` lists.
    pub(crate) async fn connect(
        &self,
        broker: &Broker,
        directory: Arc<WorldDirectory>,
    ) -> Result<(), BrokerError> {
        let ids: Vec<PluginId> = self
            .host
            .plugins()
            .iter()
            .map(|plugin| plugin.id().clone())
            .collect();
        let post: WorldPost = Box::new(move |plugin, world, asker, delivery| {
            let index = ids.iter().position(|id| id == plugin);
            let plugin = index.ok_or(HostError::NotLoaded)?;
            post(&directory, plugin, world, asker, delivery)
        });

        self.host.connect(broker, Some(post)).await
    }
}

fn post(
    directory: &WorldDirectory,
    plugin: usize,
    world: u64,
    asker: Option<u32>,
    delivery: ToWorld,
) -> Result<(), HostError> {
    let handle = directory.by_task(world).ok_or(HostError::NotFound)?;

    let call: WorldCall = Box::new(move |cx| deliver(cx.world, plugin, asker, &delivery));
    handle.try_run(call).map_err(|error| match error {
        InboundError::Full => HostError::LimitReached("world inbox".into()),
        InboundError::Gone => HostError::NotFound,
    })
}

fn deliver(world: &mut World, plugin: usize, asker: Option<u32>, delivery: &ToWorld) {
    // A fault is logged and counted by the instance.
    let _ = world::call_on(world, plugin, asker, |instance| instance.deliver(delivery));
}
