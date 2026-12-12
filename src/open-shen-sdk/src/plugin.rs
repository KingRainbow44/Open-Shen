//! Server plugins at sdk: the `account.login` and `account.register` checks, `account.registered`.

use std::net::IpAddr;
use std::sync::Arc;

use axum::http::HeaderMap;
use open_shen_data::AccountRow;
use open_shen_i18n::Locale;
use open_shen_plugin_host::PluginHost;
use open_shen_plugin_host::wit::events::{Account, Check, Event, EventKind, Registration};
use tracing::info;

pub(crate) const RAISED: &[EventKind] = &[EventKind::AccountRegistered];
/// The game client's language, as `en` or `zh-cn`.
pub(crate) const CLIENT_LANGUAGE: &str = "x-rpc-language";
/// The register page's browser languages, first choice first.
pub(crate) const PAGE_LANGUAGE: &str = "accept-language";
/// A plugin's reason is cut to this, as the game cuts one.
const REASON_CHARS: usize = 1000;

/// None when no plugin loaded for sdk.
pub(crate) type Plugins = Option<Arc<PluginHost>>;

/// The refusal to show, in the client's language, when a plugin denies the login.
pub(crate) async fn login_refused(
    plugins: &Plugins,
    account: &AccountRow,
    client: IpAddr,
    headers: &HeaderMap,
) -> Option<String> {
    let check = Check::AccountLogin(account_of(account, client));
    let reason = plugins.as_ref()?.ask(check).await.err()?;
    info!(
        account = account.id.0,
        "a plugin refused the login: {reason}"
    );

    Some(refused(locale(headers, CLIENT_LANGUAGE), &reason))
}

/// The refusal to show on the register page when a plugin denies the name.
pub(crate) async fn register_refused(
    plugins: &Plugins,
    name: &str,
    client: IpAddr,
    headers: &HeaderMap,
) -> Option<String> {
    let registration = Registration { name: name.to_owned(), address: client.to_string() };
    let check = Check::AccountRegister(registration);
    let reason = plugins.as_ref()?.ask(check).await.err()?;
    info!("a plugin refused registering {name}: {reason}");

    Some(refused(locale(headers, PAGE_LANGUAGE), &reason))
}

pub(crate) fn registered(plugins: &Plugins, account: &AccountRow, client: IpAddr) {
    if let Some(plugins) = plugins {
        let registered = || Event::AccountRegistered(account_of(account, client));
        plugins.raise(EventKind::AccountRegistered, registered);
    }
}

/// Never the password or a token.
fn account_of(account: &AccountRow, client: IpAddr) -> Account {
    Account {
        account_id: account.id.to_string(),
        name: account.username.clone(),
        address: client.to_string(),
    }
}

fn refused(locale: Locale, reason: &str) -> String {
    let reason: String = reason.chars().take(REASON_CHARS).collect();

    locale.format("plugin-refused", &[("reason", reason.into())])
}

