//! The wish history page behind a banner's `gacha_record_url`.

pub mod details;
pub(crate) mod items;

use std::io;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Html;
use axum::routing::get;
use open_shen_resources::{GachaType, Lang, ResourcePack};
use open_shen_transport::catalogue::dbgate;
use open_shen_transport::proto::{GachaRecordData, ListGachaRecordsReq};
use open_shen_transport::{Broker, Context, Scope};
use open_shen_types::{ItemId, UnixMillis};
use serde::Deserialize;
use tracing::warn;

use crate::accounts::{AccountError, Accounts};
use crate::http::announce::board_time;
use crate::http::gacha::items::{item_label, name_cell, page_lang};
use crate::http::stubs::StubError;

const PAGE: &str = include_str!("../../../static/pages/gacha_record.html");
pub(crate) const PAGE_FILE: &str = "gacha_record.html";
/// dbgate clamps a page to 20 records.
const PAGE_SIZE: u32 = 20;
const DAY_MS: u64 = 86_400_000;
/// Longer than any language code a client sends.
const MAX_LANG_LEN: usize = 16;
const EXPIRED: &str = "Your session expired, reopen the history from the wish menu.";
const UNAVAILABLE: &str = "The history is unavailable, try again later.";

/// The history page's tabs, in page order.
pub(crate) const TABS: [GachaType; 4] = [
    GachaType::ActivityAvatar,
    GachaType::ActivityWeapon,
    GachaType::Standard,
    GachaType::Newbie,
];

/// `since_ms` for `ListGachaRecordsReq`: `now - days * 86_400_000`, or 0 (no bound) when days is 0.
pub(crate) fn history_since(now: UnixMillis, days: u32) -> u64 {
    if days == 0 {
        return 0;
    }

    now.0.saturating_sub(u64::from(days) * DAY_MS)
}

/// A wish-2 banner shares Character Event Wish, which also opens for a type with no tab.
pub(crate) fn tab_of(gacha_type: u32) -> GachaType {
    match GachaType::from_code(gacha_type) {
        Some(tab) if TABS.contains(&tab) => tab,
        _ => GachaType::ActivityAvatar,
    }
}

/// Character Event Wish lists both character event banners, as the page does.
pub(crate) fn listed_types(tab: GachaType) -> Vec<u32> {
    match tab {
        GachaType::ActivityAvatar => vec![
            GachaType::ActivityAvatar.code(),
            GachaType::SpecialActivityAvatar.code(),
        ],
        other => vec![other.code()],
    }
}

/// The tab and wish type names, empty for a type no 3.4 banner used.
pub(crate) fn wish_type_name(gacha_type: GachaType) -> &'static str {
    match gacha_type {
        GachaType::Newbie => "Beginners' Wish",
        GachaType::Standard => "Standard Wish",
        GachaType::ActivityAvatar => "Character Event Wish",
        GachaType::SpecialActivityAvatar => "Character Event Wish-2",
        GachaType::ActivityWeapon => "Weapon Event Wish",
        GachaType::StandardAvatar
        | GachaType::StandardWeapon
        | GachaType::Activity
        | GachaType::ActivityCity
        | GachaType::Unknown => "",
    }
}

