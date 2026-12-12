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
    /// Picks since node's last list: ordering only, so junk requests can't fill a gate.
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

    /// Takes the less loaded of two random open gates, the first on a tie.
    ///
    /// Never the least loaded: every dispatch sharing node's list would herd onto it.
    /// `pick(n)` returns an index below n; tests pass a fixed one, the server a random one.
    pub fn choose(
        &mut self,
        region: &Region,
        mut pick: impl FnMut(usize) -> usize,
    ) -> Option<Chosen> {
        let gates = self.regions.get_mut(region)?;
        let mut open: Vec<_> = gates
            .iter_mut()
            .filter(|(_, entry)| {
                entry.state == ServerState::Live && (entry.max == 0 || entry.online < entry.max)
            })
            .collect();

        let count = open.len();
        let (&server, entry) = match count {
            0 => return None,
            1 => open.swap_remove(0),
            _ => {
                let first = pick(count).min(count - 1);
                // Drawn from the other gates, so the two choices always differ.
                let mut second = pick(count - 1).min(count - 2);
                if second >= first {
                    second += 1;
                }

                let less = if open[second].1.load() < open[first].1.load() {
                    second
                } else {
                    first
                };
                open.swap_remove(less)
            }
        };
        entry.pending += 1;

        Some(Chosen { server, address: entry.address.clone() })
    }
}

impl GateEntry {
    fn load(&self) -> u32 {
        self.online.saturating_add(self.pending)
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
    use rand::rngs::StdRng;
    use rand::{RngExt, SeedableRng};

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

    fn first(_: usize) -> usize {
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

    #[test]
    fn a_new_list_replaces_the_region_and_forgets_pending_picks() {
        let mut table = table(&[
            gate(1, "10.0.0.1:22101", 0, 0),
            gate(2, "10.0.0.2:22101", 1, 0),
        ]);
        assert_eq!(chosen_server(&mut table), Some(1));
        assert_eq!(chosen_server(&mut table), Some(1));
        assert_eq!(chosen_server(&mut table), Some(2));
        table.replace(&dev(), &[gate(2, "10.0.0.2:22101", 1, 0)]);
        assert_eq!(chosen_server(&mut table), Some(2));
        table.replace(
            &dev(),
            &[
                gate(1, "10.0.0.1:22101", 1, 0),
                gate(2, "10.0.0.2:22101", 1, 0),
            ],
        );
        assert_eq!(chosen_server(&mut table), Some(1));
        assert_eq!(chosen_server(&mut table), Some(2));
    }

    #[test]
    fn a_cleared_region_has_no_gate() {
        let mut table = table(&[gate(1, "10.0.0.1:22101", 0, 0)]);
        table.clear(&dev());
        assert_eq!(chosen_server(&mut table), None);
    }

    fn scripted(table: &mut GateTable, script: [usize; 2]) -> u32 {
        let mut script = script.into_iter();
        let chosen = table.choose(&dev(), |_| script.next().unwrap());
        chosen.unwrap().server.get()
    }

    fn equal_gates(count: u32, online: u32) -> Vec<ServerInfo> {
        (1..=count)
            .map(|id| gate(id, &format!("10.0.0.{id}:22101"), online, 0))
            .collect()
    }

    /// Spreads `rounds` picks per instance over `instances` tables sharing one stale list.
    fn picks_per_gate(servers: &[ServerInfo], instances: u64, rounds: usize) -> BTreeMap<u32, u32> {
        let mut dispatches: Vec<_> = (0..instances)
            .map(|seed| (table(servers), StdRng::seed_from_u64(seed)))
            .collect();
        let mut picks = BTreeMap::new();
        for _ in 0..rounds {
            for (table, rng) in &mut dispatches {
                let chosen = table.choose(&dev(), |n| rng.random_range(0..n)).unwrap();
                *picks.entry(chosen.server.get()).or_default() += 1;
            }
        }

        picks
    }

    #[test]
    fn choose_takes_the_less_loaded_of_its_two_choices() {
        let mut table = table(&[
            gate(1, "10.0.0.1:22101", 5, 0),
            gate(2, "10.0.0.2:22101", 2, 0),
            gate(3, "10.0.0.3:22101", 9, 0),
        ]);
        assert_eq!(scripted(&mut table, [0, 1]), 1);
        assert_eq!(scripted(&mut table, [1, 1]), 2);
        assert_eq!(scripted(&mut table, [2, 1]), 2);
    }

    #[test]
    fn a_tie_between_the_two_choices_goes_to_the_first() {
        let servers = equal_gates(3, 4);
        assert_eq!(scripted(&mut table(&servers), [2, 0]), 3);
        assert_eq!(scripted(&mut table(&servers), [0, 1]), 1);
    }

    #[test]
    fn four_dispatches_spread_equal_gates_within_fifteen_percent() {
        let picks = picks_per_gate(&equal_gates(4, 0), 4, 250);
        let most = picks.values().max().unwrap();
        let least = picks.values().min().unwrap();
        assert_eq!(picks.len(), 4);
        assert!((most - least) * 100 < 15 * 250, "{picks:?}");
    }

    #[test]
    fn dispatches_sharing_a_stale_list_do_not_herd_onto_the_emptiest_gate() {
        let mut servers = equal_gates(4, 50);
        servers[0].load = 0;
        let picks = picks_per_gate(&servers, 4, 50);
        assert!(picks[&1] * 4 < 200 * 3, "{picks:?}");
    }

    #[test]
    fn one_open_gate_is_returned_without_a_second_choice() {
        let mut draining = gate(1, "10.0.0.1:22101", 0, 0);
        draining.status = ServerStatus::DRAINING;
        let mut table = table(&[draining, gate(2, "10.0.0.2:22101", 3, 0)]);
        for _ in 0..3 {
            let chosen = table.choose(&dev(), |n| {
                assert!(n > 1, "pick({n})");
                0
            });
            assert_eq!(chosen.unwrap().server.get(), 2);
        }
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
    fn pending_picks_order_gates_but_never_make_one_look_full() {
        let mut table = table(&[
            gate(1, "10.0.0.1:22101", 0, 1),
            gate(2, "10.0.0.2:22101", 0, 1),
        ]);
        let picks: Vec<_> = (0..4).map(|_| chosen_server(&mut table).unwrap()).collect();
        assert_eq!(picks, [1, 2, 1, 2]);
        let last = table.choose(&dev(), |n| n - 1).unwrap().server;
        assert_eq!(last, ServerId::new(2).unwrap());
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
