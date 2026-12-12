//! Server plugins at dispatch: the `region.list` and `region.current` checks.

use std::net::IpAddr;
use std::sync::Arc;

use open_shen_plugin_host::wit::events::{
    Check, GateAddress as WitGate, RegionCurrentRequest, RegionEntry, RegionListRequest,
};
use open_shen_plugin_host::{PluginHost, printable};
use open_shen_proto::game::{QueryRegionListHttpRsp, RegionSimpleInfo};
use open_shen_types::Retcode;
use tracing::info;

use crate::config::DEFAULT_KIND;
use crate::gates::GateAddress;
use crate::region::cur::{Ask, Decision};
use crate::region::list::failure;

/// None when no plugin loaded for dispatch.
pub(crate) type Plugins = Option<Arc<PluginHost>>;

/// The list the plugins leave, or the failure answer when one denies or none is left.
pub(crate) async fn region_list(
    plugins: &Plugins,
    mut rsp: QueryRegionListHttpRsp,
    client: IpAddr,
    version: &str,
) -> QueryRegionListHttpRsp {
    let Some(plugins) = plugins else {
        return rsp;
    };
    if rsp.retcode != Retcode::SUCC.0 {
        return rsp;
    }

    let request = RegionListRequest {
        address: client.to_string(),
        version: version.to_owned(),
        regions: rsp.region_list.iter().map(entry).collect(),
    };
    let regions = match plugins.ask(Check::RegionList(request)).await {
        Ok(Check::RegionList(request)) => request.regions,
        Ok(_) => unreachable!("a region.list check stays one"),
        Err(reason) => {
            let reason = printable(&reason);
            info!("a plugin refused the region list to {client}: {reason}");
            return failure();
        }
    };
    if regions.is_empty() {
        return failure();
    }

    rsp.region_list = regions
        .into_iter()
        .map(|region| info(&rsp.region_list, region))
        .collect();
    rsp
}

/// The decision with the gate the plugins chose, or no gate when one denies.
///
/// Blocks on the plugins, so it runs where the answer is sealed.
pub(crate) fn cur_region<'a>(
    plugins: &Plugins,
    decision: Decision<'a>,
    ask: &Ask<'_>,
) -> Decision<'a> {
    let Some(plugins) = plugins else {
        return decision;
    };
    let Decision::Serve { version, proto, region, mut gate } = decision else {
        return decision;
    };

    let request = RegionCurrentRequest {
        region: ask.region.to_owned(),
        address: ask.client_ip.to_string(),
        version: version.text.clone(),
        gate: wit_gate(&gate.address),
    };
    match plugins.ask_blocking(Check::RegionCurrent(request)) {
        Ok(Check::RegionCurrent(request)) => gate.address = gate_address(request.gate),
        Ok(_) => unreachable!("a region.current check stays one"),
        // As if no gate were up: the reason has no field the client shows.
        Err(reason) => {
            let reason = printable(&reason);
            info!(
                "a plugin refused region {} to {}: {reason}",
                ask.region, ask.client_ip
            );
            return Decision::NoGate { proto };
        }
    }

    Decision::Serve { version, proto, region, gate }
}

fn entry(info: &RegionSimpleInfo) -> RegionEntry {
    RegionEntry {
        name: info.name.clone(),
        title: info.title.clone(),
        dispatch_url: info.dispatch_url.clone(),
    }
}

