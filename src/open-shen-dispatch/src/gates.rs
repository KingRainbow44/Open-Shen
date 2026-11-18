use std::collections::{BTreeMap, HashMap, HashSet};

use open_shen_transport::proto::{GateHeartbeatNotify, GateState};
use open_shen_transport::{Incarnation, Region, ServerId};
use tracing::info;

const MIN_INTERVAL_MS: u64 = 1_000;
const MAX_INTERVAL_MS: u64 = 60_000;
/// Beats a gate may miss before it is dropped.
const MISSED_BEATS: u64 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GateAddress {
    Ip { host: String, port: u16 },
    Domain { name: String, port: u16 },
}

#[derive(Clone, Debug)]
pub struct GateEntry {
    pub incarnation: Incarnation,
    pub address: GateAddress,
    pub online: u32,
    pub max: u32, // 0 = no limit
    pub state: GateState,
    pub last_seen_ms: u64,
    pub interval_ms: u64,
    /// Picks since the last heartbeat: ordering only, so junk requests can't fill a gate.
    pending: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Observe {
    Joined,
    Updated,
    Restarted,
    Returned,
    Rejected(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub server: ServerId,
    pub address: GateAddress,
}

/// Live gates per region, from heartbeats; every time is the caller's monotonic `now_ms`.
#[derive(Default)]
pub struct GateTable {
    regions: HashMap<Region, BTreeMap<ServerId, GateEntry>>,
    expired: HashSet<(Region, ServerId)>,
}

impl GateTable {
    pub fn observe(
        &mut self,
        region: &Region,
        server: ServerId,
        incarnation: Incarnation,
        beat: &GateHeartbeatNotify,
        now_ms: u64,
    ) -> Observe {
        let address = match address(beat) {
            Ok(address) => address,
            Err(reason) => return Observe::Rejected(reason),
        };
        let entry = GateEntry {
            incarnation,
            address,
            online: beat.online_sessions,
            max: beat.max_sessions,
            state: beat.state,
            last_seen_ms: now_ms,
            interval_ms: u64::from(beat.interval_ms).clamp(MIN_INTERVAL_MS, MAX_INTERVAL_MS),
            pending: 0,
        };
        let gates = self.regions.entry(region.clone()).or_default();
        match gates.insert(server, entry) {
            Some(old) if old.incarnation == incarnation => Observe::Updated,
            Some(_) => Observe::Restarted,
            None if self.expired.remove(&(region.clone(), server)) => Observe::Returned,
            None => Observe::Joined,
        }
    }

    pub fn expire(&mut self, now_ms: u64) -> Vec<(Region, ServerId)> {
        let mut gone = Vec::new();
        for (region, gates) in &mut self.regions {
            gates.retain(|&server, entry| {
                let alive =
                    now_ms.saturating_sub(entry.last_seen_ms) <= MISSED_BEATS * entry.interval_ms;
                if !alive {
                    info!("gate {} in {} expired", server.get(), region.as_str());
                    gone.push((region.clone(), server));
                }
                alive
            });
        }
        self.expired.extend(gone.iter().cloned());
        gone
    }

    /// `pick(n)` returns an index below n; tests pass a fixed one, the server a random one.
    pub fn choose(
        &mut self,
        region: &Region,
        now_ms: u64,
        pick: impl FnOnce(usize) -> usize,
    ) -> Option<Chosen> {
        self.expire(now_ms);
        let gates = self.regions.get_mut(region)?;
        let open = |entry: &GateEntry| {
            entry.state == GateState::LIVE && (entry.max == 0 || entry.online < entry.max)
        };
        let least = gates
            .values()
            .filter(|entry| open(entry))
            .map(GateEntry::load)
            .min()?;
        let mut candidates: Vec<_> = gates
            .iter_mut()
            .filter(|(_, entry)| open(entry) && entry.load() == least)
            .collect();
        let index = pick(candidates.len()).min(candidates.len() - 1);
        let (&server, entry) = candidates.swap_remove(index);
        entry.pending += 1;
        Some(Chosen {
            server,
            address: entry.address.clone(),
        })
    }
}

impl GateEntry {
    fn load(&self) -> u32 {
        self.online.saturating_add(self.pending)
    }
}

fn address(beat: &GateHeartbeatNotify) -> Result<GateAddress, &'static str> {
    let port = match u16::try_from(beat.port) {
        Ok(0) => return Err("port 0"),
        Ok(port) => port,
        Err(_) => return Err("port above 65535"),
    };
    match (beat.domain.is_empty(), beat.host.is_empty()) {
        (false, _) => Ok(GateAddress::Domain {
            name: beat.domain.clone(),
            port,
        }),
        (true, false) => Ok(GateAddress::Ip {
            host: beat.host.clone(),
            port,
        }),
        (true, true) => Err("neither host nor domain"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev() -> Region {
        Region::new("dev").unwrap()
    }

    fn id(value: u32) -> ServerId {
        ServerId::new(value).unwrap()
    }

    fn life(value: u64) -> Incarnation {
        Incarnation::new(value).unwrap()
    }

    fn beat(host: &str, online: u32, max: u32) -> GateHeartbeatNotify {
        GateHeartbeatNotify {
            host: host.into(),
            port: 22101,
            online_sessions: online,
            max_sessions: max,
            state: GateState::LIVE,
            interval_ms: 5_000,
            ..GateHeartbeatNotify::default()
        }
    }

    fn ip(host: &str) -> GateAddress {
        GateAddress::Ip {
            host: host.into(),
            port: 22101,
        }
    }

    fn first(_: usize) -> usize {
        0
    }

    fn chosen_server(table: &mut GateTable, now_ms: u64) -> Option<u32> {
        table
            .choose(&dev(), now_ms, first)
            .map(|chosen| chosen.server.get())
    }

    #[test]
    fn a_first_heartbeat_adds_the_gate() {
        let mut table = GateTable::default();
        let seen = table.observe(&dev(), id(1), life(7), &beat("10.0.0.1", 0, 0), 0);
        assert_eq!(seen, Observe::Joined);
        let chosen = table.choose(&dev(), 10, first).unwrap();
        assert_eq!(
            chosen,
            Chosen {
                server: id(1),
                address: ip("10.0.0.1")
            }
        );
        let again = table.observe(&dev(), id(1), life(7), &beat("10.0.0.1", 1, 0), 20);
        assert_eq!(again, Observe::Updated);
    }

    #[test]
    fn a_heartbeat_with_a_domain_is_served_by_name() {
        let mut table = GateTable::default();
        let named = GateHeartbeatNotify {
            host: String::new(),
            domain: "gate.example.org".into(),
            ..beat("", 0, 0)
        };
        table.observe(&dev(), id(1), life(1), &named, 0);
        let address = table.choose(&dev(), 0, first).unwrap().address;
        let name = "gate.example.org".to_owned();
        assert_eq!(address, GateAddress::Domain { name, port: 22101 });
    }

    #[test]
    fn a_new_incarnation_replaces_the_entry() {
        let mut table = GateTable::default();
        table.observe(&dev(), id(1), life(1), &beat("10.0.0.1", 0, 0), 0);
        let seen = table.observe(&dev(), id(1), life(2), &beat("10.0.0.9", 0, 0), 100);
        assert_eq!(seen, Observe::Restarted);
        assert_eq!(
            table.choose(&dev(), 100, first).unwrap().address,
            ip("10.0.0.9")
        );
    }

    #[test]
    fn a_gate_expires_after_three_missed_intervals() {
        let mut table = GateTable::default();
        table.observe(&dev(), id(1), life(1), &beat("10.0.0.1", 0, 0), 1_000);
        assert!(table.expire(16_000).is_empty());
        assert_eq!(table.expire(16_001), vec![(dev(), id(1))]);
        assert_eq!(chosen_server(&mut table, 16_001), None);
    }

    #[test]
    fn choose_expires_before_picking() {
        let mut table = GateTable::default();
        table.observe(&dev(), id(1), life(1), &beat("10.0.0.1", 0, 0), 0);
        assert_eq!(chosen_server(&mut table, 15_001), None);
    }

    #[test]
    fn a_heartbeat_after_expiry_brings_the_gate_back() {
        let mut table = GateTable::default();
        table.observe(&dev(), id(1), life(1), &beat("10.0.0.1", 0, 0), 0);
        table.expire(20_000);
        let seen = table.observe(&dev(), id(1), life(1), &beat("10.0.0.1", 0, 0), 21_000);
        assert_eq!(seen, Observe::Returned);
        assert_eq!(chosen_server(&mut table, 21_000), Some(1));
        let other = table.observe(&dev(), id(2), life(1), &beat("10.0.0.2", 0, 0), 21_000);
        assert_eq!(other, Observe::Joined);
    }

    #[test]
    fn the_interval_is_clamped_between_one_and_sixty_seconds() {
        let mut table = GateTable::default();
        let fast = GateHeartbeatNotify {
            interval_ms: 10,
            ..beat("10.0.0.1", 0, 0)
        };
        table.observe(&dev(), id(1), life(1), &fast, 0);
        let slow = GateHeartbeatNotify {
            interval_ms: 3_600_000,
            ..beat("10.0.0.2", 0, 0)
        };
        table.observe(&dev(), id(2), life(1), &slow, 0);
        assert!(table.expire(3_000).is_empty());
        assert_eq!(table.expire(3_001), vec![(dev(), id(1))]);
        assert!(table.expire(180_000).is_empty());
        assert_eq!(table.expire(180_001), vec![(dev(), id(2))]);
    }

    #[test]
    fn choose_takes_the_least_loaded_live_gate() {
        let mut table = GateTable::default();
        table.observe(&dev(), id(1), life(1), &beat("10.0.0.1", 5, 0), 0);
        table.observe(&dev(), id(2), life(1), &beat("10.0.0.2", 2, 0), 0);
        table.observe(&dev(), id(3), life(1), &beat("10.0.0.3", 9, 0), 0);
        assert_eq!(chosen_server(&mut table, 0), Some(2));
    }

    #[test]
    fn choose_skips_draining_and_full_gates() {
        let mut table = GateTable::default();
        let draining = GateHeartbeatNotify {
            state: GateState::DRAINING,
            ..beat("10.0.0.1", 0, 0)
        };
        table.observe(&dev(), id(1), life(1), &draining, 0);
        table.observe(&dev(), id(2), life(1), &beat("10.0.0.2", 10, 10), 0);
        table.observe(&dev(), id(3), life(1), &beat("10.0.0.3", 40, 41), 0);
        assert_eq!(chosen_server(&mut table, 0), Some(3));
        assert_eq!(chosen_server(&mut table, 0), Some(3));
        table.observe(&dev(), id(3), life(1), &beat("10.0.0.3", 41, 41), 0);
        assert_eq!(chosen_server(&mut table, 0), None);
    }

    #[test]
    fn pending_picks_order_gates_but_never_make_one_look_full() {
        let mut table = GateTable::default();
        table.observe(&dev(), id(1), life(1), &beat("10.0.0.1", 0, 1), 0);
        table.observe(&dev(), id(2), life(1), &beat("10.0.0.2", 0, 1), 0);
        let picks: Vec<_> = (0..4)
            .map(|_| chosen_server(&mut table, 0).unwrap())
            .collect();
        assert_eq!(picks, [1, 2, 1, 2]);
    }

    #[test]
    fn consecutive_choices_between_heartbeats_spread_over_equal_gates() {
        let mut table = GateTable::default();
        table.observe(&dev(), id(1), life(1), &beat("10.0.0.1", 3, 0), 0);
        table.observe(&dev(), id(2), life(1), &beat("10.0.0.2", 3, 0), 0);
        let picks: Vec<_> = (0..4)
            .map(|_| chosen_server(&mut table, 0).unwrap())
            .collect();
        assert_eq!(picks, [1, 2, 1, 2]);
        let last = table.choose(&dev(), 0, |n| n - 1).unwrap().server;
        assert_eq!(last, id(2));
    }

    #[test]
    fn a_heartbeat_resets_pending_picks() {
        let mut table = GateTable::default();
        table.observe(&dev(), id(1), life(1), &beat("10.0.0.1", 0, 0), 0);
        table.observe(&dev(), id(2), life(1), &beat("10.0.0.2", 1, 0), 0);
        assert_eq!(chosen_server(&mut table, 0), Some(1));
        assert_eq!(chosen_server(&mut table, 0), Some(1));
        assert_eq!(chosen_server(&mut table, 0), Some(2));
        table.observe(&dev(), id(2), life(1), &beat("10.0.0.2", 1, 0), 10);
        assert_eq!(chosen_server(&mut table, 10), Some(2));
    }

    #[test]
    fn choose_in_an_empty_region_returns_none() {
        let mut table = GateTable::default();
        assert_eq!(chosen_server(&mut table, 0), None);
        let eu = Region::new("eu").unwrap();
        table.observe(&eu, id(1), life(1), &beat("10.0.0.1", 0, 0), 0);
        assert_eq!(chosen_server(&mut table, 0), None);
    }

    #[test]
    fn a_heartbeat_without_host_and_domain_is_rejected() {
        let mut table = GateTable::default();
        let nowhere = table.observe(&dev(), id(1), life(1), &beat("", 0, 0), 0);
        assert!(matches!(nowhere, Observe::Rejected(_)));
        let portless = GateHeartbeatNotify {
            port: 0,
            ..beat("10.0.0.1", 0, 0)
        };
        let rejected = table.observe(&dev(), id(1), life(1), &portless, 0);
        assert!(matches!(rejected, Observe::Rejected(_)));
        let wide = GateHeartbeatNotify {
            port: 70_000,
            ..beat("10.0.0.1", 0, 0)
        };
        let rejected = table.observe(&dev(), id(1), life(1), &wide, 0);
        assert!(matches!(rejected, Observe::Rejected(_)));
        assert_eq!(chosen_server(&mut table, 0), None);
    }
}
