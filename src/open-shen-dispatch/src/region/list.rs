use std::net::IpAddr;

use axum::http::HeaderMap;
use open_shen_proto::Version;
use open_shen_proto::game::{QueryRegionListHttpRsp, RegionSimpleInfo};
use open_shen_types::Retcode;

use crate::DispatchState;
use crate::config::{DispatchConfig, RegionConfig};
use crate::region::seal::xor_client_config;
use crate::version::ClientVersion;

/// Lists the regions that take the client's `major.minor`.
///
/// With none, every region is offered if the client's codec is built.
/// Otherwise the answer is `FAIL`.
pub fn build_region_list(
    state: &DispatchState,
    version: Option<&str>,
    base: &str,
) -> QueryRegionListHttpRsp {
    let Some(version) = version.and_then(ClientVersion::parse) else {
        return failure();
    };

    let major_minor = version.major_minor();
    let regions = &state.config.regions;
    let accepts = |region: &RegionConfig| region.accept_versions.contains(&major_minor);
    let offer_all =
        !regions.values().any(accepts) && Version::from_client_version(&version.text).is_some();

    let region_list: Vec<_> = regions
        .iter()
        .filter(|(_, region)| offer_all || accepts(region))
        .map(|(name, region)| RegionSimpleInfo {
            name: name.clone(),
            title: region.title.clone(),
            r#type: region.kind.clone(),
            dispatch_url: region
                .dispatch_url
                .clone()
                .unwrap_or_else(|| format!("{base}/query_cur_region/{name}")),
            ..RegionSimpleInfo::default()
        })
        .collect();
    if region_list.is_empty() {
        return failure();
    }

    QueryRegionListHttpRsp {
        retcode: Retcode::SUCC.0,
        region_list,
        client_secret_key: state.ec2b.as_bytes().to_vec(),
        client_custom_config_encrypted: xor_client_config(
            &state.config.client_custom_config,
            &state.ec2b,
        ),
        enable_login_pc: true,
        ..QueryRegionListHttpRsp::default()
    }
}

pub(crate) fn failure() -> QueryRegionListHttpRsp {
    QueryRegionListHttpRsp {
        retcode: Retcode::FAIL.0,
        ..QueryRegionListHttpRsp::default()
    }
}

/// Works out the origin the region list points the client at.
///
/// Takes `public_url`, then a trusted proxy's forwarded origin, then `Host`.
/// The listen address is the last resort.
pub fn base_url(config: &DispatchConfig, peer: IpAddr, headers: &HeaderMap) -> String {
    if let Some(public) = &config.public_url {
        return public.trim_end_matches('/').to_owned();
    }

    if config.http.trusts(peer)
        && let Some(proto) = last_value(headers, "x-forwarded-proto")
        && matches!(proto, "http" | "https")
        && let Some(host) = last_value(headers, "x-forwarded-host").filter(|host| is_host(host))
    {
        return format!("{proto}://{host}");
    }

    let host = headers.get("host").and_then(|value| value.to_str().ok());
    match host.filter(|host| is_host(host)) {
        Some(host) => format!("http://{host}"),
        None => format!("http://{}", config.http.listen),
    }
}

/// An appending proxy writes its value after the client's, so only the last one is the proxy's.
fn last_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let line = headers.get_all(name).iter().next_back()?.to_str().ok()?;
    line.rsplit(',').next().map(str::trim)
}

