//! Multi's pushes: `push.mail`, `push.social`, `match.result` here, `mail.global`, the calendar.

use open_shen_ecs::prelude::{PlayerIndex, World};
use open_shen_feature_mail::cache::{CachedMail, MailboxCache};
use open_shen_feature_mail::reply;
use open_shen_transport::catalogue::game;
use open_shen_transport::proto::{ActivityChangedNotify, NewMailNotify, SocialPushNotify};
use open_shen_transport::{BrokerError, Delivery};
use open_shen_types::Uid;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::debug;

use super::mail::mailbox::cached_mail;
use super::matching::forward_results;
use crate::runtime::{RuntimeEnv, WorldHandle};

/// Subscribes before returning, so a push sent once node lists this game is not missed.
pub(crate) async fn start(
    env: RuntimeEnv,
    stop: CancellationToken,
) -> Result<JoinHandle<()>, BrokerError> {
    let broker = &env.broker;
    let mails = broker.topic_to(&game::PUSH_MAIL, broker.identity().id);
    let mut mails = broker.subscribe(&mails, Delivery::Fanout).await?;
    let globals = broker.topic(&game::MAIL_GLOBAL);
    let mut globals = broker.subscribe(&globals, Delivery::Fanout).await?;
    let socials = broker.topic_to(&game::PUSH_SOCIAL, broker.identity().id);
    let mut socials = broker.subscribe(&socials, Delivery::Fanout).await?;
    let calendar = broker.topic(&game::ACTIVITY_CHANGED);
    let mut calendar = broker.subscribe(&calendar, Delivery::Fanout).await?;
    let matches = broker.topic_to(&game::MATCH_RESULT, broker.identity().id);
    let mut matches = broker.subscribe(&matches, Delivery::Fanout).await?;

    let (match_results, queued) = mpsc::unbounded_channel();
    env.login.spawn(forward_results(env.clone(), queued));
    // The game's copy, so the first world here has a calendar before its first login burst.
    on_calendar_changed(&env, ActivityChangedNotify::default());

    Ok(tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                () = stop.cancelled() => break,
                Some(push) = mails.next() => on_new_mail(&env, push.message),
                Some(_) = globals.next() => on_global_mail(&env),
                Some(push) = socials.next() => on_social_push(&env, push.message),
                Some(push) = calendar.next() => on_calendar_changed(&env, push.message),
                Some(push) = matches.next() => {
                    if match_results.send(push.message).is_err() {
                        debug!("match result dropped: its forwarder stopped");
                    }
                }
            }
        }
    }))
}

fn on_new_mail(env: &RuntimeEnv, notify: NewMailNotify) {
    let uid = Uid(notify.uid);
    let Some(world) = env.login.locator.world_of(uid) else {
        return debug!("new mail for {uid}, who is not here, skipped");
    };

    let mails: Vec<CachedMail> = notify
        .mails
        .into_iter()
        .map(|bin| cached_mail(&env.data, bin))
        .collect();
    let dropped = notify.dropped_ids;
    env.login.spawn(async move {
        let ran = world
            .run(move |cx| deliver_mail(cx.world, uid, mails, dropped))
            .await;
        if let Err(error) = ran {
            debug!("new mail for {uid} skipped: {error}");
        }
    });
}

/// Multi applies a global send or revoke on the next list, so each world refetches its mailboxes.
fn on_global_mail(env: &RuntimeEnv) {
    let worlds = worlds_here(env);
    env.login.spawn(async move {
        for world in worlds {
            let ran = world.run(|cx| reply::on_global_mail(cx.world)).await;
            if let Err(error) = ran {
                debug!("global mail skipped a world: {error}");
            }
        }
    });
}

/// Each world of a player here, once.
fn worlds_here(env: &RuntimeEnv) -> Vec<WorldHandle> {
    let mut worlds: Vec<WorldHandle> = Vec::new();
    for (_, entry) in env.login.locator.entries() {
        if !worlds.iter().any(|seen| seen.id() == entry.world.id()) {
            worlds.push(entry.world);
        }
    }

    worlds
}

/// One fetch for the game, then each world of a player here, and a spawn fetches its own.
#[cfg(any(
    feature = "feature-activity",
    feature = "feature-gacha",
    feature = "feature-shop"
))]
fn on_calendar_changed(env: &RuntimeEnv, notify: ActivityChangedNotify) {
    use open_shen_transport::Context;

    use super::calendar;

    let revision = notify.revision;
    let env_here = env.clone();
    env.login.spawn(async move {
        let stop = env_here.login.stopping().cancelled();
        let context = Context::new_trace();
        let fetched = calendar::fetch_retrying(&env_here.broker, &context, revision, stop).await;
        let Some(fetched) = fetched else {
            return debug!("calendar revision {revision} not fetched before shutdown");
        };
        env_here.calendar.offer(&fetched);

        for world in worlds_here(&env_here) {
            let fetched = fetched.clone();
            let ran = world
                .run(move |cx| calendar::apply(cx.world, fetched))
                .await;
            if let Err(error) = ran {
                debug!("calendar revision {revision} skipped a world: {error}");
            }
        }
    });
}

