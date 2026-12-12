pub(crate) mod list;

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv6Addr};

use open_shen_transport::proto::ServerInfo;
use open_shen_transport::{Region, ServerId, ServerState};

/// The endpoint clients dial: `ip:port`, `[v6]:port` (bare v6 tolerated) or `name:port`.
const KCP_ENDPOINT: &str = "kcp";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GateAddress {
    Ip { host: String, port: u16 },
    Domain { name: String, port: u16 },
}

#[derive(Clone, Debug)]
pub struct GateEntry {
    pub address: GateAddress,
    pub online: u32,
    pub max: u32, // 0 = no limit
    pub state: ServerState,
    /// Picks since node's last list: odds only, so junk requests can't fill a gate.
    pending: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub server: ServerId,
    pub address: GateAddress,
}

/// Gates per region as each region's node last listed them.
///
/// Node owns liveness and load.
#[derive(Default)]
pub struct GateTable {
    regions: HashMap<Region, BTreeMap<ServerId, GateEntry>>,
}

impl GateTable {
    /// Takes node's list for the region, forgetting pending picks.
    ///
    /// Returns the entries skipped, with the reason.
    pub fn replace(&mut self, region: &Region, servers: &[ServerInfo]) -> Vec<(u32, &'static str)> {
        let mut gates = BTreeMap::new();
        let mut skipped = Vec::new();
        for server in servers {
            match entry(server) {
                Ok((id, entry)) => {
                    gates.insert(id, entry);
                }
                Err(reason) => skipped.push((server.server_id, reason)),
            }
        }

        self.regions.insert(region.clone(), gates);

        skipped
    }

    /// Node did not answer, so the region has no gate it can vouch for.
    pub fn clear(&mut self, region: &Region) {
        self.regions.remove(region);
    }

    /// Draws an open gate with odds by free slots, so a stale list can't herd; `pick(n)` < n.
    pub fn choose(&mut self, region: &Region, pick: impl FnOnce(u64) -> u64) -> Option<Chosen> {
        let gates = self.regions.get_mut(region)?;
        let total: u64 = gates
            .values()
            .filter(|entry| entry.is_open())
            .map(GateEntry::free_slots)
            .sum();
        if total == 0 {
            return None;
        }

        let mut slot = pick(total).min(total - 1);
        for (&server, entry) in gates.iter_mut().filter(|(_, entry)| entry.is_open()) {
            let free = entry.free_slots();
            if slot < free {
                entry.pending += 1;
                return Some(Chosen { server, address: entry.address.clone() });
            }
            slot -= free;
        }

        None
    }
}

impl GateEntry {
    fn is_open(&self) -> bool {
        self.state == ServerState::Live && (self.max == 0 || self.online < self.max)
    }

    /// Never 0, so pending picks alone can't shut an open gate out.
    fn free_slots(&self) -> u64 {
        let cap = if self.max == 0 { u32::MAX } else { self.max };
        let load = self.online.saturating_add(self.pending);
        u64::from(cap.saturating_sub(load).max(1))
    }
}

fn entry(server: &ServerInfo) -> Result<(ServerId, GateEntry), &'static str> {
    let id = ServerId::new(server.server_id).ok_or("server id 0")?;
    let kcp = server
        .endpoints
        .iter()
        .find(|endpoint| endpoint.name == KCP_ENDPOINT)
        .ok_or("no kcp endpoint")?;
    let entry = GateEntry {
        address: address(&kcp.address)?,
        online: server.load,
        max: server.max_load,
        state: ServerState::from_status(server.status),
        pending: 0,
    };

    Ok((id, entry))
}

/// An IP literal is dialled as one.
///
/// Anything else is sent as `gateserver_domain_name`.
fn address(endpoint: &str) -> Result<GateAddress, &'static str> {
    let (host, port) = endpoint.rsplit_once(':').ok_or("no port")?;
    let port = port.parse::<u16>().map_err(|_| "bad port")?;
    if port == 0 {
        return Err("port 0");
    }

    if let Some(bracketed) = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
    {
        let ip = bracketed.parse::<Ipv6Addr>().map_err(|_| "bad host")?;
        let host = ip.to_string();
        return Ok(GateAddress::Ip { host, port });
    }

    // Bare IPv6 splits on the last ':', so `2001:db8::1:8080` is port 8080, never an address.
    if let Ok(ip) = host.parse::<IpAddr>() {
        let host = ip.to_string();
        return Ok(GateAddress::Ip { host, port });
    }

    let usable = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_');
    if host.is_empty() || !host.bytes().all(usable) {
        return Err("bad host");
    }

    Ok(GateAddress::Domain { name: host.to_owned(), port })
}

