use std::net::IpAddr;

use open_shen_proto::game::query_curr_region_http_rsp::Detail;
use open_shen_proto::game::{
    ForceUpdateInfo, QueryCurrRegionHttpRsp, RegionInfo, ResVersionConfig, StopServerInfo,
};
use open_shen_proto::{Message, StandaloneRef, Version};
use open_shen_transport::{GateTicket, Region, StopServerWindow};
use open_shen_types::Retcode;
use serde::Deserialize;

use crate::config::{HotfixConfig, ResVersionConfigToml};
use crate::gates::{Chosen, GateAddress, GateTable};
use crate::hotfix::hotfix_for;
use crate::maintenance::Maintenance;
use crate::seal::seal_region_config;
use crate::version::ClientVersion;
use crate::{DispatchError, DispatchState};

/// Every parameter as text; parse failures become decisions, never a 400.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct CurRegionQuery {
    pub version: Option<String>,
    pub key_id: Option<String>,
    #[serde(rename = "dispatchSeed")]
    pub dispatch_seed: Option<String>,
    pub aid: Option<String>,
}

/// One `GET /query_cur_region/{region}`.
pub struct Ask<'q> {
    pub region: &'q str,
    pub query: &'q CurRegionQuery,
    /// Peer or trusted first `X-Forwarded-For` hop; `None` matches no allow list.
    pub client_ip: Option<IpAddr>,
}

#[derive(Clone, Copy, Debug)]
pub struct Now {
    /// Monotonic, for gate liveness.
    pub gate_ms: u64,
    /// Wall clock, for stop windows.
    pub unix_secs: i64,
}

#[derive(Debug)]
pub enum Decision<'a> {
    UnknownRegion,
    BadVersion,
    ForceUpdate {
        proto: Version,
        client: ClientVersion,
        accepted: &'a [String],
        url: &'a str,
    },
    Stopped {
        proto: Version,
        window: StopServerWindow,
    },
    NoGate {
        proto: Version,
    },
    Serve {
        version: ClientVersion,
        proto: Version,
        region: &'a Region,
        gate: Chosen,
    },
}

/// The official server's order: region, version, accepted version, stop window, gate.
pub fn decide<'a>(
    state: &'a DispatchState,
    table: &mut GateTable,
    maintenance: &Maintenance,
    ask: &Ask<'_>,
    now: Now,
    pick: impl FnOnce(usize) -> usize,
) -> Decision<'a> {
    let Some((region, config)) = Region::new(ask.region)
        .ok()
        .and_then(|region| state.regions.get_key_value(&region))
    else {
        return Decision::UnknownRegion;
    };
    let parsed = ask.query.version.as_deref().and_then(ClientVersion::parse);
    let Some((version, proto)) = parsed.and_then(|version| {
        let proto = Version::from_client_version(&version.text)?;
        Some((version, proto))
    }) else {
        return Decision::BadVersion;
    };
    if !config.accept_versions.contains(&version.major_minor()) {
        return Decision::ForceUpdate {
            proto,
            client: version,
            accepted: &config.accept_versions,
            url: &config.force_update_url,
        };
    }
    if let Some(window) = maintenance.window(region, config)
        && (window.begin_unix_secs..window.end_unix_secs).contains(&now.unix_secs)
        && !ask
            .client_ip
            .is_some_and(|ip| window.allow_ips.contains(&ip))
    {
        return Decision::Stopped {
            proto,
            window: window.clone(),
        };
    }
    let Some(gate) = table.choose(region, now.gate_ms, pick) else {
        return Decision::NoGate { proto };
    };
    Decision::Serve {
        version,
        proto,
        region,
        gate,
    }
}