/// `<static_dir>/<file>`, which replaces a compiled-in page, or `None` without one.
pub fn page_override(static_dir: Option<&Path>, file: &str) -> Result<Option<String>, StubError> {
    let Some(dir) = static_dir else {
        return Ok(None);
    };
    let path = dir.join(file);
    match std::fs::read_to_string(&path) {
        Ok(page) => Ok(Some(page)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(StubError::Read { path: path.display().to_string(), source }),
    }
}

/// The client appends `authkey_ver` and `sign_type` too, and the page ignores them.
#[derive(Deserialize)]
pub struct RecordQuery {
    #[serde(default)]
    pub authkey: String,
    /// Gacha log links name it `init_type`.
    #[serde(default, alias = "init_type")]
    pub gacha_type: u32,
    /// 1 is the newest page.
    #[serde(default = "first_page")]
    pub page: u32,
    #[serde(default)]
    pub lang: String,
}

fn first_page() -> u32 {
    1
}

/// `GET /gacha/record`.
///
/// `history_days` 0 lists every record.
#[derive(Clone)]
pub struct HistoryPage {
    accounts: Accounts,
    broker: Broker,
    history_days: u32,
    pack: Option<Arc<ResourcePack>>,
    page: Arc<str>,
}

impl HistoryPage {
    /// `page` replaces the compiled-in template when given.
    ///
    /// Without a pack items show as ids.
    pub fn new(
        accounts: Accounts,
        broker: Broker,
        history_days: u32,
        pack: Option<Arc<ResourcePack>>,
        page: Option<&str>,
    ) -> Self {
        Self {
            accounts,
            broker,
            history_days,
            pack,
            page: page.unwrap_or(PAGE).into(),
        }
    }

    pub fn router(self) -> Router {
        Router::new()
            .route("/gacha/record", get(record))
            .with_state(self)
    }

    fn message(&self, status: StatusCode, message: &str) -> (StatusCode, Html<String>) {
        let page = render(&self.page, message, "", "", "");
        (status, Html(page))
    }
}

/// Names are escaped and `lang` filtered.
///
/// The authkey was verified, the rest is fixed text.
fn render(page: &str, message: &str, tabs: &str, rows: &str, links: &str) -> String {
    page.replace("{{message}}", message)
        .replace("{{tabs}}", tabs)
        .replace("{{rows}}", rows)
        .replace("{{links}}", links)
}

/// Item type, item name, wish type and time, as the page's columns.
fn rows(records: &[GachaRecordData], pack: Option<&ResourcePack>, lang: Lang) -> String {
    let row = |record: &GachaRecordData| {
        let label = item_label(pack, ItemId(record.item_id), lang);
        let kind = label.kind.map_or("", |kind| kind.label());
        let wish = GachaType::from_code(record.gacha_type).map_or("", wish_type_name);
        let at = i64::try_from(record.at_ms / 1000).unwrap_or(i64::MAX);
        let (name, time) = (name_cell(&label), board_time(at, 0));

        format!("<tr><td>{kind}</td>{name}<td>{wish}</td><td>{time}</td></tr>")
    };

    records.iter().map(row).collect::<Vec<_>>().join("\n")
}

/// The query a link carries: the authkey, the tab, the page and a plain `lang`.
fn href(query: &RecordQuery, tab: GachaType, page: u32) -> String {
    let (authkey, gacha_type) = (&query.authkey, tab.code());
    let mut href = format!("?authkey={authkey}&gacha_type={gacha_type}&page={page}");
    if is_plain_lang(&query.lang) {
        href.push_str("&lang=");
        href.push_str(&query.lang);
    }

    href
}

/// A code like `en-us`, so it can go back into a link unescaped.
fn is_plain_lang(lang: &str) -> bool {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
    !lang.is_empty() && lang.len() <= MAX_LANG_LEN && lang.bytes().all(plain)
}

/// Each tab links to its first page.
///
/// The open one is marked `current`.
fn tabs(query: &RecordQuery, open: GachaType) -> String {
    let anchor = |tab: GachaType| {
        let class = if tab == open {
            " class=\"current\""
        } else {
            ""
        };
        let (link, name) = (href(query, tab, 1), wish_type_name(tab));

        format!("<a href=\"{link}\"{class}>{name}</a>")
    };

    TABS.into_iter().map(anchor).collect::<Vec<_>>().join("\n")
}

/// Previous while past the first page, next while dbgate says there is more.
fn links(query: &RecordQuery, tab: GachaType, more: bool) -> String {
    let link =
        |page: u32, label: &str| format!("<a href=\"{}\">{label}</a>", href(query, tab, page));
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

/// The page for a failed authkey check: a store failure is ours, anything else the authkey's.
fn refusal(error: &AccountError) -> (StatusCode, &'static str) {
    match error {
        AccountError::Store(_) => (StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE),
        _ => (StatusCode::OK, EXPIRED),
    }
}

async fn record(
    State(history): State<HistoryPage>,
    Query(mut query): Query<RecordQuery>,
) -> (StatusCode, Html<String>) {
    query.page = query.page.max(1);
    let now = UnixMillis::now();
    let owner = match history.accounts.verify_authkey(&query.authkey, now).await {
        Ok(owner) => owner,
        Err(error) => {
            if let AccountError::Store(store) = &error {
                warn!("wish history authkey check failed: {store}");
            }
            let (status, message) = refusal(&error);
            return history.message(status, message);
        }
    };

    let tab = tab_of(query.gacha_type);
    let req = ListGachaRecordsReq {
        uid: owner.uid.0,
        gacha_types: listed_types(tab),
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

    let lang = page_lang(&query.lang);
    let page = render(
        &history.page,
        "",
        &tabs(&query, tab),
        &rows(&rsp.records, history.pack.as_deref(), lang),
        &links(&query, tab, rsp.more),
    );

    (StatusCode::OK, Html(page))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use open_shen_bootstrap::ConfigDoc;
    use open_shen_data::{DataError, NewAccount, Store};
    use open_shen_transport::proto::ListGachaRecordsRsp;
    use open_shen_transport::{
        BrokerConfig, Delivery, Identity, InProcessBus, QueueGroup, Region, ServerId, ServiceKind,
    };
    use open_shen_types::{PermissionSet, Uid};
    use tokio::sync::oneshot;
    use tokio::time::timeout;
    use tower::ServiceExt;

    use super::*;
    use crate::http::gacha::items::fixtures::{COOL_STEEL, VENTI, VENTI_CARD, test_pack};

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
            username_chosen: true,
        };
        let id = store.create_account(&new, UnixMillis(5)).await.unwrap().id;
        let region = dev();
        let issued = accounts.issue_authkey(id, UID, &region, UnixMillis::now());
        let (authkey, _) = issued.await.unwrap();

        let sdk = broker(bus, Scope::Global, ServiceKind::Sdk);
        let template = Some("{{message}}|{{tabs}}|{{rows}}|{{links}}");
        let page = HistoryPage::new(accounts, sdk, days, None, template);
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
    fn only_a_refused_authkey_reads_as_an_expired_session() {
        let store = AccountError::Store(DataError::Sql(sqlx::Error::PoolClosed));

        assert_eq!(
            refusal(&store),
            (StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE)
        );
        assert_eq!(
            refusal(&AccountError::TokenRejected),
            (StatusCode::OK, EXPIRED)
        );
        assert_eq!(refusal(&AccountError::Deleted), (StatusCode::OK, EXPIRED));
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
        let before = page_override(Some(&dir), PAGE_FILE).unwrap();
        std::fs::write(dir.join(PAGE_FILE), "{{rows}}").unwrap();

        let after = page_override(Some(&dir), PAGE_FILE).unwrap();

        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(before, None);
        assert_eq!(after.as_deref(), Some("{{rows}}"));
        assert_eq!(page_override(None, PAGE_FILE).unwrap(), None);
    }

    #[test]
    fn the_compiled_in_page_has_every_placeholder() {
        for placeholder in ["{{message}}", "{{tabs}}", "{{rows}}", "{{links}}"] {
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
        assert_eq!(body, format!("{EXPIRED}|||"));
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
        assert_eq!((asked.uid, asked.page, asked.size), (10001, 1, 20));
        assert_eq!(asked.gacha_types, [301, 400]);
        assert!(asked.since_ms >= history_since(before, 180));
        assert!(asked.since_ms <= history_since(UnixMillis::now(), 180));
        assert_eq!(status, StatusCode::OK);
        let row = "<tr><td></td><td>10000089</td><td>Character Event Wish</td>\
                   <td>2025-11-16 13:33:20</td></tr>";
        assert!(body.contains(row), "{body}");
        assert!(body.contains("page=1&lang=en-us\">Previous</a>"), "{body}");
        assert!(body.contains("page=3&lang=en-us\">Next</a>"), "{body}");
    }

    #[tokio::test]
    async fn a_wish_2_history_asks_for_the_character_event_records() {
        let bus = InProcessBus::new();
        let (page, authkey) = history(&bus, 180).await;
        let seen = fake_dbgate(&bus, ListGachaRecordsRsp::default()).await;

        get(page, &format!("authkey={authkey}&gacha_type=400")).await;

        let asked = timeout(WAIT, seen).await.unwrap().unwrap();
        assert_eq!(asked.gacha_types, [301, 400]);
    }

    #[tokio::test]
    async fn the_official_init_type_names_the_tab_too() {
        let bus = InProcessBus::new();
        let (page, authkey) = history(&bus, 180).await;
        let seen = fake_dbgate(&bus, ListGachaRecordsRsp::default()).await;

        get(page, &format!("authkey={authkey}&init_type=302")).await;

        let asked = timeout(WAIT, seen).await.unwrap().unwrap();
        assert_eq!(asked.gacha_types, [302]);
    }

    #[tokio::test]
    async fn a_missing_dbgate_answers_503() {
        let bus = InProcessBus::new();
        let (page, authkey) = history(&bus, 180).await;

        let (status, body) = get(page, &format!("authkey={authkey}&gacha_type=301")).await;

        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body, format!("{UNAVAILABLE}|||"));
    }

    fn query(lang: &str) -> RecordQuery {
        RecordQuery {
            authkey: "dev.10001.key".to_owned(),
            gacha_type: 301,
            page: 1,
            lang: lang.to_owned(),
        }
    }

    #[test]
    fn a_wish_2_or_unknown_type_opens_the_character_event_tab() {
        assert_eq!(tab_of(400), GachaType::ActivityAvatar);
        assert_eq!(tab_of(0), GachaType::ActivityAvatar);
        assert_eq!(tab_of(202), GachaType::ActivityAvatar);
        assert_eq!(tab_of(302), GachaType::ActivityWeapon);
        assert_eq!(tab_of(200), GachaType::Standard);
        assert_eq!(tab_of(100), GachaType::Newbie);
    }

    #[test]
    fn the_character_event_tab_lists_both_character_event_types() {
        assert_eq!(listed_types(GachaType::ActivityAvatar), [301, 400]);
        assert_eq!(listed_types(GachaType::ActivityWeapon), [302]);
        assert_eq!(listed_types(GachaType::Standard), [200]);
        assert_eq!(listed_types(GachaType::Newbie), [100]);
    }

    #[test]
    fn rows_name_the_item_its_type_and_the_records_own_wish_type() {
        let pack = test_pack();
        let record = |gacha_type, item_id| GachaRecordData {
            gacha_type,
            item_id,
            at_ms: 1_763_300_000_000,
            ..GachaRecordData::default()
        };
        let records = [
            record(301, VENTI),
            record(400, VENTI_CARD),
            record(200, COOL_STEEL),
        ];

        let rows = rows(&records, Some(&pack), Lang::En);

        let expected = [
            "<tr><td>Character</td><td class=\"rank-5\">Venti (5-Star)</td>\
             <td>Character Event Wish</td><td>2025-11-16 13:33:20</td></tr>",
            "<tr><td>Character</td><td class=\"rank-5\">Venti (5-Star)</td>\
             <td>Character Event Wish-2</td><td>2025-11-16 13:33:20</td></tr>",
            "<tr><td>Weapon</td><td class=\"rank-3\">Cool Steel</td>\
             <td>Standard Wish</td><td>2025-11-16 13:33:20</td></tr>",
        ];
        assert_eq!(rows, expected.join("\n"));
    }

    #[test]
    fn the_page_renders_tabs_with_the_open_one_marked() {
        let tabs = tabs(&query("en-us"), GachaType::ActivityWeapon);
        let unsafe_lang = links(&query("en\"><b"), GachaType::Standard, true);

        let expected = [
            "<a href=\"?authkey=dev.10001.key&gacha_type=301&page=1&lang=en-us\">\
             Character Event Wish</a>",
            "<a href=\"?authkey=dev.10001.key&gacha_type=302&page=1&lang=en-us\" \
             class=\"current\">Weapon Event Wish</a>",
            "<a href=\"?authkey=dev.10001.key&gacha_type=200&page=1&lang=en-us\">\
             Standard Wish</a>",
            "<a href=\"?authkey=dev.10001.key&gacha_type=100&page=1&lang=en-us\">\
             Beginners' Wish</a>",
        ];
        assert_eq!(tabs, expected.join("\n"));
        let next = "<a href=\"?authkey=dev.10001.key&gacha_type=200&page=2\">Next</a>";
        assert_eq!(unsafe_lang, format!("<span></span><span>{next}</span>"));
    }
}
