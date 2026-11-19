//! The game's side of multi: partition addressing and the mail glue.

pub(crate) mod mail;
pub(crate) mod mailbox;

use open_shen_protobuf::Message;
use open_shen_transport::catalogue::node;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::ListServersReq;
use open_shen_transport::{Broker, Context, PartitionRpc, ServiceKind};
use open_shen_types::{Retcode, Uid};

/// `request` to the partition that owns `uid`, as the player's context.
pub(crate) async fn request_part<Q: Message, R: Message>(
    broker: &Broker,
    uid: Uid,
    rpc: &PartitionRpc<Q, R>,
    request: &Q,
) -> Result<R, String> {
    let partition = partition_of(broker, uid).await?;
    let route = broker.route_part(rpc, partition.0);
    let reply = broker
        .request(&route, request, &Context::for_player(uid))
        .await;
    reply.map_err(|error| error.to_string())
}

/// `uid`'s partition, from the count the region's multis register with node.
pub(crate) async fn partition_of(broker: &Broker, uid: Uid) -> Result<Partition, String> {
    let request = ListServersReq {
        kind: u32::from(ServiceKind::Multi as u8),
        ..ListServersReq::default()
    };
    let route = broker.route(&node::SERVER_LIST);
    let listed = broker
        .request(&route, &request, &Context::for_player(uid))
        .await;
    let rsp = listed.map_err(|error| format!("node did not list the multis: {error}"))?;
    if rsp.retcode != Retcode::SUCC.0 {
        return Err(format!("node answered retcode {}", rsp.retcode));
    }

    let map = PartitionMap::from_servers(&rsp.servers);
    map.map(|map| map.of_uid(uid))
        .ok_or_else(|| "no multi registered a partition count".to_owned())
}