/// The body before sealing; `UnknownRegion` and `BadVersion` use base numbering.
pub fn build_cur_region(
    decision: Decision<'_>,
    state: &DispatchState,
) -> Result<Vec<u8>, DispatchError> {
    let (proto, rsp) = match decision {
        Decision::UnknownRegion => {
            return Ok(failure(Retcode::SVR_ERROR, "Not Found region config").encode_to_vec());
        }
        Decision::BadVersion => {
            return Ok(failure(Retcode::SVR_ERROR, "Not Found version config").encode_to_vec());
        }
        Decision::ForceUpdate {
            proto,
            client,
            accepted,
            url,
        } => {
            let message = format!(
                "server accepts {}, client is {}",
                accepted.join(", "),
                client.text
            );
            let mut rsp = failure(Retcode::CLIENT_FORCE_UPDATE, &message);
            rsp.detail = Some(Detail::ForceUpdate(ForceUpdateInfo {
                force_update_url: url.to_owned(),
                ..ForceUpdateInfo::default()
            }));
            (proto, rsp)
        }
        Decision::Stopped { proto, window } => {
            let mut rsp = failure(Retcode::STOP_SERVER, &window.message);
            rsp.detail = Some(Detail::StopServer(StopServerInfo {
                stop_begin_time: unix_u32(window.begin_unix_secs),
                stop_end_time: unix_u32(window.end_unix_secs),
                url: window.url,
                content_msg: window.message,
                ..StopServerInfo::default()
            }));
            (proto, rsp)
        }
        Decision::NoGate { proto } => (proto, failure(Retcode::FAIL, "No gate available")),
        Decision::Serve {
            version,
            proto,
            region,
            gate,
        } => (proto, served(state, &version, region, &gate)?),
    };
    let mut out = Vec::new();
    proto.encode_standalone(StandaloneRef::QueryCurrRegionHttpRsp(&rsp), &mut out)?;
    Ok(out)
}

fn failure(retcode: Retcode, msg: &str) -> QueryCurrRegionHttpRsp {
    QueryCurrRegionHttpRsp {
        retcode: retcode.0,
        msg: msg.to_owned(),
        ..QueryCurrRegionHttpRsp::default()
    }
}

fn served(
    state: &DispatchState,
    version: &ClientVersion,
    region: &Region,
    gate: &Chosen,
) -> Result<QueryCurrRegionHttpRsp, DispatchError> {
    let config = &state.regions[region];
    let hotfix = hotfix_for(&version.text, &state.config.hotfix);
    let mut info = hotfix.map(region_info).unwrap_or_default();
    match &gate.address {
        GateAddress::Ip { host, port } => {
            info.gateserver_ip = host.clone();
            info.gateserver_port = u32::from(*port);
        }
        GateAddress::Domain { name, port } => {
            info.use_gateserver_domain_name = true;
            info.gateserver_domain_name = name.clone();
            info.gateserver_port = u32::from(*port);
        }
    }
    let ticket = GateTicket {
        client_version: version.text.clone(),
        region: region.clone(),
    };
    Ok(QueryCurrRegionHttpRsp {
        retcode: Retcode::SUCC.0,
        region_info: Some(info),
        client_secret_key: state.region_ec2b[region].as_bytes().to_vec(),
        region_custom_config_encrypted: seal_region_config(
            &config.region_custom_config,
            &state.keys,
        )?,
        connect_gate_ticket: ticket.encode_signed(&state.keys),
        ..QueryCurrRegionHttpRsp::default()
    })
}

fn region_info(hotfix: HotfixConfig) -> RegionInfo {
    RegionInfo {
        area_type: hotfix.area_type,
        game_biz: hotfix.game_biz,
        resource_url: hotfix.resource_url,
        resource_url_bak: hotfix.resource_url_bak,
        next_resource_url: hotfix.next_resource_url,
        data_url: hotfix.data_url,
        data_url_bak: hotfix.data_url_bak,
        client_data_version: hotfix.client_data_version,
        client_silence_data_version: hotfix.client_silence_data_version,
        client_data_md5: hotfix.client_data_md5,
        client_silence_data_md5: hotfix.client_silence_data_md5,
        client_version_suffix: hotfix.client_version_suffix,
        client_silence_version_suffix: hotfix.client_silence_version_suffix,
        res_version_config: hotfix.res_version_config.map(res_version_config),
        next_res_version_config: hotfix.next_res_version_config.map(res_version_config),
        ..RegionInfo::default()
    }
}

fn res_version_config(toml: ResVersionConfigToml) -> ResVersionConfig {
    ResVersionConfig {
        version: toml.version,
        md5: toml.md5,
        release_total_size: toml.release_total_size,
        version_suffix: toml.version_suffix,
        branch: toml.branch,
        relogin: toml.relogin,
        ..ResVersionConfig::default()
    }
}

