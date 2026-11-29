//! The moderation callout: audited nicknames and signatures as JSON `POST`s.

use std::error::Error as _;
use std::sync::Arc;
use std::time::Duration;

use metrics::{counter, describe_counter};
use open_shen_ecs::prelude::{Entity, Resource, World};
use open_shen_player_core::basic::audit::{self, AuditKind, BornAudit};
use open_shen_transport::proto::{self as transport, OfflineOp, offline_op};
use open_shen_types::{AccountId, Uid, UnixMillis};
use reqwest::Client;
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::config::AuditSection;
use crate::save::offline::OfflineOpRejected;

/// `[game.audit]`'s callout half; player-core's `AuditRules` is the other.
#[derive(Resource, Clone, Debug, Default)]
pub struct AuditCallout {
    /// `None` is the audit off.
    pub url: Option<Arc<str>>,
    pub timeout: Duration,
    pub language: Arc<str>,
    /// Official `item_queue_key` of the avatar rename audit config.
    pub rename_queue_key: Arc<str>,
}

impl AuditCallout {
    pub(crate) fn from_section(section: &AuditSection) -> Self {
        Self {
            url: section.url.as_deref().map(Arc::from),
            timeout: Duration::from_millis(section.timeout_ms),
            language: Arc::from(section.language.as_str()),
            rename_queue_key: Arc::from(section.rename_queue_key.as_str()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Queue {
    Nickname,
    Signature,
    BornNickname,
}

/// One audited text with the profile around it, as official `asyncNicknameSignatureAuditRequest`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AuditRequest {
    pub queue: Queue,
    pub uid: Uid,
    pub account: AccountId,
    pub region: String,
    pub language: Arc<str>,
    pub content: String,
    /// `None` for the born nickname, which never auto passes.
    pub auto_pass_at: Option<UnixMillis>,
    pub nickname: String,
    pub signature: String,
    /// The other kind's text still under review.
    pub other_pending: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PostFailure {
    Timeout,
    Transport,
    Status(u16),
}

impl PostFailure {
    fn label(self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::Transport => "transport",
            Self::Status(_) => "status",
        }
    }
}

/// Official `NicknameSignatureAuditData`, printed with its proto field names.
#[derive(Debug, Serialize)]
struct AuditBody<'a> {
    aid: String,
    entity_id: String,
    lang: &'a str,
    region: &'a str,
    uid: u32,
    queue_key: &'static str,
    audit_field_list: Vec<AuditField<'a>>,
    aux_field_list: Vec<AuxField>,
}

#[derive(Debug, Serialize)]
struct AuditField<'a> {
    name: &'static str,
    segment_list: [Segment<'a>; 1],
}

#[derive(Debug, Serialize)]
struct Segment<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    content: &'a str,
    /// Unix seconds; 0 on every field but the audited one.
    auto_pass_time: u32,
}

#[derive(Debug, Serialize)]
struct AuxField {
    name: &'static str,
    value: String,
}

#[derive(Debug, Deserialize)]
struct BornReply {
    action: Option<u32>,
}

impl Queue {
    pub(crate) fn of(kind: AuditKind) -> Self {
        match kind {
            AuditKind::Nickname => Self::Nickname,
            AuditKind::Signature => Self::Signature,
        }
    }

    /// Official 3.4's keys; the born nickname has no official queue.
    fn key(self) -> &'static str {
        match self {
            Self::Nickname => "hk4e_nickname",
            Self::Signature => "hk4e_signature",
            Self::BornNickname => "born_nickname",
        }
    }

    /// The audited field's name, then the other kind's.
    fn fields(self) -> (&'static str, &'static str) {
        match self {
            Self::Nickname | Self::BornNickname => ("nickname", "signature"),
            Self::Signature => ("signature", "nickname"),
        }
    }
}

fn body(request: &AuditRequest) -> AuditBody<'_> {
    let (audited, other) = request.queue.fields();
    let auto_pass_time = request
        .auto_pass_at
        .map_or(0, |at| u32::try_from(at.0 / 1000).unwrap_or(u32::MAX));
    let text = |name, content, auto_pass_time| AuditField {
        name,
        segment_list: [Segment {
            kind: "text",
            content,
            auto_pass_time,
        }],
    };
    let uid = request.uid.0.to_string();
    let aid = request.account.0.to_string();
    let aux = |name, value: &str| AuxField {
        name,
        value: value.to_owned(),
    };
    AuditBody {
        entity_id: format!("{}_{uid}", request.region),
        lang: &request.language,
        region: &request.region,
        uid: request.uid.0,
        queue_key: request.queue.key(),
        audit_field_list: vec![
            text(audited, &request.content, auto_pass_time),
            text("source_nickname", &request.nickname, 0),
            text("source_signature", &request.signature, 0),
            text(other, &request.other_pending, 0),
        ],
        aux_field_list: vec![
            aux("uid", &uid),
            aux("aid", &aid),
            aux("region", &request.region),
            aux("lang", &request.language),
        ],
        aid,
    }
}

