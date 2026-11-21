//! The wish history page behind a banner's `gacha_record_url`.

use std::io;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Html;
use axum::routing::get;
use open_shen_transport::catalogue::dbgate;
use open_shen_transport::proto::{GachaRecordData, ListGachaRecordsReq};
use open_shen_transport::{Broker, Context, Scope};
use open_shen_types::UnixMillis;
use serde::Deserialize;
use tracing::warn;

use crate::accounts::Accounts;
use crate::http::announce::board_time;
use crate::http::stubs::StubError;

const PAGE: &str = include_str!("../../static/gacha_record.html");
const PAGE_FILE: &str = "gacha_record.html";
/// dbgate clamps a page to 20 records.
const PAGE_SIZE: u32 = 20;
const DAY_MS: u64 = 86_400_000;
/// Character event wish-2 (400) shares the character event's (301) pity and its records.
const SPECIAL_ACTIVITY_AVATAR: u32 = 400;
const ACTIVITY_AVATAR: u32 = 301;
const EXPIRED: &str = "Your session expired, reopen the history from the wish menu.";
const UNAVAILABLE: &str = "The history is unavailable, try again later.";

/// `since_ms` for `ListGachaRecordsReq`: `now - days * 86_400_000`, or 0 (no bound) when days is 0.
pub(crate) fn history_since(now: UnixMillis, days: u32) -> u64 {
    if days == 0 {
        return 0;
    }
    now.0.saturating_sub(u64::from(days) * DAY_MS)
}

