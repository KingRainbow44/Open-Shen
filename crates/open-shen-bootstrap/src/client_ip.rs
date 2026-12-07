//! The `http` section sdk and dispatch share, and the client address it resolves.

use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU32;

use axum::http::HeaderMap;
use ipnet::IpNet;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpConfig {
    pub listen: SocketAddr,
    /// Peers whose forwarding headers are believed.
    ///
    /// Empty believes none.
    #[serde(default)]
    pub trusted_proxies: Vec<ProxyRange>,
    /// Hops the trusted proxies append to `X-Forwarded-For`.
    ///
    /// The client sits this far from the end.
    #[serde(default = "one")]
    pub trusted_proxy_count: NonZeroU32,
    /// Only with Cloudflare really in front: anyone else reaching a trusted proxy can forge it.
    #[serde(default)]
    pub trust_cf_connecting_ip: bool,
}

/// A trusted proxy: one address (`10.0.0.2`) or a CIDR range (`173.245.48.0/20`).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(try_from = "String")]
pub struct ProxyRange(IpNet);

#[derive(Debug, thiserror::Error)]
#[error("`{0}` is neither an address nor a CIDR range")]
pub struct ProxyRangeError(String);

impl ProxyRange {
    fn contains(&self, ip: IpAddr) -> bool {
        self.0.contains(&ip)
    }
}

impl TryFrom<String> for ProxyRange {
    type Error = ProxyRangeError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let range = text
            .parse::<IpNet>()
            .or_else(|_| text.parse::<IpAddr>().map(IpNet::from))
            .map_err(|_| ProxyRangeError(text))?;
        Ok(Self(range))
    }
}

impl HttpConfig {
    /// The peer is a trusted proxy, so its `X-Forwarded-*` headers are believed.
    pub fn trusts(&self, peer: IpAddr) -> bool {
        let peer = peer.to_canonical();
        self.trusted_proxies
            .iter()
            .any(|range| range.contains(peer))
    }

    /// A trusted peer's `CF-Connecting-IP` if switched on, else its counted hop, else the peer.
    pub fn client_ip(&self, peer: IpAddr, headers: &HeaderMap) -> IpAddr {
        let peer = peer.to_canonical();
        if !self.trusts(peer) {
            return peer;
        }

        self.trust_cf_connecting_ip
            .then(|| cloudflare(headers))
            .flatten()
            .or_else(|| forwarded_hop(headers, self.trusted_proxy_count))
            .map_or(peer, |ip| ip.to_canonical())
    }
}

fn one() -> NonZeroU32 {
    NonZeroU32::MIN
}

/// Two `CF-Connecting-IP` lines are ambiguous, so neither is believed.
fn cloudflare(headers: &HeaderMap) -> Option<IpAddr> {
    let mut values = headers.get_all("cf-connecting-ip").iter();
    let (Some(value), None) = (values.next(), values.next()) else {
        return None;
    };

    value.to_str().ok()?.trim().parse().ok()
}