/// Follows no redirect, so an audit `POST` never lands anywhere but `[game.audit] url`.
pub(crate) fn http_client() -> reqwest::Result<Client> {
    Client::builder().redirect(Policy::none()).build()
}

/// Posts a submitted text; nothing comes back into the world, the verdict is an offline op.
pub(crate) async fn submit(http: &Client, callout: &AuditCallout, request: &AuditRequest) {
    let Some(url) = &callout.url else {
        debug!("audit for {} with the audit off, not sent", request.uid);
        return;
    };
    let label = format!("{:?}", request.queue);
    let _ = post(
        http,
        url,
        callout.timeout,
        &label,
        request.uid,
        &body(request),
    )
    .await;
}

/// The born nickname's word filter action; `None` on any failure, which passes as unchecked.
pub async fn born_action(
    http: &Client,
    callout: &AuditCallout,
    born: &BornAudit,
    account: AccountId,
    region: &str,
) -> Option<u32> {
    let url = callout.url.as_deref()?;
    let request = AuditRequest {
        queue: Queue::BornNickname,
        uid: born.uid,
        account,
        region: region.to_owned(),
        language: callout.language.clone(),
        content: born.nickname.clone(),
        auto_pass_at: None,
        nickname: String::new(),
        signature: String::new(),
        other_pending: String::new(),
    };
    let label = format!("{:?}", request.queue);
    let response = post(
        http,
        url,
        callout.timeout,
        &label,
        request.uid,
        &body(&request),
    )
    .await
    .ok()?;
    match response.json::<BornReply>().await {
        Ok(reply) => reply.action,
        Err(error) => {
            warn!(
                "born audit reply for {} unreadable{}",
                born.uid,
                reason(error)
            );
            None
        }
    }
}

/// Logs and counts each failure, never with the text: it is what the service is there to judge.
pub(super) async fn post(
    http: &Client,
    url: &str,
    timeout: Duration,
    label: &str,
    uid: Uid,
    body: &impl Serialize,
) -> Result<reqwest::Response, PostFailure> {
    let sent = http.post(url).timeout(timeout).json(body).send().await;
    let (failure, cause) = match sent {
        Ok(response) if response.status().is_success() => return Ok(response),
        Ok(response) => (
            PostFailure::Status(response.status().as_u16()),
            String::new(),
        ),
        Err(error) if error.is_timeout() => (PostFailure::Timeout, String::new()),
        Err(error) => (PostFailure::Transport, reason(error)),
    };
    warn!("{label} audit callout for {uid} failed: {failure:?}{cause}");
    counter!("open_shen_game_audit_submit_failures_total", "reason" => failure.label())
        .increment(1);
    Err(failure)
}

/// Drops the url, which may carry a token, and walks the source chain down to the cause.
fn reason(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut reason = format!(": {error}");
    let mut source = error.source();
    while let Some(cause) = source {
        reason.push_str(&format!(": {cause}"));
        source = cause.source();
    }
    reason
}

/// The `AuditResult` offline op; a verdict for text no longer waiting is applied as ignored.
pub(crate) fn on_audit_result(
    world: &mut World,
    player: Entity,
    op: &OfflineOp,
) -> Result<(), OfflineOpRejected> {
    let Some(offline_op::Op::AuditResult(result)) = &op.op else {
        return Err(OfflineOpRejected("not an audit result".to_owned()));
    };
    let kind = match result.kind {
        transport::AuditKind::NICKNAME => AuditKind::Nickname,
        transport::AuditKind::SIGNATURE => AuditKind::Signature,
        other => {
            let reason = format!("audit kind {} is unknown", other.0);
            return Err(OfflineOpRejected(reason));
        }
    };
    let outcome = audit::on_result(world, player, kind, &result.content, result.pass);
    debug!(
        "{kind:?} verdict pass={} for {player}: {outcome:?}",
        result.pass
    );
    Ok(())
}