/// `<static_dir>/gacha_record.html`, which replaces the compiled-in page; `None` without one.
pub fn page_override(static_dir: Option<&Path>) -> Result<Option<String>, StubError> {
    let Some(dir) = static_dir else {
        return Ok(None);
    };
    let path = dir.join(PAGE_FILE);
    match std::fs::read_to_string(&path) {
        Ok(page) => Ok(Some(page)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(StubError::Read {
            path: path.display().to_string(),
            source,
        }),
    }
}

/// The client appends `authkey_ver`, `sign_type` and `lang` too; the page ignores them.
#[derive(Deserialize)]
pub struct RecordQuery {
    #[serde(default)]
    pub authkey: String,
    #[serde(default)]
    pub gacha_type: u32,
    /// 1 is the newest page.
    #[serde(default = "first_page")]
    pub page: u32,
}

fn first_page() -> u32 {
    1
}

/// `GET /gacha/record`; `history_days` 0 lists every record.
#[derive(Clone)]
pub struct HistoryPage {
    accounts: Accounts,
    broker: Broker,
    history_days: u32,
    page: Arc<str>,
}

impl HistoryPage {
    /// `page` replaces the compiled-in template when given.
    pub fn new(accounts: Accounts, broker: Broker, history_days: u32, page: Option<&str>) -> Self {
        Self {
            accounts,
            broker,
            history_days,
            page: page.unwrap_or(PAGE).into(),
        }
    }

    pub fn router(self) -> Router {
        Router::new()
            .route("/gacha/record", get(record))
            .with_state(self)
    }

    fn message(&self, status: StatusCode, message: &str) -> (StatusCode, Html<String>) {
        let page = render(&self.page, message, "", "");
        (status, Html(page))
    }
}

/// Every value is a number, a time or a fixed text; the authkey was parsed as alphanumerics.
fn render(page: &str, message: &str, rows: &str, links: &str) -> String {
    page.replace("{{message}}", message)
        .replace("{{rows}}", rows)
        .replace("{{links}}", links)
}

fn rows(records: &[GachaRecordData]) -> String {
    let row = |record: &GachaRecordData| {
        let at = i64::try_from(record.at_ms / 1000).unwrap_or(i64::MAX);
        let (time, item, banner) = (board_time(at, 0), record.item_id, record.schedule_id);
        format!("<tr><td>{time}</td><td>{item}</td><td>{banner}</td></tr>")
    };
    records.iter().map(row).collect::<Vec<_>>().join("\n")
}

/// Previous while past the first page, next while dbgate says there is more.
fn links(query: &RecordQuery, more: bool) -> String {
    let link = |page: u32, label: &str| {
        let (authkey, gacha_type) = (&query.authkey, query.gacha_type);
        format!("<a href=\"?authkey={authkey}&gacha_type={gacha_type}&page={page}\">{label}</a>")
    };
    let previous = if query.page > 1 {
        link(query.page - 1, "Previous")
    } else {
        String::new()
    };
    let next = if more {
        link(query.page.saturating_add(1), "Next")
    } else {
        String::new()
    };
    format!("<span>{previous}</span><span>{next}</span>")
}

async fn record(
    State(history): State<HistoryPage>,
    Query(mut query): Query<RecordQuery>,
) -> (StatusCode, Html<String>) {
    query.page = query.page.max(1);
    let now = UnixMillis::now();
    let Ok(owner) = history.accounts.verify_authkey(&query.authkey, now).await else {
        return history.message(StatusCode::OK, EXPIRED);
    };

    let gacha_type = match query.gacha_type {
        SPECIAL_ACTIVITY_AVATAR => ACTIVITY_AVATAR,
        other => other,
    };
    let req = ListGachaRecordsReq {
        uid: owner.uid.0,
        gacha_type,
        page: query.page - 1,
        size: PAGE_SIZE,
        since_ms: history_since(now, history.history_days),
        ..ListGachaRecordsReq::default()
    };
    let region = Scope::Region(owner.region.clone());
    let route = dbgate::GACHA_LIST
        .to(&region)
        .expect("dbgate is a regional service");
    let context = Context::new_trace();
    let rsp = match history.broker.request(&route, &req, &context).await {
        Ok(rsp) => rsp,
        Err(error) => {
            let region = owner.region.as_str();
            warn!("wish history of region {region} unavailable: {error}");
            return history.message(StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE);
        }
    };

    let page = render(
        &history.page,
        "",
        &rows(&rsp.records),
        &links(&query, rsp.more),
    );
    (StatusCode::OK, Html(page))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use open_shen_bootstrap::ConfigDoc;
    use open_shen_data::{NewAccount, Store};
    use open_shen_transport::proto::ListGachaRecordsRsp;
    use open_shen_transport::{
        BrokerConfig, Delivery, Identity, InProcessBus, QueueGroup, Region, ServerId, ServiceKind,
    };
    use open_shen_types::{PermissionSet, Uid};
    use tokio::sync::oneshot;
    use tokio::time::timeout;
    use tower::ServiceExt;

    use super::*;

    const WAIT: Duration = Duration::from_secs(5);
    const UID: Uid = Uid(10001);

    fn broker(bus: &InProcessBus, scope: Scope, kind: ServiceKind) -> Broker {
        let identity = Identity::new(scope, kind, ServerId::new(1).unwrap()).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity, &config)
    }

    fn dev() -> Region {
        Region::new("dev").unwrap()
    }

    /// The page over an in-memory account store, with one live authkey for `UID` in `dev`.
    async fn history(bus: &InProcessBus, days: u32) -> (HistoryPage, String) {
        let text = "[sdk]\npassword_transport = \"rsa_or_plain\"\n[sdk.http]\n\
                    listen = \"127.0.0.1:0\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
                    [broker]\nkind = \"in_process\"\n";
        let config = crate::load_config(&ConfigDoc::from_parts(text, Vec::new()).unwrap()).unwrap();
        let store = Arc::new(Store::connect(&config.database).await.unwrap());
        let accounts = Accounts::new(store.clone(), &config, None);
        let new = NewAccount {
            username: "lumine".into(),
            email: None,
            password_hash: "$argon2id$".into(),
            permissions: PermissionSet::empty(),
        };
        let id = store.create_account(&new, UnixMillis(5)).await.unwrap().id;
        let region = dev();
        let issued = accounts.issue_authkey(id, UID, &region, UnixMillis::now());
        let (authkey, _) = issued.await.unwrap();

        let sdk = broker(bus, Scope::Global, ServiceKind::Sdk);
        let page = HistoryPage::new(accounts, sdk, days, Some("{{message}}|{{rows}}|{{links}}"));
        (page, authkey.expose().to_owned())
    }

    /// Answers one `gacha.list` in `dev` with `rsp` and hands back what it was asked.
    async fn fake_dbgate(
        bus: &InProcessBus,
        rsp: ListGachaRecordsRsp,
    ) -> oneshot::Receiver<ListGachaRecordsReq> {
        let dbgate = broker(bus, Scope::Region(dev()), ServiceKind::Dbgate);
        let route = dbgate.route(&dbgate::GACHA_LIST);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Dbgate));
        let mut service = dbgate.serve(&route, group).await.unwrap();
        let (asked, seen) = oneshot::channel();
        tokio::spawn(async move {
            let _dbgate = dbgate;
            let request = service.next().await.unwrap();
            let _ = asked.send(request.message.clone());
            request.reply(&rsp).await.unwrap();
        });
        seen
    }

    async fn get(page: HistoryPage, query: &str) -> (StatusCode, String) {
        let request = Request::get(format!("/gacha/record?{query}"))
            .body(Body::empty())
            .unwrap();
        let response = page.router().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[test]
    fn history_since_subtracts_the_configured_days() {
        let now = UnixMillis(200 * DAY_MS);

        assert_eq!(history_since(now, 180), 20 * DAY_MS);
        assert_eq!(history_since(UnixMillis(5), 1), 0);
    }

    #[test]
    fn history_since_is_zero_for_zero_days() {
        assert_eq!(history_since(UnixMillis(200 * DAY_MS), 0), 0);
    }

    #[test]
    fn a_page_in_static_dir_replaces_the_compiled_in_one() {
        let dir = std::env::temp_dir().join(format!("open-shen-gacha-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let before = page_override(Some(&dir)).unwrap();
        std::fs::write(dir.join(PAGE_FILE), "{{rows}}").unwrap();

        let after = page_override(Some(&dir)).unwrap();

        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(before, None);
        assert_eq!(after.as_deref(), Some("{{rows}}"));
        assert_eq!(page_override(None).unwrap(), None);
    }

    #[test]
    fn the_compiled_in_page_has_every_placeholder() {
        for placeholder in ["{{message}}", "{{rows}}", "{{links}}"] {
            assert!(PAGE.contains(placeholder), "{placeholder}");
        }
    }

    #[tokio::test]
    async fn an_invalid_authkey_renders_the_expired_page_without_a_dbgate_request() {
        let bus = InProcessBus::new();
        let (page, _) = history(&bus, 180).await;
        let seen = fake_dbgate(&bus, ListGachaRecordsRsp::default()).await;

        let (status, body) = get(page, "authkey=dev.10001.nope&gacha_type=301").await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, format!("{EXPIRED}||"));
        assert!(timeout(Duration::from_millis(100), seen).await.is_err());
    }

    #[tokio::test]
    async fn the_page_asks_the_authkey_regions_dbgate_with_the_uid_and_since() {
        let bus = InProcessBus::new();
        let (page, authkey) = history(&bus, 180).await;
        let record = GachaRecordData {
            gacha_type: 301,
            seq: 3,
            schedule_id: 10,
            item_id: 10_000_089,
            at_ms: 1_763_300_000_000,
            ..GachaRecordData::default()
        };
        let rsp = ListGachaRecordsRsp {
            records: vec![record],
            more: true,
            ..ListGachaRecordsRsp::default()
        };
        let seen = fake_dbgate(&bus, rsp).await;
        let before = UnixMillis::now();

        let query = format!("authkey={authkey}&gacha_type=301&page=2&lang=en-us");
        let (status, body) = get(page, &query).await;

        let asked = timeout(WAIT, seen).await.unwrap().unwrap();
        assert_eq!((asked.uid, asked.gacha_type, asked.page), (10001, 301, 1));
        assert_eq!(asked.size, 20);
        assert!(asked.since_ms >= history_since(before, 180));
        assert!(asked.since_ms <= history_since(UnixMillis::now(), 180));
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("<td>2025-11-16 13:33:20</td><td>10000089</td><td>10</td>"));
        assert!(body.contains("page=1\">Previous</a>"), "{body}");
        assert!(body.contains("page=3\">Next</a>"), "{body}");
    }

    #[tokio::test]
    async fn a_wish_2_history_asks_for_the_character_event_records() {
        let bus = InProcessBus::new();
        let (page, authkey) = history(&bus, 180).await;
        let seen = fake_dbgate(&bus, ListGachaRecordsRsp::default()).await;

        get(page, &format!("authkey={authkey}&gacha_type=400")).await;

        let asked = timeout(WAIT, seen).await.unwrap().unwrap();
        assert_eq!(asked.gacha_type, 301);
    }

    #[tokio::test]
    async fn a_missing_dbgate_answers_503() {
        let bus = InProcessBus::new();
        let (page, authkey) = history(&bus, 180).await;

        let (status, body) = get(page, &format!("authkey={authkey}&gacha_type=301")).await;

        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body, format!("{UNAVAILABLE}||"));
    }
}
