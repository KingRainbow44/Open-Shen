use std::time::Duration;

/// Defaults: the 7.2 client's value where it has one, else official 3.4, else AstaPS.
#[derive(Clone, Debug)]
pub struct KcpConfig {
    /// The default, 1200, is the 7.2 client's own MTU.
    pub mtu: usize,
    pub send_window: u16,
    /// Also caps a message we send at `receive_window - 1` fragments.
    pub receive_window: u16,
    pub idle_timeout: Duration,
    pub max_sessions: usize,
    pub connects_per_second_per_ip: u32,
    /// Checked against the length of `snd_buf` plus `snd_queue`.
    pub wait_snd_max: usize,
    pub wait_snd_check_interval: Duration,
    /// Stricter than the official server, which follows a session to any source address.
    pub pin_peer_address: bool,
    /// Caps sessions yet to send a segment; at the cap a real client's connect drops too.
    pub max_pending_sessions: Option<usize>,
    /// At either session cap, closes the oldest non-lingering pending session for the connect.
    pub evict_oldest_pending: bool,
    /// Skips and counts a push over the client's mss (`mtu` less its header); official has no cap.
    pub cap_push_length: bool,
}

impl Default for KcpConfig {
    fn default() -> Self {
        Self {
            mtu: 1200,
            send_window: 256,
            receive_window: 256,
            idle_timeout: Duration::from_secs(30),
            max_sessions: 10_000,
            connects_per_second_per_ip: 50,
            wait_snd_max: 10_000,
            wait_snd_check_interval: Duration::from_secs(1),
            pin_peer_address: false,
            max_pending_sessions: None,
            evict_oldest_pending: false,
            cap_push_length: false,
        }
    }
}

pub(crate) const INTERVAL_MS: u32 = 10;
pub(crate) const FAST_RESEND: u32 = 2;
/// Transmits of one segment after which the link counts as dead (`KCP_DEADLINK`).
pub(crate) const DEAD_LINK: u32 = 20;
/// How long a dead link may wait for a late ack before the session closes.
pub(crate) const DEAD_LINK_GRACE_MS: u32 = 1000;