pub(crate) fn describe_metrics() {
    describe_counter!(
        "open_shen_game_audit_submit_failures_total",
        "Audit callouts that timed out, failed in transport or got a non-2xx status."
    );
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{Outbox, PlayerIndex, spawn_player};
    use open_shen_player_core::basic::audit::{
        AuditRules, AuditState, ContentAudit, ContentAudits,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpSocket};

    use super::*;

    #[test]
    fn an_audit_result_op_settles_the_waiting_text_it_names() {
        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        world.init_resource::<Outbox>();
        world.init_resource::<AuditRules>();
        let player = spawn_player(&mut world, Uid(10001)).unwrap();
        let waiting = ContentAudit {
            content: "hello".to_owned(),
            state: AuditState::Waiting,
            ..ContentAudit::default()
        };
        let audits = ContentAudits {
            signature: waiting,
            ..ContentAudits::default()
        };
        world.entity_mut(player).insert(audits);
        let verdict = transport::AuditResult {
            kind: transport::AuditKind::SIGNATURE,
            content: "hello".to_owned(),
            pass: false,
            ..transport::AuditResult::default()
        };
        let op = OfflineOp {
            op: Some(offline_op::Op::AuditResult(verdict)),
            ..OfflineOp::default()
        };
        on_audit_result(&mut world, player, &op).unwrap();
        let audits = world.get::<ContentAudits>(player).unwrap();
        assert_eq!(audits.signature.state, AuditState::Failed);
    }

    fn request(queue: Queue) -> AuditRequest {
        AuditRequest {
            queue,
            uid: Uid(10001),
            account: AccountId(7),
            region: "dev".to_owned(),
            language: "en".into(),
            content: "Lumine".to_owned(),
            auto_pass_at: Some(UnixMillis(1_795_003_200_000)),
            nickname: "Traveler".to_owned(),
            signature: "hi".to_owned(),
            other_pending: "hello".to_owned(),
        }
    }

    fn callout(url: &str, timeout_ms: u64) -> AuditCallout {
        AuditCallout {
            url: Some(url.into()),
            timeout: Duration::from_millis(timeout_ms),
            language: "en".into(),
            rename_queue_key: "".into(),
        }
    }

    /// Answers one request with `reply`, or holds it open forever with `None`.
    async fn stub(reply: Option<String>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/audit", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = [0; 4096];
            let _ = socket.read(&mut buffer).await;
            match reply {
                Some(reply) => socket.write_all(reply.as_bytes()).await.unwrap(),
                None => std::future::pending().await,
            }
        });
        url
    }

    /// Bound, never listening: connects are refused and no parallel stub can take the port.
    fn refusing(path: &str) -> (TcpSocket, String) {
        let socket = TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let url = format!("http://{}{path}", socket.local_addr().unwrap());
        (socket, url)
    }

    fn json_reply(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
             connection: close\r\n\r\n{body}",
            body.len()
        )
    }

    async fn posted(url: &str) -> Result<reqwest::Response, PostFailure> {
        let timeout = Duration::from_secs(5);
        let request = request(Queue::Nickname);
        post(
            &Client::new(),
            url,
            timeout,
            "Nickname",
            request.uid,
            &body(&request),
        )
        .await
    }

    async fn born_from(url: &str) -> Option<u32> {
        born_action(
            &Client::new(),
            &callout(url, 5000),
            &born(),
            AccountId(7),
            "dev",
        )
        .await
    }

    #[test]
    fn the_nickname_body_carries_every_audit_data_field() {
        let json = serde_json::to_value(body(&request(Queue::Nickname))).unwrap();
        let expected = serde_json::json!({
            "aid": "7",
            "entity_id": "dev_10001",
            "lang": "en",
            "region": "dev",
            "uid": 10001,
            "queue_key": "hk4e_nickname",
            "audit_field_list": [
                { "name": "nickname", "segment_list": [
                    { "type": "text", "content": "Lumine", "auto_pass_time": 1_795_003_200u32 }
                ] },
                { "name": "source_nickname", "segment_list": [
                    { "type": "text", "content": "Traveler", "auto_pass_time": 0 }
                ] },
                { "name": "source_signature", "segment_list": [
                    { "type": "text", "content": "hi", "auto_pass_time": 0 }
                ] },
                { "name": "signature", "segment_list": [
                    { "type": "text", "content": "hello", "auto_pass_time": 0 }
                ] }
            ],
            "aux_field_list": [
                { "name": "uid", "value": "10001" },
                { "name": "aid", "value": "7" },
                { "name": "region", "value": "dev" },
                { "name": "lang", "value": "en" }
            ]
        });
        assert_eq!(json, expected);
    }

    #[test]
    fn a_signature_body_names_the_nickname_as_the_other_field() {
        let json = serde_json::to_value(body(&request(Queue::Signature))).unwrap();
        assert_eq!(json["queue_key"], "hk4e_signature");
        assert_eq!(json["audit_field_list"][0]["name"], "signature");
        assert_eq!(json["audit_field_list"][3]["name"], "nickname");
    }

    #[test]
    fn a_born_body_has_no_auto_pass_time() {
        let mut born = request(Queue::BornNickname);
        born.auto_pass_at = None;
        let json = serde_json::to_value(body(&born)).unwrap();
        assert_eq!(json["queue_key"], "born_nickname");
        assert_eq!(json["audit_field_list"][0]["name"], "nickname");
        assert_eq!(
            json["audit_field_list"][0]["segment_list"][0]["auto_pass_time"],
            0
        );
    }

    #[tokio::test]
    async fn a_non_2xx_audit_reply_is_a_status_failure() {
        let url = stub(Some(json_reply("500 Oops", "{}"))).await;
        assert_eq!(posted(&url).await.err(), Some(PostFailure::Status(500)));
    }

    #[tokio::test]
    async fn a_redirect_reply_is_a_status_failure_and_not_followed() {
        let reply = "HTTP/1.1 307 Temporary Redirect\r\nlocation: http://127.0.0.1:1/\r\n\
                     content-length: 0\r\nconnection: close\r\n\r\n";
        let url = stub(Some(reply.to_owned())).await;
        let timeout = Duration::from_secs(5);
        let request = request(Queue::Nickname);
        let http = http_client().unwrap();
        let posted = post(
            &http,
            &url,
            timeout,
            "Nickname",
            request.uid,
            &body(&request),
        )
        .await;
        assert_eq!(posted.err(), Some(PostFailure::Status(307)));
    }

    #[tokio::test(start_paused = true)]
    async fn an_audit_post_past_its_timeout_is_a_timeout_failure() {
        let url = stub(None).await;
        assert_eq!(posted(&url).await.err(), Some(PostFailure::Timeout));
    }

    #[tokio::test]
    async fn an_unreachable_audit_service_is_a_transport_failure() {
        let (_held, url) = refusing("/audit");
        assert_eq!(posted(&url).await.err(), Some(PostFailure::Transport));
    }

    #[tokio::test]
    async fn a_transport_failure_reason_leaves_out_the_url() {
        let (_held, url) = refusing("/audit?token=hunter2");
        let error = Client::new().post(&url).send().await.unwrap_err();
        let reason = reason(error);
        assert!(reason.starts_with(": error sending request"), "{reason}");
        assert!(!reason.contains("hunter2"), "{reason}");
    }

    #[tokio::test]
    async fn an_unreadable_reply_reason_leaves_out_the_url() {
        let url = stub(Some(json_reply("200 OK", "not json"))).await + "?token=hunter2";
        let response = Client::new().post(&url).send().await.unwrap();
        let error = response.json::<BornReply>().await.unwrap_err();
        let reason = reason(error);
        assert!(
            reason.starts_with(": error decoding response body"),
            "{reason}"
        );
        assert!(!reason.contains("hunter2"), "{reason}");
    }

    fn born() -> BornAudit {
        BornAudit {
            uid: Uid(10001),
            nickname: "Lumine".to_owned(),
        }
    }

    #[tokio::test]
    async fn a_born_audit_returns_the_reply_action() {
        let reply = json_reply("200 OK", "{\"action\":2}");
        let url = stub(Some(reply)).await;
        assert_eq!(born_from(&url).await, Some(2));
    }

    #[tokio::test]
    async fn a_born_audit_reply_without_an_action_is_none() {
        let reply = json_reply("200 OK", "{}");
        let url = stub(Some(reply)).await;
        assert_eq!(born_from(&url).await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_born_audit_that_times_out_is_none() {
        let url = stub(None).await;
        let started = tokio::time::Instant::now();
        assert_eq!(born_from(&url).await, None);
        let elapsed = started.elapsed();
        assert!(elapsed >= Duration::from_secs(5) && elapsed < Duration::from_secs(6));
    }

    #[tokio::test]
    async fn a_born_audit_with_the_audit_off_sends_nothing() {
        let off = AuditCallout::default();
        let action = born_action(&Client::new(), &off, &born(), AccountId(7), "dev").await;
        assert_eq!(action, None);
    }
}