/// The client's stop times are `uint32` Unix seconds.
fn unix_u32(secs: i64) -> u32 {
    u32::try_from(secs.max(0)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use open_shen_crypto::Ec2b;
    use open_shen_transport::proto::{GateHeartbeatNotify, GateState};
    use open_shen_transport::{Incarnation, ServerId};

    use super::*;
    use crate::testing::{DEV, state};

    const NOW: Now = Now {
        gate_ms: 1_000,
        unix_secs: 1_763_300_500,
    };
    const CLIENT: IpAddr = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9));
    const WINDOW: &str = "[dispatch.regions.dev.stop_server]\nbegin = 1763300000\n\
                          end = 1763310000\nmessage = \"Back at 18:00 UTC\"\n\
                          url = \"https://status.example.org\"\nallow_ips = [\"127.0.0.1\"]\n";

    fn query(version: &str) -> CurRegionQuery {
        CurRegionQuery {
            version: Some(version.into()),
            key_id: Some("2".into()),
            ..CurRegionQuery::default()
        }
    }

    fn gates(hosts: &[&str]) -> GateTable {
        let mut table = GateTable::default();
        let dev = Region::new("dev").unwrap();
        for (index, host) in (1..).zip(hosts) {
            let beat = GateHeartbeatNotify {
                host: (*host).into(),
                port: 22101,
                state: GateState::LIVE,
                interval_ms: 5_000,
                ..GateHeartbeatNotify::default()
            };
            let id = ServerId::new(index).unwrap();
            table.observe(&dev, id, Incarnation::new(9).unwrap(), &beat, 0);
        }
        table
    }

    fn ask<'q>(region: &'q str, query: &'q CurRegionQuery, client_ip: IpAddr) -> Ask<'q> {
        Ask {
            region,
            query,
            client_ip: Some(client_ip),
        }
    }

    fn first(_: usize) -> usize {
        0
    }

    fn answer(
        state: &DispatchState,
        table: &mut GateTable,
        query: &CurRegionQuery,
    ) -> QueryCurrRegionHttpRsp {
        let maintenance = Maintenance::default();
        let decision = decide(
            state,
            table,
            &maintenance,
            &ask("dev", query, CLIENT),
            NOW,
            first,
        );
        let plain = build_cur_region(decision, state).unwrap();
        QueryCurrRegionHttpRsp::decode(&plain).unwrap()
    }

    #[test]
    fn decide_checks_region_then_version_then_stop_window_then_gate() {
        let state = state("", &format!("{DEV}{WINDOW}"));
        let maintenance = Maintenance::default();
        let mut empty = GateTable::default();
        let mut decide_with = |region: &str, version: Option<&str>, now: Now| {
            let query = CurRegionQuery {
                version: version.map(str::to_owned),
                ..CurRegionQuery::default()
            };
            let ask = ask(region, &query, CLIENT);
            format!(
                "{:?}",
                decide(&state, &mut empty, &maintenance, &ask, now, first)
            )
        };
        assert_eq!(decide_with("eu", Some("bad"), NOW), "UnknownRegion");
        assert_eq!(decide_with("global", None, NOW), "UnknownRegion");
        assert_eq!(decide_with("dev", None, NOW), "BadVersion");
        assert_eq!(decide_with("dev", Some("OSRELWin7.2"), NOW), "BadVersion");
        assert!(decide_with("dev", Some("OSRELWin7.2.0"), NOW).starts_with("Stopped"));
        let after = Now {
            unix_secs: 1_763_310_000,
            ..NOW
        };
        assert!(decide_with("dev", Some("OSRELWin7.2.0"), after).starts_with("NoGate"));
        let mut table = gates(&["10.0.0.1"]);
        let query = query("OSRELWin7.2.0");
        let served = decide(
            &state,
            &mut table,
            &maintenance,
            &ask("dev", &query, CLIENT),
            after,
            first,
        );
        assert!(matches!(served, Decision::Serve { .. }));
        let unaccepted = DEV.replace("[\"7.2\"]", "[\"7.1\"]");
        let old = crate::testing::state("", &format!("{unaccepted}{WINDOW}"));
        let forced = decide(
            &old,
            &mut gates(&["10.0.0.1"]),
            &maintenance,
            &ask("dev", &query, CLIENT),
            NOW,
            first,
        );
        assert!(matches!(forced, Decision::ForceUpdate { .. }));

        let stopped = answer(&state, &mut gates(&["10.0.0.1"]), &query);
        assert_eq!(stopped.retcode, Retcode::STOP_SERVER.0);
        assert_eq!(stopped.msg, "Back at 18:00 UTC");
        let info = StopServerInfo {
            stop_begin_time: 1_763_300_000,
            stop_end_time: 1_763_310_000,
            url: "https://status.example.org".into(),
            content_msg: "Back at 18:00 UTC".into(),
            ..StopServerInfo::default()
        };
        assert_eq!(stopped.detail, Some(Detail::StopServer(info)));
        let unknown = build_cur_region(Decision::UnknownRegion, &state).unwrap();
        let unknown = QueryCurrRegionHttpRsp::decode(&unknown).unwrap();
        assert_eq!(
            (unknown.retcode, unknown.msg.as_str()),
            (1, "Not Found region config")
        );
        let no_gate = answer(
            &crate::testing::state("", DEV),
            &mut GateTable::default(),
            &query,
        );
        assert_eq!(
            (no_gate.retcode, no_gate.msg.as_str()),
            (-1, "No gate available")
        );
    }

    #[test]
    fn a_runtime_maintenance_window_stops_the_region() {
        let state = state("", DEV);
        let mut maintenance = Maintenance::default();
        let value = r#"{"begin": 1763300000, "end": 1763310000, "message": "runtime"}"#;
        maintenance.apply("maintenance/dev", value).unwrap();
        let query = query("OSRELWin7.2.0");
        let mut table = gates(&["10.0.0.1"]);
        let decision = decide(
            &state,
            &mut table,
            &maintenance,
            &ask("dev", &query, CLIENT),
            NOW,
            first,
        );
        assert!(
            matches!(decision, Decision::Stopped { window, .. } if window.message == "runtime")
        );
    }

    #[test]
    fn an_unaccepted_version_answers_force_update_with_the_configured_url() {
        let region = DEV.replace("[\"7.2\"]", "[\"7.1\"]");
        let url = "force_update_url = \"https://example.org/update\"\n";
        let state = state("", &format!("{region}{url}"));
        let rsp = answer(&state, &mut gates(&["10.0.0.1"]), &query("OSRELWin7.2.0"));
        assert_eq!(rsp.retcode, Retcode::CLIENT_FORCE_UPDATE.0);
        assert!(
            rsp.msg.contains("7.1") && rsp.msg.contains("OSRELWin7.2.0"),
            "{}",
            rsp.msg
        );
        let info = ForceUpdateInfo {
            force_update_url: "https://example.org/update".into(),
            ..ForceUpdateInfo::default()
        };
        assert_eq!(rsp.detail, Some(Detail::ForceUpdate(info)));
        assert!(rsp.region_info.is_none());
    }

    #[test]
    fn inside_the_stop_window_a_listed_ip_is_still_served() {
        let state = state("", &format!("{DEV}{WINDOW}"));
        let maintenance = Maintenance::default();
        let mut table = gates(&["10.0.0.1"]);
        let query = query("OSRELWin7.2.0");
        let local = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let decision = decide(
            &state,
            &mut table,
            &maintenance,
            &ask("dev", &query, local),
            NOW,
            first,
        );
        assert!(matches!(decision, Decision::Serve { .. }));
    }

    #[test]
    fn an_unknown_client_ip_matches_no_allow_list() {
        let wildcard = WINDOW.replace("127.0.0.1", "0.0.0.0");
        let state = state("", &format!("{DEV}{wildcard}"));
        let query = query("OSRELWin7.2.0");
        let unknown = Ask {
            client_ip: None,
            ..ask("dev", &query, CLIENT)
        };
        let decision = decide(
            &state,
            &mut gates(&["10.0.0.1"]),
            &Maintenance::default(),
            &unknown,
            NOW,
            first,
        );
        assert!(matches!(decision, Decision::Stopped { .. }));
    }

    #[test]
    fn the_success_response_carries_the_chosen_gates_address_and_the_region_secret() {
        let state = state("", DEV);
        let rsp = answer(&state, &mut gates(&["10.0.0.1"]), &query("OSRELWin7.2.0"));
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let info = rsp.region_info.unwrap();
        assert_eq!(
            (info.gateserver_ip.as_str(), info.gateserver_port),
            ("10.0.0.1", 22101)
        );
        assert!(!info.use_gateserver_domain_name && info.secret_key.is_empty());
        assert_eq!(rsp.client_secret_key, Ec2b::for_region("dev").as_bytes());
        assert!(!rsp.region_custom_config_encrypted.is_empty());
        assert!(rsp.client_region_custom_config_encrypted.is_empty());
    }

    #[test]
    fn a_domain_gate_is_sent_by_name() {
        let state = state("", DEV);
        let mut table = GateTable::default();
        let beat = GateHeartbeatNotify {
            domain: "gate.example.org".into(),
            port: 22102,
            state: GateState::LIVE,
            interval_ms: 5_000,
            ..GateHeartbeatNotify::default()
        };
        let dev = Region::new("dev").unwrap();
        table.observe(
            &dev,
            ServerId::new(1).unwrap(),
            Incarnation::new(1).unwrap(),
            &beat,
            0,
        );
        let info = answer(&state, &mut table, &query("OSRELWin7.2.0"))
            .region_info
            .unwrap();
        assert!(info.use_gateserver_domain_name);
        assert_eq!(info.gateserver_domain_name, "gate.example.org");
        assert_eq!(
            (info.gateserver_ip.as_str(), info.gateserver_port),
            ("", 22102)
        );
    }

    #[test]
    fn every_gate_of_a_region_is_served_with_the_same_secret() {
        let state = state("", DEV);
        let mut table = gates(&["10.0.0.1", "10.0.0.2"]);
        let one = answer(&state, &mut table, &query("OSRELWin7.2.0"));
        let two = answer(&state, &mut table, &query("OSRELWin7.2.0"));
        let ip =
            |rsp: &QueryCurrRegionHttpRsp| rsp.region_info.as_ref().unwrap().gateserver_ip.clone();
        assert_ne!(ip(&one), ip(&two));
        assert_eq!(one.client_secret_key, two.client_secret_key);
    }

    #[test]
    fn the_region_secret_is_derived_from_the_name_not_the_title() {
        let titled = DEV.replace("Open Shen", "dev-title");
        let state = state("", &titled);
        let dev = Region::new("dev").unwrap();
        assert_eq!(
            state.region_ec2b[&dev].as_bytes(),
            Ec2b::for_region("dev").as_bytes()
        );
        assert_ne!(
            state.region_ec2b[&dev].as_bytes(),
            Ec2b::for_region("dev-title").as_bytes()
        );
    }

    #[test]
    fn a_client_version_without_a_built_codec_answers_not_found_version_config() {
        let region = DEV.replace("[\"7.2\"]", "[\"6.0\", \"7.2\"]");
        let state = state("", &region);
        let rsp = answer(&state, &mut gates(&["10.0.0.1"]), &query("OSRELWin6.0.0"));
        assert_eq!(
            (rsp.retcode, rsp.msg.as_str()),
            (1, "Not Found version config")
        );
    }

    #[test]
    fn a_matching_hotfix_entry_fills_the_resource_fields() {
        let hotfix = "[[dispatch.hotfix]]\nversion = \"OSRELWin7.2.0\"\n\
                      resource_url = \"https://cdn.example.org/res\"\n\
                      data_url = \"https://cdn.example.org/data\"\nclient_data_version = 5\n\
                      client_data_md5 = \"md5\"\ngame_biz = \"hk4e_global\"\n\
                      [dispatch.hotfix.res_version_config]\nversion = 6\nbranch = \"rel\"\n";
        let state = state("", &format!("{DEV}{hotfix}"));
        let info = answer(&state, &mut gates(&["10.0.0.1"]), &query("OSRELWin7.2.0"))
            .region_info
            .unwrap();
        assert_eq!(info.resource_url, "https://cdn.example.org/res");
        assert_eq!(info.data_url, "https://cdn.example.org/data");
        assert_eq!(
            (info.client_data_version, info.client_data_md5.as_str()),
            (5, "md5")
        );
        assert_eq!(info.game_biz, "hk4e_global");
        let res = info.res_version_config.unwrap();
        assert_eq!((res.version, res.branch.as_str()), (6, "rel"));
    }

    #[test]
    fn the_7_2_build_gets_the_built_in_revisions_without_a_hotfix_entry() {
        let state = state("", DEV);
        let info = answer(&state, &mut gates(&["10.0.0.1"]), &query("OSRELWin7.2.0"))
            .region_info
            .unwrap();
        assert_eq!(info.res_version_config.unwrap().version, 49411577);
        assert_eq!(info.client_silence_data_version, 49291486);
        assert_eq!(info.client_data_version, 49419538);
        assert!(info.resource_url.is_empty() && info.client_version_suffix.is_empty());
    }

    #[test]
    fn a_hotfix_entry_replaces_the_built_in_revisions_for_its_version() {
        let hotfix = "[[dispatch.hotfix]]\nversion = \"OSRELWin7.2.0\"\nclient_data_version = 5\n";
        let state = state("", &format!("{DEV}{hotfix}"));
        let info = answer(&state, &mut gates(&["10.0.0.1"]), &query("OSRELWin7.2.0"))
            .region_info
            .unwrap();
        assert_eq!(info.client_data_version, 5);
        assert_eq!(info.client_silence_data_version, 0);
        assert!(info.res_version_config.is_none());
    }

    #[test]
    fn the_response_ticket_names_the_request_version_and_region() {
        let state = state("", DEV);
        let rsp = answer(&state, &mut gates(&["10.0.0.1"]), &query("OSRELWin7.2.0"));
        let ticket = GateTicket::parse(&rsp.connect_gate_ticket, &state.keys.server_public());
        let expected = GateTicket {
            client_version: "OSRELWin7.2.0".into(),
            region: Region::new("dev").unwrap(),
        };
        assert_eq!(ticket, Ok(expected));
    }
}