#[cfg(test)]
mod tests {
    use open_shen_transport::proto::{Endpoint, ServerStatus};
    use rand::{RngExt, SeedableRng};
    use rand_pcg::Pcg64Mcg;

    use super::*;

    fn dev() -> Region {
        Region::new("dev").unwrap()
    }

    fn gate(id: u32, address: &str, online: u32, max: u32) -> ServerInfo {
        let kcp = Endpoint {
            name: "kcp".into(),
            address: address.into(),
            ..Endpoint::default()
        };
        ServerInfo {
            server_id: id,
            endpoints: vec![kcp],
            load: online,
            max_load: max,
            status: ServerStatus::LIVE,
            ..ServerInfo::default()
        }
    }

    fn ip(host: &str) -> GateAddress {
        GateAddress::Ip { host: host.into(), port: 22101 }
    }

    fn first(_: u64) -> u64 {
        0
    }

    fn table(servers: &[ServerInfo]) -> GateTable {
        let mut table = GateTable::default();
        assert!(table.replace(&dev(), servers).is_empty());
        table
    }

    fn table_of(address: &str) -> GateTable {
        table(&[gate(1, address, 0, 0)])
    }

    fn chosen_server(table: &mut GateTable) -> Option<u32> {
        table
            .choose(&dev(), first)
            .map(|chosen| chosen.server.get())
    }

    #[test]
    fn a_listed_gate_is_chosen_at_its_kcp_address() {
        let mut table = table(&[gate(1, "10.0.0.1:22101", 0, 0)]);
        let chosen = table.choose(&dev(), first).unwrap();
        let server = ServerId::new(1).unwrap();
        let address = ip("10.0.0.1");
        assert_eq!(chosen, Chosen { server, address });
    }

    #[test]
    fn a_kcp_address_that_is_not_an_ip_is_served_by_name() {
        let mut table = table(&[gate(1, "gate.example.org:22101", 0, 0)]);
        let address = table.choose(&dev(), first).unwrap().address;
        let name = "gate.example.org".to_owned();
        assert_eq!(address, GateAddress::Domain { name, port: 22101 });
        let mut v6 = table_of("[2001:db8::1]:22101");
        assert_eq!(v6.choose(&dev(), first).unwrap().address, ip("2001:db8::1"));
    }

    #[test]
    fn a_bare_ipv6_kcp_address_takes_its_port_after_the_last_colon() {
        let mut bare = table_of("2001:db8::1:22101");
        assert_eq!(
            bare.choose(&dev(), first).unwrap().address,
            ip("2001:db8::1")
        );
        let mut hex_port = table_of("2001:db8::1:8080");
        let address = hex_port.choose(&dev(), first).unwrap().address;
        let host = "2001:db8::1".to_owned();
        assert_eq!(address, GateAddress::Ip { host, port: 8080 });
    }

    #[test]
    fn a_gate_without_a_usable_kcp_endpoint_is_skipped() {
        let mut nameless = gate(4, "10.0.0.4:22101", 0, 0);
        nameless.endpoints[0].name = "tunnel".into();
        let servers = [
            gate(1, "10.0.0.1", 0, 0),
            gate(2, "10.0.0.2:0", 0, 0),
            gate(3, "[gate.example.org]:22101", 0, 0),
            nameless,
            gate(5, ":22101", 0, 0),
            gate(0, "10.0.0.6:22101", 0, 0),
            gate(7, "gate example.org:22101", 0, 0),
            gate(8, "gate.example.org/x:22101", 0, 0),
            gate(9, "[10.0.0.9]:22101", 0, 0),
        ];
        let mut table = GateTable::default();
        let skipped: Vec<_> = table
            .replace(&dev(), &servers)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(skipped, [1, 2, 3, 4, 5, 0, 7, 8, 9]);
        assert_eq!(chosen_server(&mut table), None);
    }

    /// Returns the total `pick` saw and the gate its `slot` landed on.
    fn drawn(table: &mut GateTable, slot: u64) -> (u64, u32) {
        let mut total = 0;
        let chosen = table.choose(&dev(), |n| {
            total = n;
            slot
        });
        (total, chosen.unwrap().server.get())
    }

    #[test]
    fn a_new_list_replaces_the_region_and_forgets_pending_picks() {
        let servers = [
            gate(1, "10.0.0.1:22101", 0, 2),
            gate(2, "10.0.0.2:22101", 0, 2),
        ];
        let mut table = table(&servers);
        assert_eq!(drawn(&mut table, 0), (4, 1));
        assert_eq!(drawn(&mut table, 0), (3, 1));
        table.replace(&dev(), &servers[1..]);
        assert_eq!(chosen_server(&mut table), Some(2));
        table.replace(&dev(), &servers);
        assert_eq!(drawn(&mut table, 0), (4, 1));
    }

