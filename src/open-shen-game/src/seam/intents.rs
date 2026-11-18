//! Intent executors: one per intent a logic crate pushes across the seam.

use open_shen_ecs::prelude::{PlayerIndex, Registrar, World};
use open_shen_player_core::basic::audit::{AuditKind, AuditState, ContentAudits};
use open_shen_player_core::basic::profile::Profile;
use open_shen_player_core::intent::SubmitAudit;
use open_shen_types::AccountId;
use tracing::debug;

use super::audit::{self, AuditCallout, AuditRequest, Queue};
use crate::runtime::defer;

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(submit_audit);
}

/// Off the world task; the verdict comes back later as the `AuditResult` offline op.
fn submit_audit(world: &mut World, intent: SubmitAudit) {
    let callout = world
        .get_resource::<AuditCallout>()
        .cloned()
        .unwrap_or_default();
    let uid = intent.uid;
    let Some(mut request) = audit_request(world, intent, &callout) else {
        debug!("audit for {uid}, who left this world, dropped");
        return;
    };
    defer(world, move |cx| {
        let env = cx.env();
        let Some(online) = env.login.locator.get(uid) else {
            debug!("audit for {uid}, who went offline, dropped");
            return;
        };
        request.account = online.account;
        request.region = env.broker.scope().as_str().to_owned();
        let (http, stop) = (env.http.clone(), env.shutdown.clone());
        tokio::spawn(async move {
            tokio::select! {
                () = stop.cancelled() => {}
                () = audit::submit(&http, &callout, &request) => {}
            }
        });
    });
}

/// Everything the request needs from the world; the account and region come from the process.
fn audit_request(
    world: &World,
    intent: SubmitAudit,
    callout: &AuditCallout,
) -> Option<AuditRequest> {
    let player = world.resource::<PlayerIndex>().get(intent.uid)?;
    let profile = world.get::<Profile>(player).cloned().unwrap_or_default();
    let other = match intent.kind {
        AuditKind::Nickname => AuditKind::Signature,
        AuditKind::Signature => AuditKind::Nickname,
    };
    // Official `getAuditSignature`: only a text still waiting, never a rejected one.
    let other_pending = world
        .get::<ContentAudits>(player)
        .map(|audits| audits.get(other))
        .filter(|audit| audit.state == AuditState::Waiting)
        .map(|audit| audit.content.clone())
        .unwrap_or_default();
    Some(AuditRequest {
        queue: Queue::of(intent.kind),
        uid: intent.uid,
        account: AccountId::default(),
        region: String::new(),
        language: callout.language.clone(),
        content: intent.content,
        auto_pass_at: Some(intent.auto_pass_at),
        nickname: profile.nickname,
        signature: profile.signature,
        other_pending,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_ecs::prelude::*;
    use open_shen_player_core::basic::audit::ContentAudit;
    use open_shen_types::{Uid, UnixMillis};

    use super::*;

    const UID: Uid = Uid(10001);

    fn world_with_player(other_state: AuditState) -> World {
        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        let player = spawn_player(&mut world, UID).unwrap();
        let profile = Profile {
            nickname: "Traveler".to_owned(),
            signature: "hi".to_owned(),
            ..Profile::default()
        };
        let audits = ContentAudits {
            signature: ContentAudit {
                content: "hello".to_owned(),
                state: other_state,
                ..ContentAudit::default()
            },
            ..ContentAudits::default()
        };
        world.entity_mut(player).insert((profile, audits));
        world
    }

    fn callout() -> AuditCallout {
        AuditCallout {
            url: Some("http://audit".into()),
            timeout: Duration::from_secs(5),
            language: "en".into(),
        }
    }

    fn intent(uid: Uid) -> SubmitAudit {
        SubmitAudit {
            uid,
            kind: AuditKind::Nickname,
            content: "Lumine".to_owned(),
            auto_pass_at: UnixMillis(1_795_003_200_000),
        }
    }

    #[test]
    fn an_audit_request_carries_the_profile_and_the_other_pending_text() {
        let world = world_with_player(AuditState::Waiting);
        let request = audit_request(&world, intent(UID), &callout()).unwrap();
        let expected = AuditRequest {
            queue: Queue::Nickname,
            uid: UID,
            account: AccountId(0),
            region: String::new(),
            language: Arc::from("en"),
            content: "Lumine".to_owned(),
            auto_pass_at: Some(UnixMillis(1_795_003_200_000)),
            nickname: "Traveler".to_owned(),
            signature: "hi".to_owned(),
            other_pending: "hello".to_owned(),
        };
        assert_eq!(request, expected);
    }

    #[test]
    fn a_rejected_other_text_is_not_sent_as_pending() {
        let world = world_with_player(AuditState::Failed);
        let request = audit_request(&world, intent(UID), &callout()).unwrap();
        assert_eq!(request.other_pending, "");
    }

    #[test]
    fn an_audit_for_a_player_outside_this_world_is_dropped() {
        let world = world_with_player(AuditState::Waiting);
        assert_eq!(audit_request(&world, intent(Uid(20)), &callout()), None);
    }
}
