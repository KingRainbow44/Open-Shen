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
        let post: WorldPost = Box::new(move |plugin, world, delivery| {
            let index = ids.iter().position(|id| id == plugin);
            post(
                &directory,
                index.ok_or(HostError::NotLoaded)?,
                world,
                delivery,
            )
        });

        self.host.connect(broker, Some(post)).await
    }
}

fn post(
    directory: &WorldDirectory,
    plugin: usize,
    world: u64,
    delivery: ToWorld,
) -> Result<(), HostError> {
    let mut handles = directory.handles().into_iter();
    let handle = handles.find(|handle| handle.id().get() == world);
    let handle = handle.ok_or(HostError::NotFound)?;

    let call: WorldCall = Box::new(move |cx| deliver(cx.world, plugin, &delivery));
    handle.try_run(call).map_err(|error| match error {
        InboundError::Full => HostError::LimitReached("world inbox".into()),
        InboundError::Gone => HostError::NotFound,
    })
}

fn deliver(world: &mut World, plugin: usize, delivery: &ToWorld) {
    // A fault is logged and counted by the instance.
    let _ = world::call(world, plugin, |instance| instance.deliver(delivery));
}
