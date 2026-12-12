//! Server plugins at multi: the `mail.send` check, `social.friend_requested` and `match.matched`.

use open_shen_bootstrap::PluginsConfig;
use open_shen_common::proto::MailBody;
use open_shen_transport::{Broker, BrokerError};
use open_shen_types::Uid;

/// A no-op without the `plugins` feature, or when no plugin loaded.
#[derive(Clone, Default)]
pub(crate) struct Plugins {
    #[cfg(feature = "plugins")]
    host: Option<std::sync::Arc<open_shen_plugin_host::PluginHost>>,
}

#[cfg(feature = "plugins")]
mod hosted {
    use open_shen_common::proto::mail_body::Content;
    use open_shen_plugin_host::wit::events::{
        Check, Event, EventKind, FriendRequest, MailSend, MatchResult,
    };
    use open_shen_plugin_host::wit::types::ItemCount;
    use open_shen_plugin_host::{PluginHost, printable};
    use tracing::info;

    use super::{Broker, BrokerError, MailBody, Plugins, PluginsConfig, Uid};

    pub(super) const RAISED: &[EventKind] =
        &[EventKind::SocialFriendRequested, EventKind::MatchMatched];

    impl Plugins {
        pub(crate) async fn start(
            config: &PluginsConfig,
            broker: &Broker,
        ) -> Result<Self, BrokerError> {
            let host = PluginHost::start(config, broker, RAISED).await?;

            Ok(Self { host })
        }

        /// The reason a plugin refused the mail; `to` is empty for a global mail.
        pub(crate) async fn mail_refused(&self, mail: &MailBody, to: &[Uid]) -> Option<String> {
            let host = self.host.as_ref()?;
            let (sender, title) = match &mail.content {
                Some(Content::Text(text)) => (text.sender.clone(), text.title.clone()),
                Some(Content::Template(_)) | None => (String::new(), String::new()),
            };
            let items = mail
                .items
                .iter()
                .filter_map(|attachment| attachment.item.as_ref());
            let send = MailSend {
                sender,
                receivers: to.iter().map(|uid| uid.0).collect(),
                title,
                items: items
                    .map(|item| ItemCount { item: item.item, count: item.count })
                    .collect(),
            };

            let reason = host.ask(Check::MailSend(send)).await.err()?;
            let logged = printable(&reason);
            info!("a plugin refused a mail to {to:?}: {logged}");
            Some(reason)
        }

        pub(crate) fn friend_requested(&self, requester: Uid, target: Uid) {
            if let Some(host) = &self.host {
                let request = FriendRequest { requester: requester.0, target: target.0 };
                host.raise(EventKind::SocialFriendRequested, || {
                    Event::SocialFriendRequested(request)
                });
            }
        }

        pub(crate) fn matched(&self, match_id: u32, players: &[Uid]) {
            if let Some(host) = &self.host {
                let result = || MatchResult {
                    match_id,
                    players: players.iter().map(|uid| uid.0).collect(),
                };
                host.raise(EventKind::MatchMatched, || Event::MatchMatched(result()));
            }
        }
    }
}

#[cfg(not(feature = "plugins"))]
impl Plugins {
    pub(crate) async fn start(config: &PluginsConfig, _: &Broker) -> Result<Self, BrokerError> {
        if !config.enabled.is_empty() {
            tracing::warn!("[plugins] enabled lists plugins, but this build has no plugin support");
        }

        Ok(Self::default())
    }

    pub(crate) async fn mail_refused(&self, _: &MailBody, _: &[Uid]) -> Option<String> {
        None
    }

    pub(crate) fn friend_requested(&self, _: Uid, _: Uid) {}

    pub(crate) fn matched(&self, _: u32, _: &[Uid]) {}
}

#[cfg(all(test, feature = "plugins"))]
pub(crate) mod tests {
    use std::sync::Arc;

    use open_shen_common::proto::{ItemCount as Count, MailAttachment, MailText, mail_body};
    use open_shen_plugin_host::fixtures::{Fixtures, command};
    use open_shen_transport::{Identity, Region, Scope, ServerId, ServiceKind};

    use super::*;

    pub(crate) const HEARD: &str = "command.register";
    pub(crate) const MAIL: &str = "check.multi.mail.send";
    const FRIEND: &str = "event.multi.social.friend_requested";
    const MATCHED: &str = "event.multi.match.matched";

    /// The `service_rules` example as multi's one plugin, answering by `config`'s rules.
    pub(crate) fn plugins(test: &str, nodes: &[&str], config: &str) -> (Fixtures, Plugins) {
        let fixtures = Fixtures::new(test).add("rules", "service_rules", "multi", nodes, config);
        let scope = Scope::Region(Region::new("dev").unwrap());
        let multi = Identity::new(scope, ServiceKind::Multi, ServerId::new(1).unwrap());
        let host = fixtures.host(&multi.unwrap(), hosted::RAISED);

        (fixtures, Plugins { host: Some(Arc::new(host)) })
    }

    fn heard(plugins: &Plugins) -> String {
        command(plugins.host.as_ref().unwrap(), "rules", "heard")
    }

    fn mail(sender: &str, title: &str) -> MailBody {
        let text = MailText {
            title: title.into(),
            sender: sender.into(),
            ..MailText::default()
        };
        let primogems = MailAttachment {
            item: Some(Count { item: 201, count: 160, ..Count::default() }),
            ..MailAttachment::default()
        };
        MailBody {
            content: Some(mail_body::Content::Text(text)),
            items: vec![primogems],
            ..MailBody::default()
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_mail_with_a_denied_word_is_refused() {
        let (_fixtures, plugins) = plugins("multi-mail", &[HEARD, MAIL], "deny mail free");

        let free = plugins
            .mail_refused(&mail("Paimon", "free primogems"), &[Uid(7)])
            .await;
        let news = plugins
            .mail_refused(&mail("Paimon", "patch notes"), &[Uid(7)])
            .await;

        assert_eq!(free.as_deref(), Some("this mail may not be sent"));
        assert_eq!(news, None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_mail_is_asked_with_its_sender() {
        let (_fixtures, plugins) = plugins("multi-sender", &[HEARD, MAIL], "deny mail Dainsleif");

        let refused = plugins.mail_refused(&mail("Dainsleif", "hello"), &[]).await;

        assert!(refused.is_some());
    }

    #[test]
    fn a_friend_request_and_a_match_are_heard() {
        let (_fixtures, plugins) = plugins("multi-events", &[HEARD, FRIEND, MATCHED], "");

        plugins.friend_requested(Uid(7), Uid(8));
        plugins.matched(3, &[Uid(7), Uid(8), Uid(0)]);

        assert_eq!(heard(&plugins), "7 asked 8\nmatch 3: 7 8 0");
    }
}
