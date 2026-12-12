use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::num::{NonZeroU32, NonZeroUsize};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use open_shen_bootstrap::{ConfigDoc, ConfigError, CryptoConfig, PluginsConfig};
use open_shen_crypto::RsaKeys;
use open_shen_kcp::KcpConfig;
use open_shen_proto::MessageKind;
use open_shen_transport::BrokerConfig;
use serde::{Deserialize, Deserializer};

/// Highest `udp_shards` a gate takes.
pub(crate) const MAX_UDP_SHARDS: u32 = 64;
/// Unset `udp_shards` follows the cores, up to this many.
pub(crate) const DEFAULT_UDP_SHARDS_CAP: u32 = 8;

/// `[gate]`: an empty section is valid and gives every default.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GateConfig {
    pub listen: SocketAddr,
    pub advertise_host: IpAddr,
    /// Unset follows the bound port, as a tunnel listener's `advertise` does.
    #[serde(deserialize_with = "advertise_port")]
    pub advertise_port: Option<u16>,
    /// Replaces `advertise_host` in what dispatch hands clients.
    pub advertise_domain: Option<String>,
    pub max_sessions: usize,
    /// UDP sockets and drivers on the one port. Unset is the cores up to 8 on Linux, else 1.
    ///
    /// Never past `max_sessions`: each shard holds at least one session.
    pub udp_shards: Option<u32>,
    pub log_packets: bool,
    pub strict_seed_exchange: bool,
    /// Zeroes a fresh login's own transfer and home target fields.
    pub zero_fresh_transfer_fields: bool,
    pub kcp: KcpSection,
    pub limits: LimitsConfig,
    /// From `[crypto]`, set by `load_config`.
    #[serde(skip)]
    pub keys_dir: PathBuf,
    /// `[broker] heartbeat_interval_ms`, the node presence period, set by `load_config`.
    #[serde(skip)]
    pub heartbeat_interval: Duration,
    /// Should the gate read `proto` commands from stdin? The all-in-one leaves it to the game.
    #[serde(skip)]
    pub stdin_commands: bool,
    /// `[plugins]`, set by `load_config`.
    #[serde(skip)]
    pub plugins: PluginsConfig,
}

/// `[gate.kcp]`, one field per `KcpConfig` field an operator tunes.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KcpSection {
    pub mtu: usize,
    pub send_window: u16,
    pub receive_window: u16,
    pub idle_timeout_ms: u64,
    pub connects_per_second_per_ip: u32,
    pub wait_snd_max: usize,
    pub pin_peer_address: bool,
    pub cap_push_length: bool,
    pub max_pending_sessions: Option<usize>,
    pub evict_oldest_pending: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitsConfig {
    pub max_head_bytes: usize,
    /// Client frames, a union counted once, judged per window and pro-rated to its length.
    pub packets_per_window: u32,
    pub window_ms: u64,
    /// Closes the session on a packet flood instead of only logging it.
    pub close_on_packet_flood: bool,
    pub max_union_entries: usize,
    /// Consecutive.
    pub bad_frames_before_close: u32,
    /// Connect to `GetPlayerTokenReq`, and with `[gate.kcp] idle_timeout_ms` the sdk retry window.
    pub token_deadline_ms: u64,
    pub login_deadline_ms: u64,
    /// Per-command limits by command name, judged per `window_ms`. None by default.
    pub cmd_frequency: BTreeMap<String, CmdFrequency>,
}

/// `[gate.limits.cmd_frequency.<Command>]`, in packets a second, 0 leaves a limit off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CmdFrequency {
    /// Past it the gate only logs.
    pub frequency_limit: f32,
    pub discard_packet_freq_limit: f32,
    pub disconnect_freq_limit: f32,
}

impl Default for GateConfig {
    fn default() -> Self {
        Self {
            listen: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 22102),
            advertise_host: IpAddr::V4(Ipv4Addr::LOCALHOST),
            advertise_port: None,
            advertise_domain: None,
            max_sessions: 10_000,
            udp_shards: None,
            log_packets: false,
            strict_seed_exchange: false,
            zero_fresh_transfer_fields: false,
            kcp: KcpSection::default(),
            limits: LimitsConfig::default(),
            keys_dir: PathBuf::new(),
            heartbeat_interval: Duration::from_secs(5),
            stdin_commands: true,
            plugins: PluginsConfig::default(),
        }
    }
}

