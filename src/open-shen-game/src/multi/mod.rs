//! The game's side of multi: `ServerCalls`, multi's pushes, the mail, social, calendar, duel glue.

#[cfg(feature = "feature-home")]
pub(crate) mod blueprint;
#[cfg(any(
    feature = "feature-activity",
    feature = "feature-gacha",
    feature = "feature-shop"
))]
pub(crate) mod calendar;
#[cfg(feature = "feature-gcg")]
pub(crate) mod gcg;
pub(crate) mod mail;
pub(crate) mod matching;
pub(crate) mod mp;
pub(crate) mod push;
#[cfg(feature = "feature-social")]
pub(crate) mod social;

use std::future::Future;

use open_shen_ecs::prelude::{Resource, World};
use open_shen_protobuf::Message;
use open_shen_transport::catalogue::node;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::ListServersReq;
use open_shen_transport::{Broker, Context, PartitionRpc, PartitionTopic, ServiceKind, Topic};
use open_shen_types::{Retcode, Uid};
use tokio_util::task::TaskTracker;
use tracing::debug;

use crate::runtime::{WorldCx, WorldHandle};

/// Multi calls from one world, inserted by its task, with the replies coming back to that world.
#[derive(Resource, Clone)]
pub(crate) struct ServerCalls {
    broker: Broker,
    world: WorldHandle,
    tasks: TaskTracker,
}

impl ServerCalls {
    pub(crate) fn new(broker: Broker, world: WorldHandle, tasks: TaskTracker) -> Self {
        Self { broker, world, tasks }
    }

    /// Sends now to `owner`'s partition, then runs `then` on this world with the reply.
    pub(crate) fn call<Q, R>(
        &self,
        rpc: &'static PartitionRpc<Q, R>,
        owner: Uid,
        request: Q,
        then: impl FnOnce(&mut WorldCx<'_>, Result<R, String>) + Send + 'static,
    ) where
        Q: Message + Send + Sync + 'static,
        R: Message + Send + 'static,
    {
        let calls = self.clone();
        self.spawn_then(
            async move { calls.request(owner, rpc, &request).await },
            then,
        );
    }

    /// Runs `task` off the world, then `then` on this world with its output.
    pub(crate) fn spawn_then<T: Send + 'static>(
        &self,
        task: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(&mut WorldCx<'_>, T) + Send + 'static,
    ) {
        let world = self.world.clone();
        self.tasks.spawn(async move {
            let output = task.await;
            if let Err(error) = world.run(move |cx| then(cx, output)).await {
                debug!("multi reply dropped: {error}");
            }
        });
    }

    /// `request` to the partition that owns `owner`, as that player's context.
    pub(crate) async fn request<Q: Message, R: Message>(
        &self,
        owner: Uid,
        rpc: &PartitionRpc<Q, R>,
        request: &Q,
    ) -> Result<R, String> {
        self.request_as(owner, owner, rpc, request).await
    }

    /// `request` to the partition that owns `owner`, as `caller`'s context.
    pub(crate) async fn request_as<Q: Message, R: Message>(
        &self,
        caller: Uid,
        owner: Uid,
        rpc: &PartitionRpc<Q, R>,
        request: &Q,
    ) -> Result<R, String> {
        self.request_keyed(caller, owner.0, rpc, request).await
    }

    /// `request` to the partition that owns `key`, a uid's number or a duel id.
    pub(crate) async fn request_keyed<Q: Message, R: Message>(
        &self,
        caller: Uid,
        key: u32,
        rpc: &PartitionRpc<Q, R>,
        request: &Q,
    ) -> Result<R, String> {
        let context = Context::for_player(caller);
        let partition = partition_of(&self.broker, key, &context).await?;
        let route = self.broker.route_part(rpc, partition.0);
        let reply = self.broker.request(&route, request, &context).await;

        reply.map_err(|error| error.to_string())
    }

    /// `request` to the region-wide partition, as `caller`'s context.
    pub(crate) async fn request_region<Q: Message, R: Message>(
        &self,
        caller: Uid,
        rpc: &PartitionRpc<Q, R>,
        request: &Q,
    ) -> Result<R, String> {
        let context = Context::for_player(caller);
        let route = self.broker.route_part(rpc, PartitionMap::REGION.0);
        let reply = self.broker.request(&route, request, &context).await;

        reply.map_err(|error| error.to_string())
    }

    /// `message` on `topic` of the region-wide partition, as `caller`'s context.
    pub(crate) async fn publish_region<M: Message>(
        &self,
        caller: Uid,
        topic: &PartitionTopic<M>,
        message: &M,
    ) -> Result<(), String> {
        let context = Context::for_player(caller);
        let route = self.broker.topic_part(topic, PartitionMap::REGION.0);
        let sent = self.broker.publish(&route, message, &context).await;

        sent.map_err(|error| error.to_string())
    }

    /// `message` on a node topic, as `caller`'s context.
    pub(crate) async fn publish_node<M: Message>(
        &self,
        caller: Uid,
        topic: &Topic<M>,
        message: &M,
    ) -> Result<(), String> {
        let context = Context::for_player(caller);
        let route = self.broker.topic(topic);
        let sent = self.broker.publish(&route, message, &context).await;

        sent.map_err(|error| error.to_string())
    }

    /// `message` on `topic` of the partition that owns `owner`, as `caller`'s context.
    #[cfg(feature = "feature-social")]
    pub(crate) async fn publish<M: Message>(
        &self,
        caller: Uid,
        owner: Uid,
        topic: &open_shen_transport::PartitionTopic<M>,
        message: &M,
    ) -> Result<(), String> {
        self.publish_keyed(caller, owner.0, topic, message).await
    }

    /// `message` on `topic` of the partition that owns `key`, a uid's number or a duel id.
    #[cfg(any(feature = "feature-gcg", feature = "feature-social"))]
    pub(crate) async fn publish_keyed<M: Message>(
        &self,
        caller: Uid,
        key: u32,
        topic: &open_shen_transport::PartitionTopic<M>,
        message: &M,
    ) -> Result<(), String> {
        let context = Context::for_player(caller);
        let partition = partition_of(&self.broker, key, &context).await?;
        let route = self.broker.topic_part(topic, partition.0);
        let sent = self.broker.publish(&route, message, &context).await;

        sent.map_err(|error| error.to_string())
    }

    /// This game's own id, which multi binds a returning duel seat to.
    #[cfg(feature = "feature-gcg")]
    pub(crate) fn server_id(&self) -> open_shen_transport::ServerId {
        self.broker.identity().id
    }
}

/// The world's `ServerCalls`, which every world task inserts before any plugin runs.
pub(crate) fn calls(world: &World) -> ServerCalls {
    world.resource::<ServerCalls>().clone()
}

/// `key`'s partition, from the count the region's multis register with node.
pub(crate) async fn partition_of(
    broker: &Broker,
    key: u32,
    context: &Context,
) -> Result<Partition, String> {
    let request = ListServersReq {
        kind: u32::from(ServiceKind::Multi as u8),
        ..ListServersReq::default()
    };

    let route = broker.route(&node::SERVER_LIST);
    let listed = broker.request(&route, &request, context).await;
    let rsp = listed.map_err(|error| format!("node did not list the multis: {error}"))?;
    if rsp.retcode != Retcode::SUCC.0 {
        return Err(format!("node answered retcode {}", rsp.retcode));
    }

    let map = PartitionMap::from_servers(&rsp.servers);

    map.map(|map| map.of_key(key))
        .ok_or_else(|| "no multi registered a partition count".to_owned())
}