/// No calendar kind's owner is built in, so nothing reads the calendar.
#[cfg(not(any(
    feature = "feature-activity",
    feature = "feature-gacha",
    feature = "feature-shop"
)))]
fn on_calendar_changed(_: &RuntimeEnv, notify: ActivityChangedNotify) {
    debug!("calendar revision {} dropped", notify.revision);
}

#[cfg(feature = "feature-social")]
fn on_social_push(env: &RuntimeEnv, notify: SocialPushNotify) {
    let uid = Uid(notify.uid);
    let Some(push) = notify.push.and_then(super::social::social_push) else {
        return debug!("empty social push for {uid} dropped");
    };

    let Some(world) = env.login.locator.world_of(uid) else {
        return debug!("social push for {uid}, who is not here, skipped");
    };

    env.login.spawn(async move {
        let ran = world
            .run(move |cx| deliver_social(cx.world, uid, push))
            .await;
        if let Err(error) = ran {
            debug!("social push for {uid} skipped: {error}");
        }
    });
}

/// Without a cache the player's spawn fetch is still to come, and will read the change itself.
#[cfg(feature = "feature-social")]
fn deliver_social(world: &mut World, uid: Uid, push: open_shen_feature_social::call::SocialPush) {
    use open_shen_feature_social::friends::cache::SocialCache;

    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return debug!("social push for {uid}, who left, skipped");
    };

    if world.get::<SocialCache>(player).is_none() {
        return;
    }

    open_shen_feature_social::call::on_social_push(world, player, push);
}

/// Without the social feature nothing receives a push, so each is dropped here.
#[cfg(not(feature = "feature-social"))]
fn on_social_push(_: &RuntimeEnv, notify: SocialPushNotify) {
    use open_shen_transport::proto::social_push_notify;

    let arm = match notify.push {
        Some(social_push_notify::Push::Asked(_)) => "asked",
        Some(social_push_notify::Push::Added(_)) => "added",
        Some(social_push_notify::Push::Removed(_)) => "removed",
        Some(social_push_notify::Push::Chat(_)) => "chat",
        None => "empty",
    };
    debug!("social push `{arm}` for uid {} dropped", notify.uid);
}