impl Default for KcpSection {
    fn default() -> Self {
        let defaults = KcpConfig::default();
        Self {
            mtu: defaults.mtu,
            send_window: defaults.send_window,
            receive_window: defaults.receive_window,
            idle_timeout_ms: duration_ms(defaults.idle_timeout),
            connects_per_second_per_ip: defaults.connects_per_second_per_ip,
            wait_snd_max: defaults.wait_snd_max,
            pin_peer_address: false,
            cap_push_length: false,
            max_pending_sessions: None,
            evict_oldest_pending: false,
        }
    }
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            max_head_bytes: 1024,
            packets_per_window: 500,
            window_ms: 5000,
            close_on_packet_flood: false,
            max_union_entries: 512,
            bad_frames_before_close: 8,
            token_deadline_ms: 30_000,
            login_deadline_ms: 30_000,
            cmd_frequency: BTreeMap::new(),
        }
    }
}

impl KcpSection {
    pub fn to_kcp_config(&self, max_sessions: usize) -> KcpConfig {
        KcpConfig {
            mtu: self.mtu,
            send_window: self.send_window,
            receive_window: self.receive_window,
            idle_timeout: Duration::from_millis(self.idle_timeout_ms),
            max_sessions,
            connects_per_second_per_ip: self.connects_per_second_per_ip,
            wait_snd_max: self.wait_snd_max,
            pin_peer_address: self.pin_peer_address,
            max_pending_sessions: self.max_pending_sessions,
            evict_oldest_pending: self.evict_oldest_pending,
            cap_push_length: self.cap_push_length,
            ..KcpConfig::default()
        }
    }
}

impl GateConfig {
    /// 1 for a `udp_shards` of 0, which `load_config` refuses.
    pub fn shard_count(&self) -> NonZeroU32 {
        let max = u32::try_from(self.max_sessions).unwrap_or(u32::MAX);
        let shards = self
            .udp_shards
            .unwrap_or_else(|| default_udp_shards().min(max));

        NonZeroU32::new(shards).unwrap_or(NonZeroU32::MIN)
    }

    /// Node's `kcp` endpoint for this gate: `ip:port`, `[v6]:port` or `name:port`.
    pub fn kcp_endpoint(&self, bound: SocketAddr) -> String {
        let port = self.advertise_port.unwrap_or(bound.port());
        match &self.advertise_domain {
            Some(domain) => format!("{domain}:{port}"),
            None => SocketAddr::new(self.advertise_host, port).to_string(),
        }
    }
}

/// KCP's ceiling for one message we send: `(receive_window - 1) * (mtu - 32)`, 297 840 by default.
pub fn max_message_bytes(kcp: &KcpSection) -> usize {
    let fragments = usize::from(kcp.receive_window.saturating_sub(1)).min(MAX_FRAGMENTS);
    fragments * kcp.mtu.saturating_sub(MAX_KCP_HEADER).max(1)
}

/// The largest client message, 256 full `Plain` fragments at any window: 300 032 by default.
pub fn max_inbound_bytes(kcp: &KcpSection) -> usize {
    MAX_FRAGMENTS * kcp.mtu.saturating_sub(MIN_KCP_HEADER).max(1)
}

/// Shard `index`'s part of `total`: the first `total % shards` shards take one more.
pub(crate) fn shard_share(total: usize, shards: NonZeroU32, index: u32) -> usize {
    let shards = shards.get() as usize;
    let index = index as usize;

    total / shards + usize::from(index < total % shards)
}

/// The `Checked` header.
///
/// KCP sizes its mss by it whichever form the client picks.
const MAX_KCP_HEADER: usize = 32;
/// The `Plain` header, whose fragments are the largest a client sends.
const MIN_KCP_HEADER: usize = 28;
/// KCP's `frg` is one byte.
const MAX_FRAGMENTS: usize = 256;

fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