/// Splits bytes, not text: a non-UTF-8 hop the client wrote must not hide the counted one.
fn forwarded_hop(headers: &HeaderMap, count: NonZeroU32) -> Option<IpAddr> {
    let mut hops = Vec::new();
    for line in headers.get_all("x-forwarded-for") {
        hops.extend(line.as_bytes().split(|&byte| byte == b','));
    }

    let from_end = usize::try_from(count.get()).ok()?;
    let index = hops.len().checked_sub(from_end)?;
    let hop = std::str::from_utf8(hops[index]).ok()?.trim();

    hop.parse()
        .or_else(|_| hop.parse::<SocketAddr>().map(|addr| addr.ip()))
        .ok()
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn http(proxies: &[&str], count: u32) -> HttpConfig {
        HttpConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            trusted_proxies: proxies
                .iter()
                .map(|text| ProxyRange::try_from(text.to_string()).unwrap())
                .collect(),
            trusted_proxy_count: NonZeroU32::new(count).unwrap(),
            trust_cf_connecting_ip: false,
        }
    }

    fn behind_cloudflare(proxies: &[&str]) -> HttpConfig {
        HttpConfig { trust_cf_connecting_ip: true, ..http(proxies, 1) }
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for &(name, value) in pairs {
            headers.append(name, value.parse().unwrap());
        }

        headers
    }

    #[test]
    fn proxy_ranges_take_an_address_or_a_cidr_range() {
        let single = ProxyRange::try_from("10.0.0.2".to_owned()).unwrap();
        assert!(single.contains(ip("10.0.0.2")));
        assert!(!single.contains(ip("10.0.0.3")));

        let range = ProxyRange::try_from("173.245.48.0/20".to_owned()).unwrap();
        assert!(range.contains(ip("173.245.63.255")));
        assert!(!range.contains(ip("173.245.64.0")));

        let v6 = ProxyRange::try_from("2400:cb00::/32".to_owned()).unwrap();
        assert!(v6.contains(ip("2400:cb00:1::1")));
        for bad in ["", "10.0.0", "10.0.0.0/33", "proxy.local"] {
            assert!(ProxyRange::try_from(bad.to_owned()).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_a_peer_inside_a_trusted_range_is_a_proxy() {
        let config = http(&["10.0.0.0/8"], 1);
        assert!(config.trusts(ip("10.0.0.2")));
        assert!(config.trusts(ip("::ffff:10.0.0.2")));
        assert!(!config.trusts(ip("203.0.113.9")));
        assert!(!http(&[], 1).trusts(ip("10.0.0.2")));
    }

    #[test]
    fn forwarding_headers_from_an_untrusted_peer_are_ignored() {
        let spoofed = headers(&[
            ("cf-connecting-ip", "198.51.100.1"),
            ("x-forwarded-for", "198.51.100.2"),
        ]);
        let peer = ip("203.0.113.9");
        assert_eq!(http(&[], 1).client_ip(peer, &spoofed), peer);
        assert_eq!(http(&["10.0.0.0/8"], 1).client_ip(peer, &spoofed), peer);

        let cloudflare = behind_cloudflare(&["10.0.0.0/8"]);
        assert_eq!(cloudflare.client_ip(peer, &spoofed), peer);
    }

    #[test]
    fn cloudflare_connecting_ip_is_ignored_unless_switched_on() {
        let both = headers(&[
            ("cf-connecting-ip", "198.51.100.1"),
            ("x-forwarded-for", "198.51.100.2"),
        ]);
        let config = http(&["10.0.0.0/8"], 1);
        assert_eq!(config.client_ip(ip("10.0.0.2"), &both), ip("198.51.100.2"));

        let alone = headers(&[("cf-connecting-ip", "198.51.100.1")]);
        assert_eq!(config.client_ip(ip("10.0.0.2"), &alone), ip("10.0.0.2"));
    }

    #[test]
    fn cloudflare_connecting_ip_wins_from_a_trusted_proxy() {
        let both = headers(&[
            ("cf-connecting-ip", "198.51.100.1"),
            ("x-forwarded-for", "198.51.100.2"),
        ]);
        let config = behind_cloudflare(&["10.0.0.0/8"]);
        assert_eq!(config.client_ip(ip("10.0.0.2"), &both), ip("198.51.100.1"));

        let twice = headers(&[
            ("cf-connecting-ip", "198.51.100.1"),
            ("cf-connecting-ip", "198.51.100.3"),
            ("x-forwarded-for", "198.51.100.2"),
        ]);
        assert_eq!(config.client_ip(ip("10.0.0.2"), &twice), ip("198.51.100.2"));

        let junk = headers(&[
            ("cf-connecting-ip", "junk"),
            ("x-forwarded-for", "198.51.100.2"),
        ]);
        assert_eq!(config.client_ip(ip("10.0.0.2"), &junk), ip("198.51.100.2"));
    }

    #[test]
    fn the_forwarded_hop_is_counted_from_the_right() {
        let appended = headers(&[("x-forwarded-for", "127.0.0.1, 198.51.100.2, 10.0.0.5")]);
        let peer = ip("10.0.0.2");
        let one = http(&["10.0.0.0/8"], 1).client_ip(peer, &appended);
        assert_eq!(one, ip("10.0.0.5"));

        let two = http(&["10.0.0.0/8"], 2).client_ip(peer, &appended);
        assert_eq!(two, ip("198.51.100.2"));
    }

    #[test]
    fn a_forwarded_hop_may_carry_a_port() {
        let config = http(&["10.0.0.0/8"], 1);
        let peer = ip("10.0.0.2");
        let v4 = headers(&[("x-forwarded-for", "198.51.100.2:5555")]);
        assert_eq!(config.client_ip(peer, &v4), ip("198.51.100.2"));

        let v6 = headers(&[("x-forwarded-for", "[2001:db8::1]:443")]);
        assert_eq!(config.client_ip(peer, &v6), ip("2001:db8::1"));
    }

    #[test]
    fn forwarded_for_lines_are_read_as_one_list() {
        let split = headers(&[
            ("x-forwarded-for", "127.0.0.1"),
            ("x-forwarded-for", "198.51.100.2"),
        ]);
        let config = http(&["10.0.0.0/8"], 1);
        assert_eq!(config.client_ip(ip("10.0.0.2"), &split), ip("198.51.100.2"));
    }

    #[test]
    fn a_non_utf8_hop_the_client_wrote_does_not_hide_the_counted_hop() {
        let mut forged = HeaderMap::new();
        let value = HeaderValue::from_bytes(b"\xff, 198.51.100.2").unwrap();
        forged.append("x-forwarded-for", value);

        let config = http(&["10.0.0.0/8"], 1);
        assert_eq!(
            config.client_ip(ip("10.0.0.2"), &forged),
            ip("198.51.100.2")
        );
    }

    #[test]
    fn a_short_or_unparsable_forwarded_list_falls_back_to_the_peer() {
        let peer = ip("10.0.0.2");
        let short = headers(&[("x-forwarded-for", "198.51.100.2")]);
        assert_eq!(http(&["10.0.0.0/8"], 2).client_ip(peer, &short), peer);

        let junk = headers(&[("x-forwarded-for", "198.51.100.2, junk")]);
        assert_eq!(http(&["10.0.0.0/8"], 1).client_ip(peer, &junk), peer);

        let empty = headers(&[("x-forwarded-for", "198.51.100.2,")]);
        assert_eq!(http(&["10.0.0.0/8"], 1).client_ip(peer, &empty), peer);
        assert_eq!(
            http(&["10.0.0.0/8"], 1).client_ip(peer, &HeaderMap::new()),
            peer
        );
    }

    #[test]
    fn an_ipv4_mapped_peer_reads_as_ipv4() {
        let mapped = ip("::ffff:10.0.0.2");
        let forwarded = headers(&[("x-forwarded-for", "::ffff:198.51.100.2")]);
        let config = http(&["10.0.0.0/8"], 1);
        assert_eq!(config.client_ip(mapped, &forwarded), ip("198.51.100.2"));
        assert_eq!(
            http(&[], 1).client_ip(mapped, &HeaderMap::new()),
            ip("10.0.0.2")
        );
    }
}