/// `ja-JP`, `ja_jp` or a bare `ja`, the first of a list; en-US for anything else.
fn locale(headers: &HeaderMap, header: &str) -> Locale {
    let value = headers.get(header).and_then(|value| value.to_str().ok());
    let tag = value
        .and_then(|list| list.split([',', ';']).next())
        .unwrap_or_default()
        .trim();
    let language = tag.split(['-', '_']).next().unwrap_or_default();
    let speaks = |locale: &Locale| {
        let ours = locale.tag().split('-').next().unwrap_or_default();
        ours.eq_ignore_ascii_case(language)
    };

    Locale::from_tag(tag)
        .or_else(|| Locale::ALL.into_iter().find(speaks))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;
    use open_shen_plugin_host::fixtures::{Fixtures, command};
    use open_shen_transport::{Identity, Scope, ServerId, ServiceKind};
    use open_shen_types::{AccountId, PermissionSet, UnixMillis};

    use super::*;

    const HEARD: &str = "command.register";
    const LOGIN: &str = "check.sdk.account.login";
    const REGISTER: &str = "check.sdk.account.register";
    const REGISTERED: &str = "event.sdk.account.registered";
    const CLIENT: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(10, 1, 2, 3));

    fn plugins(test: &str, nodes: &[&str], config: &str) -> (Fixtures, Plugins) {
        let fixtures = Fixtures::new(test).add("rules", "service_rules", "sdk", nodes, config);
        let sdk = Identity::new(Scope::Global, ServiceKind::Sdk, ServerId::new(1).unwrap());
        let host = fixtures.host(&sdk.unwrap(), RAISED);

        (fixtures, Some(Arc::new(host)))
    }

    fn row(name: &str) -> AccountRow {
        AccountRow {
            id: AccountId(7),
            username: name.to_owned(),
            email: None,
            password_hash: String::new(),
            permissions: PermissionSet::empty(),
            banned_until: None,
            ban_reason: None,
            deleted_at: None,
            purge_after: None,
            created_at: UnixMillis(0),
            updated_at: UnixMillis(0),
            password_changed_at: UnixMillis(0),
            country: String::new(),
            email_verified_at: None,
            username_chosen: true,
        }
    }

    fn language(header: &'static str, value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header, HeaderValue::from_str(value).unwrap());
        headers
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_denied_login_is_refused_in_the_clients_language() {
        let (_fixtures, plugins) = plugins("sdk-login", &[HEARD, LOGIN], "deny login bob");
        let japanese = language(CLIENT_LANGUAGE, "ja");

        let bob = login_refused(&plugins, &row("bob"), CLIENT, &japanese).await;
        let alice = login_refused(&plugins, &row("alice"), CLIENT, &japanese).await;

        let expected = Locale::JaJp.format(
            "plugin-refused",
            &[("reason", "this account may not log in".into())],
        );
        assert_eq!(bob, Some(expected));
        assert_eq!(alice, None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_login_is_asked_with_the_client_address() {
        let (_fixtures, plugins) = plugins("sdk-address", &[HEARD, LOGIN], "deny login 10.1.2.3");

        let refused = login_refused(&plugins, &row("alice"), CLIENT, &HeaderMap::new()).await;

        assert!(refused.unwrap().starts_with("A server plugin refused this"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_denied_name_is_refused_in_the_browsers_first_language() {
        let (_fixtures, plugins) = plugins("sdk-register", &[HEARD, REGISTER], "deny register bob");
        let german = language(PAGE_LANGUAGE, "de-DE,de;q=0.9,en;q=0.8");

        let bob = register_refused(&plugins, "bob", CLIENT, &german).await;
        let alice = register_refused(&plugins, "alice", CLIENT, &german).await;

        let expected = Locale::DeDe.format(
            "plugin-refused",
            &[("reason", "this name may not register".into())],
        );
        assert_eq!(bob, Some(expected));
        assert_eq!(alice, None);
    }

    #[test]
    fn a_registration_is_heard_with_its_name_and_address() {
        let (_fixtures, plugins) = plugins("sdk-registered", &[HEARD, REGISTERED], "");

        registered(&plugins, &row("bob"), CLIENT);

        let host = plugins.as_ref().unwrap();
        assert_eq!(
            command(host, "rules", "heard"),
            "registered bob from 10.1.2.3"
        );
    }

    #[test]
    fn a_language_outside_the_fifteen_falls_back_to_en_us() {
        let cases = [
            ("zh-cn", Locale::ZhCn),
            ("pt-BR", Locale::PtPt),
            ("ja_jp", Locale::JaJp),
            ("xx", Locale::EnUs),
            ("", Locale::EnUs),
        ];

        for (value, expected) in cases {
            assert_eq!(
                locale(&language(CLIENT_LANGUAGE, value), CLIENT_LANGUAGE),
                expected
            );
        }
        assert_eq!(locale(&HeaderMap::new(), CLIENT_LANGUAGE), Locale::EnUs);
    }
}
