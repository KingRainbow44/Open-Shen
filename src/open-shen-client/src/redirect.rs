//! Which URLs and hosts the hooks move onto the configured origin.

use crate::config::{Domain, Scheme};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rewrite {
    Keep,
    Replace(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecureFlag {
    Keep,
    Strip,
}

pub const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;

pub const BLOCKED_DISPATCH_HOSTS: [&str; 2] = [
    "dispatchosglobal.yuanshen.com",
    "dispatchcnglobal.yuanshen.com",
];

/// `query_cur_region` is left alone: its host already comes from our own region list.
pub fn rewrite_url(origin: &str, url: &str) -> Rewrite {
    let Some(after_scheme) = strip_http_scheme(url) else {
        return Rewrite::Keep;
    };

    let rest = &after_scheme[after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len())..];
    let path = &rest[..rest.find(['?', '#']).unwrap_or(rest.len())];
    if path.contains("/query_cur_region") || is_on_origin(origin, url) {
        return Rewrite::Keep;
    }

    Rewrite::Replace(format!("{origin}{rest}"))
}

pub fn host_is_redirected(host: &str, domains: &[Domain]) -> bool {
    let host = host.to_ascii_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    domains.iter().any(|domain| {
        let domain = domain.as_str();
        host.strip_suffix(domain)
            .is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('.'))
    })
}

pub fn is_blocked_dispatch_host(host: &str) -> bool {
    BLOCKED_DISPATCH_HOSTS
        .iter()
        .any(|blocked| blocked.eq_ignore_ascii_case(host))
}

/// An https origin keeps TLS.
///
/// Only an http origin needs the client's secure flag cleared.
pub fn secure_flag(origin: Scheme) -> SecureFlag {
    match origin {
        Scheme::Http => SecureFlag::Strip,
        Scheme::Https => SecureFlag::Keep,
    }
}

fn strip_http_scheme(url: &str) -> Option<&str> {
    ["http://", "https://"].into_iter().find_map(|scheme| {
        let head = url.get(..scheme.len())?;
        head.eq_ignore_ascii_case(scheme)
            .then(|| &url[scheme.len()..])
    })
}

/// `http://host:8080` does not count as on `http://host:80`.
fn is_on_origin(origin: &str, url: &str) -> bool {
    url.strip_prefix(origin)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: &str = "http://127.0.0.1:8080";

    fn domains() -> Vec<Domain> {
        ["hoyoverse.com", "mihoyo.com"]
            .into_iter()
            .map(|name| Domain::try_from(name.to_string()).unwrap())
            .collect()
    }

    fn replaced(url: &str) -> Rewrite {
        Rewrite::Replace(url.to_string())
    }

    #[test]
    fn http_urls_keep_path_and_query_on_the_origin() {
        assert_eq!(
            rewrite_url(
                ORIGIN,
                "https://sdk-os-static.hoyoverse.com/combo/box?a=1&b=2#top"
            ),
            replaced("http://127.0.0.1:8080/combo/box?a=1&b=2#top")
        );
        assert_eq!(
            rewrite_url(ORIGIN, "HTTP://user@hk4e-sdk.mihoyo.com:443/login"),
            replaced("http://127.0.0.1:8080/login")
        );
    }

    #[test]
    fn query_cur_region_urls_are_left_alone() {
        let url = "http://10.0.0.5:21000/query_cur_region?version=OSRELWin7.2.0";
        assert_eq!(rewrite_url(ORIGIN, url), Rewrite::Keep);
        let region = "https://osasiadispatch.yuanshen.com/query_cur_region_os?x=1";
        assert_eq!(rewrite_url(ORIGIN, region), Rewrite::Keep);
    }

    #[test]
    fn non_http_urls_are_left_alone() {
        for url in [
            "file:///C:/game/index.html",
            "about:blank",
            "ftp://x.mihoyo.com/a",
            "",
        ] {
            assert_eq!(rewrite_url(ORIGIN, url), Rewrite::Keep, "{url}");
        }
    }

    #[test]
    fn urls_already_on_the_origin_are_left_alone() {
        assert_eq!(
            rewrite_url(ORIGIN, "http://127.0.0.1:8080/hk4e/announcement"),
            Rewrite::Keep
        );
        assert_eq!(rewrite_url(ORIGIN, ORIGIN), Rewrite::Keep);
        assert_eq!(
            rewrite_url(ORIGIN, "http://127.0.0.1:80801/x"),
            replaced("http://127.0.0.1:8080/x")
        );
    }

    #[test]
    fn a_url_without_a_path_becomes_the_bare_origin() {
        assert_eq!(
            rewrite_url(ORIGIN, "https://hoyoverse.com"),
            replaced(ORIGIN)
        );
    }

    #[test]
    fn a_url_without_a_path_keeps_its_query_on_the_origin() {
        assert_eq!(
            rewrite_url(ORIGIN, "https://hoyoverse.com?lang=en"),
            replaced("http://127.0.0.1:8080?lang=en")
        );
    }

    #[test]
    fn subdomains_of_a_redirected_domain_are_redirected() {
        assert!(host_is_redirected("hoyoverse.com", &domains()));
        assert!(host_is_redirected(
            "sdk-os-static.hoyoverse.com",
            &domains()
        ));
        assert!(host_is_redirected("a.b.mihoyo.com", &domains()));
        assert!(!host_is_redirected("example.org", &domains()));
    }

    #[test]
    fn a_lookalike_domain_is_not_redirected() {
        assert!(!host_is_redirected("evilhoyoverse.com", &domains()));
        assert!(!host_is_redirected("hoyoverse.com.evil.org", &domains()));
        assert!(!host_is_redirected("com", &domains()));
    }

    #[test]
    fn host_matching_ignores_case_and_one_trailing_dot() {
        assert!(host_is_redirected("SDK.HoYoverse.com.", &domains()));
        assert!(!host_is_redirected("sdk.hoyoverse.com..", &domains()));
    }

    #[test]
    fn only_the_two_global_dispatch_hosts_are_blocked() {
        assert!(is_blocked_dispatch_host("dispatchosglobal.yuanshen.com"));
        assert!(is_blocked_dispatch_host("DispatchCNGlobal.Yuanshen.com"));
        assert!(!is_blocked_dispatch_host("osasiadispatch.yuanshen.com"));
        assert!(!is_blocked_dispatch_host("x.dispatchosglobal.yuanshen.com"));
    }

    #[test]
    fn the_secure_flag_is_stripped_only_for_an_http_origin() {
        assert_eq!(secure_flag(Scheme::Http), SecureFlag::Strip);
        assert_eq!(secure_flag(Scheme::Https), SecureFlag::Keep);
    }
}