/// A name, IPv4 or bracketed IPv6, with an optional port.
///
/// Nothing that bends the URL.
fn is_host(host: &str) -> bool {
    !host.is_empty()
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._:[]".contains(&byte))
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use open_shen_crypto::Ec2b;
    use open_shen_proto::Message;

    use super::*;
    use crate::testing::{DEV, state};

    const EU: &str = "[dispatch.regions.eu]\ntitle = \"Europe\"\nkind = \"BETA_PUBLIC\"\n\
                      accept_versions = [\"7.1\", \"7.2\"]\n\
                      dispatch_url = \"https://eu.example.org/query_cur_region/eu\"\n";
    const OLD: &str = "[dispatch.regions.old]\ntitle = \"Old\"\naccept_versions = [\"7.1\"]\n";

    fn names(rsp: &QueryRegionListHttpRsp) -> Vec<&str> {
        rsp.region_list
            .iter()
            .map(|region| region.name.as_str())
            .collect()
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(*name, value.parse().unwrap());
        }
        headers
    }

    #[test]
    fn the_region_list_offers_only_regions_accepting_the_client_version() {
        let state = state("", &format!("{OLD}{EU}{DEV}"));
        let rsp = build_region_list(&state, Some("OSRELWin7.2.0"), "http://127.0.0.1:8081");
        assert_eq!(names(&rsp), ["dev", "eu"]);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(rsp.enable_login_pc);
        assert_eq!(rsp.client_secret_key, state.ec2b.as_bytes());
        let dev = &rsp.region_list[0];
        assert_eq!(
            (dev.title.as_str(), dev.r#type.as_str()),
            ("Open Shen", "DEV_PUBLIC")
        );
        assert_eq!(
            dev.dispatch_url,
            "http://127.0.0.1:8081/query_cur_region/dev"
        );
        let eu = &rsp.region_list[1];
        assert_eq!(
            eu.dispatch_url,
            "https://eu.example.org/query_cur_region/eu"
        );
        let old = build_region_list(&state, Some("OSRELWin7.1.5"), "http://x");
        assert_eq!(names(&old), ["eu", "old"]);
    }

    #[test]
    fn a_built_version_no_region_accepts_is_offered_every_region() {
        let only_old = build_region_list(&state("", OLD), Some("OSRELWin7.2.0"), "http://x");
        assert_eq!(names(&only_old), ["old"]);
        assert_eq!(only_old.retcode, Retcode::SUCC.0);

        let older = "[dispatch.regions.older]\ntitle = \"Older\"\naccept_versions = [\"6.6\"]\n";
        let both = state("", &format!("{OLD}{older}"));
        let rsp = build_region_list(&both, Some("OSRELWin7.2.0"), "http://x");
        assert_eq!(names(&rsp), ["old", "older"]);
    }

    #[test]
    fn a_7_3_client_is_offered_only_the_regions_accepting_7_3() {
        let next =
            "[dispatch.regions.next]\ntitle = \"Next\"\naccept_versions = [\"7.2\", \"7.3\"]\n";
        let state = state("", &format!("{OLD}{EU}{DEV}{next}"));
        let rsp = build_region_list(&state, Some("OSRELWin7.3.0"), "http://x");
        assert_eq!(names(&rsp), ["next"]);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    #[test]
    fn a_version_without_a_built_codec_no_region_accepts_is_retcode_fail_only() {
        let state = state("", &format!("{OLD}{EU}{DEV}"));
        for version in ["OSRELWin6.0.0", "OSRELWin7.4.0"] {
            let rsp = build_region_list(&state, Some(version), "http://x");
            let fail = QueryRegionListHttpRsp {
                retcode: Retcode::FAIL.0,
                ..QueryRegionListHttpRsp::default()
            };
            assert_eq!(rsp, fail, "{version}");
        }
    }

    #[test]
    fn the_dispatch_url_uses_public_url_then_forwarded_headers_then_host() {
        let forwarded = headers(&[
            ("host", "10.0.0.5:8081"),
            ("x-forwarded-proto", "https"),
            ("x-forwarded-host", "play.example.org"),
        ]);
        let (proxy, client) = ("10.0.0.2".parse().unwrap(), "203.0.113.9".parse().unwrap());

        let public = state("public_url = \"https://public.example.org/\"", DEV);
        assert_eq!(
            base_url(&public.config, proxy, &forwarded),
            "https://public.example.org"
        );

        let behind = state("", &format!("trusted_proxies = [\"10.0.0.0/8\"]\n{DEV}"));
        assert_eq!(
            base_url(&behind.config, proxy, &forwarded),
            "https://play.example.org"
        );
        assert_eq!(
            base_url(&behind.config, client, &forwarded),
            "http://10.0.0.5:8081"
        );

        let host_only = headers(&[("host", "10.0.0.5:8081")]);
        assert_eq!(
            base_url(&behind.config, proxy, &host_only),
            "http://10.0.0.5:8081"
        );

        let untrusted = state("", DEV);
        assert_eq!(
            base_url(&untrusted.config, proxy, &forwarded),
            "http://10.0.0.5:8081"
        );
    }

    #[test]
    fn the_value_a_trusted_proxy_appends_wins_over_the_client_value() {
        let proxy = "10.0.0.2".parse().unwrap();
        let behind = state("", &format!("trusted_proxies = [\"10.0.0.0/8\"]\n{DEV}"));
        let mut appended = headers(&[("host", "10.0.0.5:8081")]);
        appended.append("x-forwarded-proto", "http, https".parse().unwrap());
        appended.append("x-forwarded-host", "evil.example".parse().unwrap());
        appended.append("x-forwarded-host", "play.example.org".parse().unwrap());
        assert_eq!(
            base_url(&behind.config, proxy, &appended),
            "https://play.example.org"
        );
        let one_line = headers(&[
            ("x-forwarded-proto", "https"),
            ("x-forwarded-host", "evil.example, play.example.org:8443"),
        ]);
        assert_eq!(
            base_url(&behind.config, proxy, &one_line),
            "https://play.example.org:8443"
        );
    }

    #[test]
    fn host_values_that_would_bend_the_url_are_refused() {
        let proxy = "10.0.0.2".parse().unwrap();
        let behind = state("", &format!("trusted_proxies = [\"10.0.0.0/8\"]\n{DEV}"));
        for bad in [
            "evil.example/x",
            "a b",
            "user@evil.example",
            "evil.example?",
            "",
        ] {
            let forwarded = headers(&[
                ("host", "10.0.0.5:8081"),
                ("x-forwarded-proto", "https"),
                ("x-forwarded-host", bad),
            ]);
            let base = base_url(&behind.config, proxy, &forwarded);
            assert_eq!(base, "http://10.0.0.5:8081", "{bad}");

            let direct = headers(&[("host", bad)]);
            let base = base_url(&behind.config, proxy, &direct);
            assert_eq!(base, "http://127.0.0.1:0", "{bad}");
        }

        let scheme = headers(&[
            ("host", "10.0.0.5:8081"),
            ("x-forwarded-proto", "javascript"),
            ("x-forwarded-host", "play.example.org"),
        ]);
        let base = base_url(&behind.config, proxy, &scheme);
        assert_eq!(base, "http://10.0.0.5:8081");

        let v6 = headers(&[("host", "[2001:db8::1]:8081")]);
        let base = base_url(&behind.config, proxy, &v6);
        assert_eq!(base, "http://[2001:db8::1]:8081");
    }

    #[test]
    fn a_region_list_without_a_version_is_retcode_fail_only() {
        let state = state("", DEV);
        for version in [None, Some(""), Some("7.2"), Some("OSRELWin7.2")] {
            let rsp = build_region_list(&state, version, "http://x");
            let fail = QueryRegionListHttpRsp {
                retcode: Retcode::FAIL.0,
                ..QueryRegionListHttpRsp::default()
            };
            assert_eq!(rsp, fail, "{version:?}");
        }
    }

    #[test]
    fn region_list_golden_bytes_match_for_a_fixed_ec2b() {
        let config = "client_custom_config = '{\"sdkenv\":\"2\"}'";
        let mut state = state(config, DEV);
        state.ec2b = Ec2b::for_region("golden");
        let rsp = build_region_list(&state, Some("OSRELWin7.2.0"), "http://h");
        let url = "http://h/query_cur_region/dev";
        let mut region = vec![0x0A, 3];
        region.extend_from_slice(b"dev");
        region.extend_from_slice(&[0x12, 9]);
        region.extend_from_slice(b"Open Shen");
        region.extend_from_slice(&[0x1A, 10]);
        region.extend_from_slice(b"DEV_PUBLIC");
        region.extend_from_slice(&[0x22, url.len() as u8]);
        region.extend_from_slice(url.as_bytes());

        let mut expected = vec![0x12, region.len() as u8];
        expected.extend_from_slice(&region);
        // client_secret_key 5, 2076 bytes: length varint 0x9C 0x10.
        expected.extend_from_slice(&[0x2A, 0x9C, 0x10]);
        expected.extend_from_slice(Ec2b::for_region("golden").as_bytes());

        let mut custom = br#"{"sdkenv":"2"}"#.to_vec();
        Ec2b::for_region("golden").derive_pad().apply(&mut custom);
        expected.extend_from_slice(&[0x32, custom.len() as u8]);
        expected.extend_from_slice(&custom);
        expected.extend_from_slice(&[0x38, 0x01]);

        assert_eq!(rsp.encode_to_vec(), expected);
        let pinned = include_str!("../../tests/fixtures/region_list.b64").trim();
        assert_eq!(STANDARD.encode(&expected), pinned);
        assert_eq!(QueryRegionListHttpRsp::decode(&expected).unwrap(), rsp);
    }
}