    #[test]
    fn a_cleared_region_has_no_gate() {
        let mut table = table(&[gate(1, "10.0.0.1:22101", 0, 0)]);
        table.clear(&dev());
        assert_eq!(chosen_server(&mut table), None);
    }

    fn equal_gates(count: u32, online: u32, max: u32) -> Vec<ServerInfo> {
        (1..=count)
            .map(|id| gate(id, &format!("10.0.0.{id}:22101"), online, max))
            .collect()
    }

    const DISPATCHES: u32 = 16;
    const ROUNDS: u32 = 50;
    const CAP: u32 = 100;

    /// Picks gate 1 gets from `DISPATCHES` tables sharing one stale list, `ROUNDS` each.
    fn picks_on_first(servers: &[ServerInfo]) -> u32 {
        let mut on_first = 0;
        for seed in 0..DISPATCHES {
            let mut table = table(servers);
            let mut rng = Pcg64Mcg::seed_from_u64(u64::from(seed));
            for _ in 0..ROUNDS {
                let chosen = table.choose(&dev(), |n| rng.random_range(0..n)).unwrap();
                on_first += u32::from(chosen.server.get() == 1);
            }
        }

        on_first
    }

    /// Gate 1 empty and the rest half full, as every dispatch last heard it.
    fn assert_a_stale_list_splits_by_free_slots(count: u32) {
        let mut servers = equal_gates(count, CAP / 2, CAP);
        servers[0].load = 0;
        let free: u32 = servers.iter().map(|gate| gate.max_load - gate.load).sum();

        let picks = DISPATCHES * ROUNDS;
        let fair = picks * CAP / free;
        let on_first = picks_on_first(&servers);
        assert!(
            on_first.abs_diff(fair) < picks / 20,
            "{on_first} of {picks}, fair {fair}"
        );
    }

    #[test]
    fn two_gates_on_a_stale_list_split_picks_by_free_slots() {
        assert_a_stale_list_splits_by_free_slots(2);
    }

    #[test]
    fn four_gates_on_a_stale_list_split_picks_by_free_slots() {
        assert_a_stale_list_splits_by_free_slots(4);
    }

    #[test]
    fn a_region_listed_with_no_gates_returns_none() {
        let mut table = table(&[]);
        assert_eq!(chosen_server(&mut table), None);
    }

    #[test]
    fn choose_skips_draining_and_full_gates() {
        let mut draining = gate(1, "10.0.0.1:22101", 0, 0);
        draining.status = ServerStatus::DRAINING;
        let mut table = table(&[
            draining,
            gate(2, "10.0.0.2:22101", 10, 10),
            gate(3, "10.0.0.3:22101", 40, 41),
        ]);
        assert_eq!(chosen_server(&mut table), Some(3));
        assert_eq!(chosen_server(&mut table), Some(3));
        table.replace(&dev(), &[gate(3, "10.0.0.3:22101", 41, 41)]);
        assert_eq!(chosen_server(&mut table), None);
    }

    #[test]
    fn a_slot_lands_on_the_gate_holding_it_in_free_slot_order() {
        let servers = [
            gate(1, "10.0.0.1:22101", 7, 10),
            gate(2, "10.0.0.2:22101", 0, 2),
            gate(3, "10.0.0.3:22101", 4, 5),
        ];
        let landed: Vec<_> = (0..6)
            .map(|slot| drawn(&mut table(&servers), slot))
            .collect();
        assert_eq!(landed, [(6, 1), (6, 1), (6, 1), (6, 2), (6, 2), (6, 3)]);
    }

    #[test]
    fn pending_picks_shrink_a_gate_but_never_shut_it_out() {
        let mut table = table(&[
            gate(1, "10.0.0.1:22101", 0, 2),
            gate(2, "10.0.0.2:22101", 0, 2),
        ]);
        let landed: Vec<_> = (0..3).map(|_| drawn(&mut table, 0)).collect();
        assert_eq!(landed, [(4, 1), (3, 1), (3, 1)]);
    }

    #[test]
    fn choose_in_an_empty_or_unlisted_region_returns_none() {
        let mut table = GateTable::default();
        assert_eq!(chosen_server(&mut table), None);
        let eu = Region::new("eu").unwrap();
        table.replace(&eu, &[gate(1, "10.0.0.1:22101", 0, 0)]);
        assert_eq!(chosen_server(&mut table), None);
    }
}
