use open_shen_transport::catalogue::node;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{ListServersReq, ServerInfo};
use open_shen_transport::{Broker, Context, ServerId, ServiceKind};
use open_shen_types::Retcode;

use crate::MultiError;

/// `serve`, or every partition of the region when it is empty; ascending either way.
pub(crate) fn served(serve: &[Partition], map: PartitionMap) -> Vec<Partition> {
    if serve.is_empty() {
        return (0..map.count()).map(Partition).collect();
    }

    let mut served = serve.to_vec();
    served.sort_unstable();
    served
}

/// Refuses to start beside a multi that node lists with another partition count.
pub(crate) async fn check_count(broker: &Broker, map: PartitionMap) -> Result<(), MultiError> {
    let request = ListServersReq {
        kind: u32::from(ServiceKind::Multi as u8),
        ..ListServersReq::default()
    };
    let route = broker.route(&node::SERVER_LIST);
    let reply = broker
        .request(&route, &request, &Context::default())
        .await?;
    if Retcode(reply.retcode) != Retcode::SUCC {
        return Err(MultiError::ServerList(reply.retcode));
    }

    check_servers(&reply.servers, broker.identity().id, map)
}

/// Skips `own`: node may still list this id's previous incarnation, from before a count change.
fn check_servers(
    servers: &[ServerInfo],
    own: ServerId,
    configured: PartitionMap,
) -> Result<(), MultiError> {
    let others: Vec<ServerInfo> = servers
        .iter()
        .filter(|server| server.server_id != own.get())
        .cloned()
        .collect();
    match PartitionMap::from_servers(&others) {
        Some(region) if region != configured => Err(MultiError::PartitionCountMismatch {
            region: region.count(),
            configured: configured.count(),
        }),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use super::*;

    fn map(count: u16) -> PartitionMap {
        PartitionMap::new(NonZeroU16::new(count).unwrap())
    }

    fn multi(id: u32, count: u16) -> ServerInfo {
        ServerInfo {
            kind: u32::from(ServiceKind::Multi as u8),
            server_id: id,
            endpoints: vec![map(count).endpoint(&[Partition(0)])],
            ..ServerInfo::default()
        }
    }

    fn own() -> ServerId {
        ServerId::new(1).unwrap()
    }

    #[test]
    fn an_empty_serve_list_serves_every_partition_in_order() {
        let every = served(&[], map(3));
        assert_eq!(every, [Partition(0), Partition(1), Partition(2)]);
        let listed = served(&[Partition(2), Partition(0)], map(3));
        assert_eq!(listed, [Partition(0), Partition(2)]);
    }

    #[test]
    fn another_multi_with_a_different_count_is_a_mismatch() {
        let checked = check_servers(&[multi(2, 3)], own(), map(2));
        assert!(
            matches!(
                checked,
                Err(MultiError::PartitionCountMismatch {
                    region: 3,
                    configured: 2
                })
            ),
            "{checked:?}"
        );
    }

    #[test]
    fn a_matching_count_an_empty_region_or_our_own_old_entry_pass() {
        check_servers(&[multi(2, 2)], own(), map(2)).unwrap();
        check_servers(&[], own(), map(2)).unwrap();
        check_servers(&[multi(1, 3)], own(), map(2)).unwrap();
    }
}