/// Without a cache the player's spawn fetch is still to come, or the mail plugin is not loaded.
fn deliver_mail(world: &mut World, uid: Uid, mails: Vec<CachedMail>, dropped: Vec<u32>) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return debug!("new mail for {uid}, who left, skipped");
    };

    if world.get::<MailboxCache>(player).is_none() {
        return;
    }

    reply::on_new_mail(world, player, mails, dropped);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_common::proto::{MailAttachmentState, MailBin, MailBody, MailText, mail_body};
    use open_shen_ecs::prelude::{PlayerIndex, Plugin, Registrar, Registry};
    use open_shen_feature_mail::cache::MailboxCache;
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_transport::proto::{FriendAsked, social_push_notify};

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::runtime::WorldCx;
    use crate::runtime::testing::{Harness, Multi, until, within};
    use crate::save::offline::tests::{UID, grant_table};

    const OTHER: u32 = UID + 2;

    const MAIL_GLUE: Plugin = Plugin {
        name: "test-mail-glue",
        api: 1,
        build: crate::multi::mail::register,
    };

    fn mail_registry() -> Registry {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(MAIL_GLUE);

        registrar.finish().unwrap()
    }

    /// A player here with an empty mailbox cache, multi up and the pushes subscribed.
    async fn logged_in() -> (Harness, Multi, JoinHandle<()>) {
        let login_save = LoginSaveConfig::default();
        let mut harness =
            Harness::with_offline_ops(mail_registry(), login_save, grant_table()).await;
        let multi = harness.multi().await;
        harness.log_in_new(7, UID).await;
        until(|| harness.dbgate.lists() == 2).await;
        harness
            .world(UID)
            .run(|cx| insert_cache(cx, UID))
            .await
            .unwrap();
        let pushes = start(harness.env.clone(), CancellationToken::new());

        (harness, multi, pushes.await.unwrap())
    }

    fn insert_cache(cx: &mut WorldCx<'_>, uid: u32) {
        let player = cx.world.resource::<PlayerIndex>().get(Uid(uid)).unwrap();
        cx.world.entity_mut(player).insert(MailboxCache::default());
    }

    fn remove_cache(cx: &mut WorldCx<'_>) {
        let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
        cx.world.entity_mut(player).remove::<MailboxCache>();
    }

    fn changed_mail_ids(packets: &[Packet]) -> Vec<u32> {
        let mut ids = Vec::new();
        for packet in packets {
            if let Packet::MailChangeNotify(notify) = packet {
                ids.extend(notify.mail_list.iter().map(|mail| mail.mail_id));
            }
        }

        ids
    }

    fn mail(id: u32) -> MailBin {
        let text = MailText { title: "Welcome".to_owned(), ..MailText::default() };
        let body = MailBody {
            content: Some(mail_body::Content::Text(text)),
            ..MailBody::default()
        };

        MailBin {
            id,
            body: Some(body),
            attachment: MailAttachmentState::NONE,
            ..MailBin::default()
        }
    }

    fn new_mail(uid: u32, id: u32) -> NewMailNotify {
        NewMailNotify {
            uid,
            mails: vec![mail(id)],
            ..NewMailNotify::default()
        }
    }

    async fn cached(harness: &Harness, id: u32) -> bool {
        harness
            .world(UID)
            .run(move |cx| {
                let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
                let cache = cx.world.get::<MailboxCache>(player);
                cache.is_some_and(|cache| cache.get(id).is_some())
            })
            .await
            .unwrap()
    }

    async fn lands(harness: &Harness, id: u32) {
        within(async {
            while !cached(harness, id).await {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_mail_push_reaches_the_mailbox_and_the_badge_of_a_player_here() {
        let (mut harness, multi, _pushes) = logged_in().await;

        multi.push_mail(new_mail(UID, 4)).await;

        lands(&harness, 4).await;
        let (kinds, _, _) = harness
            .gate
            .kinds_until(7, MessageKind::ClientNewMailNotify)
            .await;
        assert!(kinds.contains(&MessageKind::MailChangeNotify), "{kinds:?}");
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_mail_push_for_a_player_not_here_is_skipped() {
        let (harness, multi, _pushes) = logged_in().await;

        multi.push_mail(new_mail(UID + 1, 5)).await;
        multi.push_mail(new_mail(UID, 6)).await;

        lands(&harness, 6).await;
        assert!(!cached(&harness, 5).await);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_mail_push_skips_a_player_without_a_mailbox_cache() {
        let (mut harness, multi, _pushes) = logged_in().await;
        harness.world(UID).run(remove_cache).await.unwrap();

        multi.push_mail(new_mail(UID, 10)).await;
        // Paused time only jumps once every task is idle, so the push has run by now.
        tokio::time::sleep(Duration::from_millis(10)).await;
        harness
            .world(UID)
            .run(|cx| insert_cache(cx, UID))
            .await
            .unwrap();
        multi.push_mail(new_mail(UID, 11)).await;

        lands(&harness, 11).await;
        let last = MessageKind::ClientNewMailNotify;
        let packets = harness.gate.packets_until(7, last).await;
        assert_eq!(changed_mail_ids(&packets), [11]);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_social_push_leaves_the_mail_pushes_running() {
        let (harness, multi, _pushes) = logged_in().await;
        let asked = SocialPushNotify {
            uid: UID,
            push: Some(social_push_notify::Push::Asked(FriendAsked::default())),
            ..SocialPushNotify::default()
        };

        multi.push_social(asked).await;
        multi.push_mail(new_mail(UID, 8)).await;
        lands(&harness, 8).await;
        multi.push_mail(new_mail(UID, 9)).await;

        lands(&harness, 9).await;
        harness.shutdown().await;
    }

    #[cfg(feature = "feature-social")]
    #[tokio::test(start_paused = true)]
    async fn a_social_push_reaches_the_social_cache_of_a_player_here() {
        use open_shen_feature_social::friends::cache::{SocialCache, is_friend};
        use open_shen_transport::proto::FriendAdded;

        let (harness, multi, _pushes) = logged_in().await;
        let befriended = |cx: &mut WorldCx<'_>| {
            let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
            is_friend(cx.world, player, Uid(OTHER))
        };

        harness
            .world(UID)
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
                cx.world.entity_mut(player).insert(SocialCache::default());
            })
            .await
            .unwrap();
        let added = FriendAdded { uid: OTHER, ..FriendAdded::default() };
        let push = SocialPushNotify {
            uid: UID,
            push: Some(social_push_notify::Push::Added(added)),
            ..SocialPushNotify::default()
        };

        multi.push_social(push).await;

        within(async {
            while !harness.world(UID).run(befriended).await.unwrap() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_global_mail_push_refetches_the_mailbox_of_every_player_here() {
        let (harness, mut multi, _pushes) = logged_in().await;

        multi.announce_global_mail(1_795_003_200).await;

        let list = multi.next_list().await;
        assert_eq!((list.message.uid, list.message.created_ms), (UID, 42));
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_global_mail_push_refetches_each_mailbox_once_across_two_worlds() {
        let (mut harness, mut multi, _pushes) = logged_in().await;
        harness.log_in_new(8, OTHER).await;
        until(|| harness.dbgate.lists() == 4).await;
        harness
            .world(OTHER)
            .run(|cx| insert_cache(cx, OTHER))
            .await
            .unwrap();
        assert_ne!(harness.world(UID).id(), harness.world(OTHER).id());

        multi.announce_global_mail(1_795_003_200).await;

        let mut uids =
            [multi.next_list().await, multi.next_list().await].map(|list| list.message.uid);
        uids.sort_unstable();
        assert_eq!(uids, [UID, OTHER]);
        multi.no_list().await;
        harness.shutdown().await;
    }
}