/// A listed region keeps its type; one a plugin added takes the default.
fn info(listed: &[RegionSimpleInfo], entry: RegionEntry) -> RegionSimpleInfo {
    let same = listed.iter().find(|info| info.name == entry.name);
    let kind = same.map_or(DEFAULT_KIND, |info| info.r#type.as_str());

    RegionSimpleInfo {
        r#type: kind.to_owned(),
        name: entry.name,
        title: entry.title,
        dispatch_url: entry.dispatch_url,
        ..same.cloned().unwrap_or_default()
    }
}

fn wit_gate(address: &GateAddress) -> WitGate {
    match address {
        GateAddress::Ip { host, port } => WitGate { host: host.clone(), port: *port },
        GateAddress::Domain { name, port } => WitGate { host: name.clone(), port: *port },
    }
}

fn gate_address(gate: WitGate) -> GateAddress {
    let WitGate { host, port } = gate;
    if host.parse::<IpAddr>().is_ok() {
        GateAddress::Ip { host, port }
    } else {
        GateAddress::Domain { name: host, port }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use open_shen_plugin_host::fixtures::Fixtures;
    use open_shen_proto::Version;
    use open_shen_transport::{Identity, Region, Scope, ServerId, ServiceKind};

    use super::*;
    use crate::gates::Chosen;
    use crate::region::cur::CurRegionQuery;
    use crate::version::ClientVersion;

    const HEARD: &str = "command.register";
    const LIST: &str = "check.dispatch.region.list";
    const CURRENT: &str = "check.dispatch.region.current";
    const CLIENT: IpAddr = IpAddr::V4(Ipv4Addr::new(10, 1, 2, 3));
    const VERSION: &str = "OSRELWin7.2.0";

    fn plugins(test: &str, nodes: &[&str], config: &str) -> (Fixtures, Plugins) {
        let fixtures = Fixtures::new(test).add("rules", "service_rules", "dispatch", nodes, config);
        let id = ServerId::new(1).unwrap();
        let dispatch = Identity::new(Scope::Global, ServiceKind::Dispatch, id).unwrap();
        let host = fixtures.host(&dispatch, &[]);

        (fixtures, Some(Arc::new(host)))
    }

    fn listed(names: &[&str]) -> QueryRegionListHttpRsp {
        let info = |name: &&str| RegionSimpleInfo {
            name: (*name).to_owned(),
            title: name.to_uppercase(),
            r#type: "BETA_PUBLIC".into(),
            dispatch_url: format!("https://example.org/query_cur_region/{name}"),
            ..RegionSimpleInfo::default()
        };
        QueryRegionListHttpRsp {
            retcode: Retcode::SUCC.0,
            region_list: names.iter().map(info).collect(),
            ..QueryRegionListHttpRsp::default()
        }
    }

    fn names(rsp: &QueryRegionListHttpRsp) -> Vec<&str> {
        rsp.region_list
            .iter()
            .map(|region| region.name.as_str())
            .collect()
    }

    fn served<'a>(region: &'a Region, host: &str) -> Decision<'a> {
        let version = ClientVersion::parse(VERSION).unwrap();
        let proto = Version::from_client_version(&version.text).unwrap();
        let address = GateAddress::Ip { host: host.to_owned(), port: 22_102 };
        let gate = Chosen { server: ServerId::new(3).unwrap(), address };

        Decision::Serve { version, proto, region, gate }
    }

    fn query() -> CurRegionQuery {
        CurRegionQuery {
            version: Some(VERSION.into()),
            ..CurRegionQuery::default()
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_hidden_region_leaves_the_list_and_the_rest_keep_their_fields() {
        let (_fixtures, plugins) = plugins("dispatch-hide", &[HEARD, LIST], "hide region eu");

        let rsp = region_list(&plugins, listed(&["dev", "eu"]), CLIENT, VERSION).await;

        assert_eq!(names(&rsp), ["dev"]);
        let dev = &rsp.region_list[0];
        assert_eq!(
            (dev.title.as_str(), dev.r#type.as_str()),
            ("DEV", "BETA_PUBLIC")
        );
        assert_eq!(dev.dispatch_url, "https://example.org/query_cur_region/dev");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_list_left_empty_answers_fail() {
        let (_fixtures, plugins) = plugins("dispatch-empty", &[HEARD, LIST], "hide region dev");

        let rsp = region_list(&plugins, listed(&["dev"]), CLIENT, VERSION).await;

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert!(rsp.region_list.is_empty());
    }

    #[test]
    fn a_denied_region_answers_as_if_no_gate_were_up() {
        let (_fixtures, plugins) = plugins("dispatch-deny", &[HEARD, CURRENT], "deny region dev");
        let (dev, eu) = (Region::new("dev").unwrap(), Region::new("eu").unwrap());
        let query = query();
        let ask = |region| Ask { region, query: &query, client_ip: CLIENT };

        let denied = cur_region(&plugins, served(&dev, "10.0.0.1"), &ask("dev"));
        let allowed = cur_region(&plugins, served(&eu, "10.0.0.1"), &ask("eu"));

        assert!(matches!(denied, Decision::NoGate { .. }), "{denied:?}");
        assert!(matches!(allowed, Decision::Serve { .. }), "{allowed:?}");
    }

    #[test]
    fn a_replaced_gate_is_served_by_ip_or_by_name() {
        let by_ip = plugins("dispatch-ip", &[HEARD, CURRENT], "gate 192.0.2.7 22101");
        let by_name = plugins(
            "dispatch-name",
            &[HEARD, CURRENT],
            "gate gate.example.org 443",
        );
        let dev = Region::new("dev").unwrap();
        let query = query();
        let ask = Ask { region: "dev", query: &query, client_ip: CLIENT };

        let ip = cur_region(&by_ip.1, served(&dev, "10.0.0.1"), &ask);
        let name = cur_region(&by_name.1, served(&dev, "10.0.0.1"), &ask);

        let Decision::Serve { gate: ip, .. } = ip else {
            panic!("{ip:?}")
        };
        let Decision::Serve { gate: name, .. } = name else {
            panic!("{name:?}")
        };
        let host = "192.0.2.7".to_owned();
        assert_eq!(ip.address, GateAddress::Ip { host, port: 22_101 });
        let name_ = "gate.example.org".to_owned();
        assert_eq!(name.address, GateAddress::Domain { name: name_, port: 443 });
    }
}