pub fn load_config(doc: &ConfigDoc) -> Result<GateConfig, ConfigError> {
    let mut config: GateConfig = doc.section_or_default("gate")?;
    let crypto: CryptoConfig = doc.section_or_default("crypto")?;
    config.keys_dir = crypto.keys_dir;
    let broker: BrokerConfig = doc.section("broker")?;
    config.heartbeat_interval = Duration::from_millis(broker.heartbeat_interval_ms);
    config.plugins = doc.section_or_default("plugins")?;
    validate(&config).map_err(|(key, detail)| ConfigError::Invalid {
        path: "gate".into(),
        key,
        detail,
    })?;
    RsaKeys::load(&config.keys_dir)
        .map_err(|error| ConfigError::Invalid {
            path: "crypto".into(),
            key: "keys_dir",
            detail: error.to_string(),
        })
        .map(drop)?;
    Ok(config)
}

fn validate(config: &GateConfig) -> Result<(), (&'static str, String)> {
    if config.advertise_host.is_unspecified() {
        return Err((
            "advertise_host",
            "a wildcard address reaches no client".into(),
        ));
    }

    if let Some(domain) = &config.advertise_domain
        && !is_host_name(domain)
    {
        return Err((
            "advertise_domain",
            format!("`{domain}` is not letters, digits, `-`, `.` and `_`"),
        ));
    }

    if config.max_sessions == 0 {
        return Err(("max_sessions", "must be at least 1".into()));
    }

    check_udp_shards(config.udp_shards).map_err(|detail| ("udp_shards", detail))?;
    if config
        .udp_shards
        .is_some_and(|shards| shards as usize > config.max_sessions)
    {
        return Err(("udp_shards", "at most `max_sessions`".into()));
    }

    if config.kcp.mtu <= MAX_KCP_HEADER {
        return Err(("kcp", format!("mtu must be over {MAX_KCP_HEADER}")));
    }

    // KCP keeps one slot of the window free, so 1 leaves no room for a message.
    if config.kcp.receive_window < 2 {
        return Err(("kcp", "receive_window must be at least 2".into()));
    }

    if config.kcp.send_window == 0 {
        return Err(("kcp", "send_window of 0 never sends a segment".into()));
    }

    if config.limits.token_deadline_ms == 0 {
        return Err((
            "limits",
            "token_deadline_ms of 0 closes every session".into(),
        ));
    }

    if Duration::from_millis(config.kcp.idle_timeout_ms)
        <= crate::routing::token::SDK_RETRY_INTERVAL
    {
        return Err((
            "kcp",
            "idle_timeout_ms of 1000 or less leaves no sdk retry window, refusing every login"
                .into(),
        ));
    }

    if config.limits.max_head_bytes == 0 {
        return Err((
            "limits",
            "max_head_bytes of 0 drops every client frame".into(),
        ));
    }

    if config.limits.bad_frames_before_close == 0 {
        return Err((
            "limits",
            "bad_frames_before_close of 0 closes on the first bad frame".into(),
        ));
    }

    if config.limits.window_ms == 0 {
        return Err(("limits", "window_ms of 0 turns the rate limit off".into()));
    }

    if config.limits.packets_per_window == 0 {
        return Err((
            "limits",
            "packets_per_window of 0 floods every window".into(),
        ));
    }

    check_cmd_frequency(&config.limits.cmd_frequency).map_err(|detail| ("limits", detail))
}

fn default_udp_shards() -> u32 {
    if !cfg!(target_os = "linux") {
        return 1;
    }

    let cores = thread::available_parallelism().map_or(1, NonZeroUsize::get);

    u32::try_from(cores).map_or(DEFAULT_UDP_SHARDS_CAP, |cores| {
        cores.min(DEFAULT_UDP_SHARDS_CAP)
    })
}

fn check_udp_shards(shards: Option<u32>) -> Result<(), String> {
    match shards {
        None | Some(1) => Ok(()),
        Some(0) => Err("must be at least 1".into()),
        Some(shards) if shards > MAX_UDP_SHARDS => Err(format!("at most {MAX_UDP_SHARDS}")),
        // Windows has no SO_REUSEPORT, and the BSDs hand all unicast to one socket of the group.
        Some(_) if !cfg!(target_os = "linux") => Err("more than 1 needs Linux".into()),
        Some(_) => Ok(()),
    }
}

