use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use tracing::debug;

use crate::http::SdkState;
use crate::http::envelope::Api;

pub(crate) const GATE_ADDRESS_PATH: &str = "/dispatch/dispatch/getGateAddress";

/// `[sdk] gate_address`: `ip:port`, `[v6]:port` or `name:port`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct GateEndpoint {
    pub host: String,
    pub port: u16,
}

impl TryFrom<String> for GateEndpoint {
    type Error = String;

    fn try_from(endpoint: String) -> Result<Self, Self::Error> {
        let refused = || format!("`{endpoint}` is not host:port with a port above 0");
        let (host, port) = endpoint.rsplit_once(':').ok_or_else(refused)?;
        let host = match host.strip_prefix('[') {
            Some(v6) => v6.strip_suffix(']').ok_or_else(refused)?,
            None if host.contains(':') => return Err(refused()),
            None => host,
        };

        let port: u16 = port.parse().map_err(|_| refused())?;
        if host.is_empty() || port == 0 {
            return Err(refused());
        }

        Ok(Self { host: host.to_owned(), port })
    }
}

#[derive(Deserialize)]
pub(crate) struct GateQuery {
    region: Option<String>,
}

#[derive(Serialize)]
struct GateList<'a> {
    address_list: [GateEntry<'a>; 1],
}

#[derive(Serialize)]
struct GateEntry<'a> {
    ip: &'a str,
    port: u16,
}

/// The 7.2 client asks before its security tunnel and dials its built-in addresses on a failure.
pub(crate) async fn gate_address(
    State(state): State<SdkState>,
    query: Result<Query<GateQuery>, QueryRejection>,
) -> Response {
    let region = query.ok().and_then(|Query(query)| query.region);
    let config = &state.config;
    let regional = region.as_deref().and_then(|region| {
        let region = region.trim();
        let mut listed = config.gate_addresses.iter();
        listed.find_map(|(name, gate)| name.trim().eq_ignore_ascii_case(region).then_some(gate))
    });
    if regional.is_none() && !config.gate_addresses.is_empty() {
        debug!("getGateAddress names region {region:?}, which gate_addresses does not list");
    }

    let Some(gate) = regional.or(config.gate_address.as_ref()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let list = GateList {
        address_list: [GateEntry { ip: &gate.host, port: gate.port }],
    };

    Api::ok(list).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(text: &str) -> Result<GateEndpoint, String> {
        GateEndpoint::try_from(text.to_owned())
    }

    fn gate(host: &str, port: u16) -> Result<GateEndpoint, String> {
        Ok(GateEndpoint { host: host.to_owned(), port })
    }

    #[test]
    fn a_gate_endpoint_reads_an_ip_a_bracketed_v6_or_a_name_with_its_port() {
        assert_eq!(endpoint("127.0.0.1:22102"), gate("127.0.0.1", 22102));
        assert_eq!(endpoint("[::1]:22102"), gate("::1", 22102));
        assert_eq!(
            endpoint("gate.example.org:22101"),
            gate("gate.example.org", 22101)
        );
    }

    #[test]
    fn a_gate_endpoint_without_a_host_or_a_usable_port_is_refused() {
        for refused in [
            "127.0.0.1",
            ":22102",
            "127.0.0.1:0",
            "127.0.0.1:65536",
            "::1:22102",
            "[::1]",
            "[]:22102",
        ] {
            assert!(endpoint(refused).is_err(), "{refused}");
        }
    }
}
