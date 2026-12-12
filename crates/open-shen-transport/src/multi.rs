//! Uid partitions of a region's multi servers, the one addressing rule every caller uses.

use std::num::NonZeroU16;

use open_shen_types::Uid;

use crate::address::identity::ServiceKind;
use crate::proto::{Endpoint, ServerInfo};

/// Node stores it verbatim: `"<count>:<served list>"`, as in `"2:0,1"`.
pub const PARTITIONS_ENDPOINT: &str = "partitions";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Deserialize)]
#[serde(transparent)]
pub struct Partition(pub u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartitionMap {
    count: NonZeroU16,
}

impl PartitionMap {
    /// Serves the region-wide services and records.
    pub const REGION: Partition = Partition(0);

    /// A split region's virtual partitions; leases move them between instances.
    pub const SPLIT_DEFAULT: Self = Self::new(NonZeroU16::new(64).unwrap());

    pub const ALL_IN_ONE: Self = Self::new(NonZeroU16::MIN);

    pub const fn new(count: NonZeroU16) -> Self {
        Self { count }
    }

    /// The count of the first multi in `servers` whose `partitions` endpoint parses.
    pub fn from_servers(servers: &[ServerInfo]) -> Option<Self> {
        let multi = u32::from(ServiceKind::Multi as u8);
        servers
            .iter()
            .filter(|server| server.kind == multi)
            .flat_map(|server| &server.endpoints)
            .filter(|endpoint| endpoint.name == PARTITIONS_ENDPOINT)
            .find_map(|endpoint| parse_count(&endpoint.address))
            .map(Self::new)
    }

    pub const fn count(self) -> u16 {
        self.count.get()
    }

    pub fn all(self) -> impl Iterator<Item = Partition> {
        (0..self.count.get()).map(Partition)
    }

    pub fn of_uid(self, uid: Uid) -> Partition {
        self.of_key(uid.0)
    }

    /// Duel ids and any other non-uid key.
    pub fn of_key(self, key: u32) -> Partition {
        let rest = key % u32::from(self.count.get());
        Partition(u16::try_from(rest).expect("a remainder of a u16 count fits a u16"))
    }

    /// The endpoint a multi serving `served` registers with node.
    pub fn endpoint(self, served: &[Partition]) -> Endpoint {
        let served: Vec<String> = served.iter().map(|part| part.0.to_string()).collect();
        Endpoint {
            name: PARTITIONS_ENDPOINT.into(),
            address: format!("{}:{}", self.count, served.join(",")),
            ..Endpoint::default()
        }
    }
}

fn parse_count(address: &str) -> Option<NonZeroU16> {
    let (count, _served) = address.split_once(':')?;
    count.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(count: u16) -> PartitionMap {
        PartitionMap::new(NonZeroU16::new(count).unwrap())
    }

    fn server(kind: ServiceKind, endpoints: &[(&str, &str)]) -> ServerInfo {
        let endpoints = endpoints
            .iter()
            .map(|&(name, address)| Endpoint {
                name: name.into(),
                address: address.into(),
                ..Endpoint::default()
            })
            .collect();
        ServerInfo {
            kind: u32::from(kind as u8),
            server_id: 1,
            endpoints,
            ..ServerInfo::default()
        }
    }

    #[test]
    fn uids_spread_over_partitions_by_modulo_and_partition_zero_holds_region_records() {
        let three = map(3);
        let spread: Vec<_> = (300..306).map(|uid| three.of_uid(Uid(uid)).0).collect();
        assert_eq!(spread, [0, 1, 2, 0, 1, 2]);
        assert_eq!(three.of_key(u32::MAX), Partition(0));
        assert_eq!(map(1).of_uid(Uid(123_456_789)), PartitionMap::REGION);
        assert_eq!(PartitionMap::REGION, Partition(0));
    }

    #[test]
    fn a_split_region_has_64_partitions_and_the_all_in_one_one() {
        assert_eq!(PartitionMap::SPLIT_DEFAULT.all().count(), 64);
        assert_eq!(
            PartitionMap::SPLIT_DEFAULT.all().last(),
            Some(Partition(63))
        );
        let single: Vec<_> = PartitionMap::ALL_IN_ONE.all().collect();
        assert_eq!(single, [PartitionMap::REGION]);
    }

    #[test]
    fn the_endpoint_carries_the_count_and_the_served_list_and_parses_back() {
        let endpoint = map(4).endpoint(&[Partition(1), Partition(3)]);
        assert_eq!(
            (endpoint.name.as_str(), endpoint.address.as_str()),
            (PARTITIONS_ENDPOINT, "4:1,3")
        );
        let multi = ServerInfo {
            kind: u32::from(ServiceKind::Multi as u8),
            endpoints: vec![endpoint],
            ..ServerInfo::default()
        };

        assert_eq!(PartitionMap::from_servers(&[multi]), Some(map(4)));
    }

    #[test]
    fn the_count_is_read_only_from_a_multi_with_a_parsable_partitions_endpoint() {
        let game = server(ServiceKind::Game, &[(PARTITIONS_ENDPOINT, "9:0")]);
        let other_name = server(ServiceKind::Multi, &[("services", "2:0")]);
        let zero = server(ServiceKind::Multi, &[(PARTITIONS_ENDPOINT, "0:0")]);
        let garbage = server(ServiceKind::Multi, &[(PARTITIONS_ENDPOINT, "two")]);
        let none = [game, other_name, zero, garbage];
        assert_eq!(PartitionMap::from_servers(&none), None);

        let multi = server(ServiceKind::Multi, &[(PARTITIONS_ENDPOINT, "2:1")]);
        let mut servers = none.to_vec();
        servers.push(multi);
        assert_eq!(PartitionMap::from_servers(&servers), Some(map(2)));
    }
}