/// A name no command carries, or a rate that is not a finite non-negative number, is refused.
fn check_cmd_frequency(rows: &BTreeMap<String, CmdFrequency>) -> Result<(), String> {
    for (name, row) in rows {
        if !MessageKind::ALL.iter().any(|kind| kind.name() == name) {
            return Err(format!(
                "cmd_frequency names {name}, which no command carries"
            ));
        }

        let rates = [
            row.frequency_limit,
            row.discard_packet_freq_limit,
            row.disconnect_freq_limit,
        ];
        if rates.iter().any(|rate| !rate.is_finite() || *rate < 0.0) {
            return Err(format!(
                "cmd_frequency.{name} needs finite rates of 0 or more"
            ));
        }
    }

    Ok(())
}

/// Dispatch reads `name:port` endpoints by the same rule.
fn is_host_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_'))
}

/// Port 0 would send every client to a port nobody listens on.
fn advertise_port<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u16>, D::Error> {
    match u16::deserialize(deserializer)? {
        0 => Err(serde::de::Error::custom(
            "advertise_port needs a real port, not 0",
        )),
        port => Ok(Some(port)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../resources/keys");

    fn load(gate: &str) -> Result<GateConfig, ConfigError> {
        let text = format!(
            "[broker]\nkind = \"in_process\"\nheartbeat_interval_ms = 7000\n\n\
             [crypto]\nkeys_dir = \"{KEYS_DIR}\"\n\n[gate]\n{gate}"
        );
        load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap())
    }

    #[test]
    fn the_message_ceiling_is_computed_from_the_kcp_window_and_mtu() {
        assert_eq!(max_message_bytes(&KcpSection::default()), 297_840);
        let small = KcpSection {
            mtu: 532,
            receive_window: 11,
            ..KcpSection::default()
        };
        assert_eq!(max_message_bytes(&small), 10 * 500);
    }

    #[test]
    fn the_inbound_ceiling_is_256_plain_fragments_whatever_the_window() {
        assert_eq!(max_inbound_bytes(&KcpSection::default()), 300_032);
        let small = KcpSection {
            mtu: 532,
            receive_window: 8,
            ..KcpSection::default()
        };
        assert_eq!(max_inbound_bytes(&small), 256 * 504);
    }

    #[test]
    fn an_empty_gate_section_loads_the_defaults() {
        let config = load("").unwrap();
        assert_eq!(config.listen, "0.0.0.0:22102".parse().unwrap());
        assert_eq!(config.advertise_host, IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!(config.advertise_port, None);
        assert_eq!(config.max_sessions, 10_000);
        assert_eq!(config.limits.max_head_bytes, 1024);
        assert_eq!(config.limits.packets_per_window, 500);
        assert_eq!(config.limits.window_ms, 5000);
        assert!(!config.limits.close_on_packet_flood);
        assert_eq!(config.limits.max_union_entries, 512);
        assert_eq!(config.limits.bad_frames_before_close, 8);
        assert_eq!(config.limits.token_deadline_ms, 30_000);
        assert_eq!(config.limits.login_deadline_ms, 30_000);
        assert_eq!(config.keys_dir, PathBuf::from(KEYS_DIR));
        assert_eq!(config.heartbeat_interval, Duration::from_millis(7000));
        assert!(config.stdin_commands);
    }

    #[test]
    fn unset_udp_shards_follow_the_cores_on_linux_up_to_the_cap() {
        let shards = load("").unwrap().shard_count().get();
        if cfg!(target_os = "linux") {
            let cores = thread::available_parallelism().unwrap().get();
            assert_eq!(shards as usize, cores.min(DEFAULT_UDP_SHARDS_CAP as usize));
        } else {
            assert_eq!(shards, 1);
        }
    }

    #[test]
    fn udp_shards_of_zero_or_past_the_max_are_refused() {
        assert!(load("udp_shards = 0").is_err());
        assert!(load(&format!("udp_shards = {}", MAX_UDP_SHARDS + 1)).is_err());
        assert_eq!(load("udp_shards = 1").unwrap().shard_count().get(), 1);
    }

    #[test]
    fn udp_shards_past_max_sessions_are_refused() {
        assert!(load("max_sessions = 3\nudp_shards = 4").is_err());
        assert!(load("max_sessions = 1\nudp_shards = 1").is_ok());
    }

    #[test]
    fn unset_udp_shards_stay_within_max_sessions() {
        assert_eq!(load("max_sessions = 1").unwrap().shard_count().get(), 1);
    }

    #[test]
    fn a_zero_udp_shards_that_skipped_load_counts_as_one() {
        let config = GateConfig { udp_shards: Some(0), ..GateConfig::default() };
        assert_eq!(config.shard_count().get(), 1);
    }

    #[test]
    fn shard_shares_add_up_to_the_total_and_differ_by_one_at_most() {
        for shards in 1..=9 {
            let shards = NonZeroU32::new(shards).unwrap();
            for total in [shards.get() as usize, 10, 10_000, 10_007] {
                let shares: Vec<_> = (0..shards.get())
                    .map(|index| shard_share(total, shards, index))
                    .collect();
                assert_eq!(shares.iter().sum::<usize>(), total, "{shares:?}");
                let (low, high) = (shares.iter().min().unwrap(), shares.iter().max().unwrap());
                assert!(high - low <= 1 && *low >= 1, "{shares:?}");
            }
        }
        let three = NonZeroU32::new(3).unwrap();
        assert_eq!(
            [0, 1, 2].map(|index| shard_share(10, three, index)),
            [4, 3, 3]
        );
    }

    #[test]
    fn several_udp_shards_load_only_on_linux() {
        let loaded = load("udp_shards = 4");
        if cfg!(target_os = "linux") {
            assert_eq!(loaded.unwrap().shard_count().get(), 4);
        } else {
            assert!(loaded.is_err());
        }
    }

    #[test]
    fn an_unknown_gate_key_is_rejected() {
        assert!(load("listen_port = 1").is_err());
        assert!(load("[gate.kcp]\nwindow = 1").is_err());
        assert!(load("[gate.limits]\nmax_bytes = 1").is_err());
    }

    #[test]
    fn a_cmd_frequency_row_loads_by_command_name_and_a_bad_one_is_refused() {
        let config = load(
            "[gate.limits.cmd_frequency.EvtDoSkillSuccNotify]\n\
             frequency_limit = 30\ndiscard_packet_freq_limit = 60.5\n",
        )
        .unwrap();
        let row = config.limits.cmd_frequency["EvtDoSkillSuccNotify"];

        assert_eq!(row.frequency_limit, 30.0);
        assert_eq!(row.discard_packet_freq_limit, 60.5);
        assert_eq!(row.disconnect_freq_limit, 0.0);
        assert!(load("[gate.limits.cmd_frequency.NoSuchReq]\nfrequency_limit = 1\n").is_err());
        assert!(load("[gate.limits.cmd_frequency.PingReq]\nfrequency_limit = -1\n").is_err());
        assert!(load("[gate.limits.cmd_frequency.PingReq]\nlimit = 1\n").is_err());
        assert!(load("").unwrap().limits.cmd_frequency.is_empty());
    }

    #[test]
    fn an_ec2b_seed_key_is_rejected_as_unknown() {
        assert!(load("ec2b_seed = \"abc\"").is_err());
        assert!(load("ec2b = \"abc\"").is_err());
    }

    #[test]
    fn log_packets_is_off_by_default() {
        assert!(!GateConfig::default().log_packets);
    }

    #[test]
    fn strict_seed_exchange_is_off_by_default() {
        assert!(!GateConfig::default().strict_seed_exchange);
    }

    #[test]
    fn zero_fresh_transfer_fields_is_off_by_default_and_loads() {
        assert!(!GateConfig::default().zero_fresh_transfer_fields);
        assert!(!load("").unwrap().zero_fresh_transfer_fields);
        let on = load("zero_fresh_transfer_fields = true").unwrap();
        assert!(on.zero_fresh_transfer_fields);
    }

    #[test]
    fn pin_peer_address_is_off_by_default() {
        assert!(!KcpSection::default().pin_peer_address);
    }

    #[test]
    fn cap_push_length_is_off_by_default() {
        assert!(!KcpSection::default().cap_push_length);
    }

    #[test]
    fn max_pending_sessions_is_unset_by_default() {
        assert_eq!(KcpSection::default().max_pending_sessions, None);
    }

    #[test]
    fn evict_oldest_pending_is_off_by_default() {
        assert!(!KcpSection::default().evict_oldest_pending);
    }

    #[test]
    fn kcp_defaults_match_the_reference_values() {
        let kcp = KcpSection::default().to_kcp_config(10_000);
        assert_eq!(kcp.mtu, 1200);
        assert_eq!((kcp.send_window, kcp.receive_window), (256, 256));
        assert_eq!(kcp.idle_timeout, Duration::from_millis(30_000));
        assert_eq!(kcp.connects_per_second_per_ip, 50);
        assert_eq!(kcp.wait_snd_max, 10_000);
    }

    #[test]
    fn kcp_section_maps_every_key_onto_kcp_config() {
        let config = load(
            "[gate.kcp]\nmtu = 1400\nsend_window = 128\nreceive_window = 64\n\
             idle_timeout_ms = 5000\nconnects_per_second_per_ip = 7\nwait_snd_max = 99\n\
             pin_peer_address = true\ncap_push_length = true\nmax_pending_sessions = 1000\n\
             evict_oldest_pending = true",
        )
        .unwrap();
        let kcp = config.kcp.to_kcp_config(42);
        assert_eq!(kcp.mtu, 1400);
        assert_eq!(kcp.send_window, 128);
        assert_eq!(kcp.receive_window, 64);
        assert_eq!(kcp.idle_timeout, Duration::from_secs(5));
        assert_eq!(kcp.max_sessions, 42);
        assert_eq!(kcp.connects_per_second_per_ip, 7);
        assert_eq!(kcp.wait_snd_max, 99);
        assert!(kcp.pin_peer_address);
        assert!(kcp.cap_push_length);
        assert_eq!(kcp.max_pending_sessions, Some(1000));
        assert!(kcp.evict_oldest_pending);
    }

    #[test]
    fn advertise_port_zero_is_refused_at_load() {
        assert!(load("advertise_port = 0").is_err());
    }

    #[test]
    fn kcp_endpoint_follows_the_bound_port_unless_advertised() {
        let bound: SocketAddr = "0.0.0.0:40000".parse().unwrap();
        let mut config = GateConfig::default();
        assert_eq!(config.kcp_endpoint(bound), "127.0.0.1:40000");
        config.advertise_port = Some(22102);
        config.advertise_host = "2001:db8::1".parse().unwrap();
        assert_eq!(config.kcp_endpoint(bound), "[2001:db8::1]:22102");
        config.advertise_domain = Some("gate.example.org".into());
        assert_eq!(config.kcp_endpoint(bound), "gate.example.org:22102");
    }

    #[test]
    fn a_wildcard_advertise_host_or_bad_domain_is_refused() {
        assert!(load("advertise_host = \"0.0.0.0\"").is_err());
        assert!(load("advertise_domain = \"gate example\"").is_err());
        assert!(load("advertise_domain = \"\"").is_err());
        assert!(load("advertise_domain = \"gate-1.example_org\"").is_ok());
    }

    #[test]
    fn limits_that_switch_the_rate_or_the_window_off_are_refused() {
        assert!(load("[gate.limits]\nwindow_ms = 0").is_err());
        assert!(load("[gate.limits]\npackets_per_window = 0").is_err());
        assert!(load("[gate.kcp]\nreceive_window = 0").is_err());
        assert!(load("[gate.kcp]\nreceive_window = 1").is_err());
        assert!(load("[gate.kcp]\nreceive_window = 2").is_ok());
        assert!(load("[gate.limits]\nwindow_ms = 1\npackets_per_window = 1").is_ok());
    }

    #[test]
    fn zero_deadlines_head_limits_bad_frame_counts_and_send_windows_are_refused() {
        assert!(load("[gate.limits]\ntoken_deadline_ms = 0").is_err());
        assert!(load("[gate.kcp]\nidle_timeout_ms = 1000").is_err());
        assert!(load("[gate.kcp]\nidle_timeout_ms = 1001").is_ok());
        assert!(load("[gate.limits]\nmax_head_bytes = 0").is_err());
        assert!(load("[gate.limits]\nbad_frames_before_close = 0").is_err());
        assert!(load("[gate.kcp]\nsend_window = 0").is_err());
        let smallest = "[gate.limits]\ntoken_deadline_ms = 1\nmax_head_bytes = 1\n\
                        bad_frames_before_close = 1\n\n[gate.kcp]\nsend_window = 1";
        assert!(load(smallest).is_ok());
    }

    #[test]
    fn a_missing_key_directory_fails_at_load() {
        let text = "[crypto]\nkeys_dir = \"/nonexistent/keys\"\n";
        assert!(load_config(&ConfigDoc::from_parts(text, Vec::new()).unwrap()).is_err());
    }
}
