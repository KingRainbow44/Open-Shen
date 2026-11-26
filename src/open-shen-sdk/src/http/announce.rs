use std::collections::HashSet;
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use axum::extract::rejection::QueryRejection;
use axum::extract::{ConnectInfo, Path as UrlPath, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use open_shen_bootstrap::HttpConfig;
use open_shen_types::UnixMillis;
use serde::Deserialize;
use serde_json::{Value, json};
use tracing::debug;

use crate::http::SdkState;
use crate::http::envelope::Api;

const ASSET_DIR: &str = "announcement";
const ASSET_ROUTE: &str = "/announcement/assets";

/// Where the 7.2 client opens the board as a web page.
pub(crate) const PAGE_PATH: &str = "/hk4e/announcement/index.html";
const PAGE: &str = include_str!("../../static/announcement.html");

/// `[sdk.announcements]`; content and banner files live in `<static_dir>/announcement/`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnouncementsConfig {
    /// Hours east of UTC for the board's `timezone` and its time strings.
    #[serde(default)]
    pub timezone: i8,
    #[serde(default)]
    pub entry: Vec<EntryConfig>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryConfig {
    pub id: u32,
    pub kind: AnnKind,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    /// A file in `<static_dir>/announcement/`, or an absolute URL.
    #[serde(default)]
    pub banner: String,
    pub content_file: Option<String>,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub tag_label: String,
    pub start: i64,
    pub end: i64,
    /// `""` for every language, else the client's `lang`.
    #[serde(default)]
    pub lang: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AnnKind {
    Activity,
    System,
}

impl AnnKind {
    const ALL: [Self; 2] = [Self::Activity, Self::System];

    const fn type_id(self) -> u32 {
        match self {
            Self::Activity => 1,
            Self::System => 2,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Activity => "Activity",
            Self::System => "System",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnnouncementEntry {
    pub id: u32,
    pub kind: AnnKind,
    pub title: String,
    pub subtitle: String,
    pub banner: String,
    pub content: String,
    pub tag_label: String,
    pub start: i64,
    pub end: i64,
    pub lang: String,
}

#[derive(Debug, thiserror::Error)]
pub enum AnnError {
    #[error("timezone {0} is outside -12 to 14")]
    Timezone(i8),
    #[error("entry {0} is listed twice")]
    DuplicateId(u32),
    #[error("entry {0} starts at or after its end")]
    Window(u32),
    #[error("entry {0} names a content_file but sdk.static_dir is unset")]
    NoStaticDir(u32),
    #[error("entry {id}: content_file {file:?} is not a plain file name")]
    BadFileName { id: u32, file: String },
    #[error("entry {id}: cannot read {path}: {source}")]
    Read {
        id: u32,
        path: String,
        source: io::Error,
    },
}

/// The announcement board, read once at start.
#[derive(Debug, Default)]
pub struct Announcements {
    entries: Vec<AnnouncementEntry>,
    timezone_hours: i8,
}

impl Announcements {
    /// Reads `content_file`s; fails on a missing file, a duplicate id or `start >= end`.
    pub fn load(config: &AnnouncementsConfig, static_dir: Option<&Path>) -> Result<Self, AnnError> {
        if !(-12..=14).contains(&config.timezone) {
            return Err(AnnError::Timezone(config.timezone));
        }
        let mut seen = HashSet::new();
        let mut entries = Vec::with_capacity(config.entry.len());
        for entry in &config.entry {
            if !seen.insert(entry.id) {
                return Err(AnnError::DuplicateId(entry.id));
            }
            if entry.start >= entry.end {
                return Err(AnnError::Window(entry.id));
            }
            let content = match &entry.content_file {
                Some(file) => read_content(entry.id, file, static_dir)?,
                None => entry.content.clone(),
            };
            entries.push(AnnouncementEntry {
                id: entry.id,
                kind: entry.kind,
                title: entry.title.clone(),
                subtitle: entry.subtitle.clone(),
                banner: entry.banner.clone(),
                content,
                tag_label: entry.tag_label.clone(),
                start: entry.start,
                end: entry.end,
                lang: entry.lang.clone(),
            });
        }
        Ok(Self {
            entries,
            timezone_hours: config.timezone,
        })
    }

    /// Entries live at `now_s` matching `lang`, grouped by kind.
    pub fn board(&self, now_s: i64, lang: &str, base: &str) -> Value {
        let live: Vec<_> = self.live(now_s, lang).collect();
        let mut groups = Vec::new();
        for kind in AnnKind::ALL {
            let list: Vec<Value> = live
                .iter()
                .filter(|entry| entry.kind == kind)
                .map(|entry| self.board_entry(entry, base))
                .collect();
            if !list.is_empty() {
                groups.push(json!({
                    "list": list,
                    "type_id": kind.type_id(),
                    "type_label": kind.label(),
                }));
            }
        }
        let type_list: Vec<Value> = AnnKind::ALL
            .iter()
            .map(|kind| {
                let label = kind.label();
                json!({ "id": kind.type_id(), "name": label, "mi18n_name": label })
            })
            .collect();
        json!({
            "list": groups,
            "total": live.len(),
            "type_list": type_list,
            "alert": false,
            "alert_id": 0,
            "timezone": self.timezone_hours,
            "t": (now_s.saturating_mul(1000)).to_string(),
            "pic_list": [],
            "pic_total": 0,
            "pic_type_list": [],
            "pic_alert": false,
            "pic_alert_id": 0,
            "static_sign": "",
            "banner": "",
        })
    }

    pub fn content(&self, now_s: i64, lang: &str, base: &str) -> Value {
        let list: Vec<Value> = self
            .live(now_s, lang)
            .map(|entry| {
                json!({
                    "ann_id": entry.id,
                    "title": entry.title,
                    "subtitle": entry.subtitle,
                    "banner": banner_url(&entry.banner, base),
                    "content": entry.content,
                    "lang": lang,
                })
            })
            .collect();
        json!({ "total": list.len(), "list": list, "pic_list": [], "pic_total": 0 })
    }

    fn live<'a>(
        &'a self,
        now_s: i64,
        lang: &'a str,
    ) -> impl Iterator<Item = &'a AnnouncementEntry> {
        self.entries.iter().filter(move |entry| {
            let shown = entry.lang.is_empty() || entry.lang.eq_ignore_ascii_case(lang);
            shown && entry.start <= now_s && now_s < entry.end
        })
    }

    fn board_entry(&self, entry: &AnnouncementEntry, base: &str) -> Value {
        let start = board_time(entry.start, self.timezone_hours);
        let end = board_time(entry.end, self.timezone_hours);
        json!({
            "ann_id": entry.id,
            "title": entry.title,
            "subtitle": entry.subtitle,
            "banner": banner_url(&entry.banner, base),
            "content": "",
            "type_label": entry.kind.label(),
            "tag_label": entry.tag_label,
            "tag_icon": "",
            "login_alert": 0,
            "lang": entry.lang,
            "start_time": start,
            "end_time": end,
            "type": entry.kind.type_id(),
            "remind": 0,
            "alert": 0,
            "tag_start_time": start,
            "tag_end_time": end,
            "remind_ver": 1,
            "has_content": true,
            "extra_remind": 0,
            "tag_icon_hover": "",
        })
    }
}

fn read_content(id: u32, file: &str, static_dir: Option<&Path>) -> Result<String, AnnError> {
    let dir = static_dir.ok_or(AnnError::NoStaticDir(id))?;
    if !is_asset_path(file) {
        return Err(AnnError::BadFileName {
            id,
            file: file.to_owned(),
        });
    }
    let path = dir.join(ASSET_DIR).join(file);
    std::fs::read_to_string(&path).map_err(|source| AnnError::Read {
        id,
        path: path.display().to_string(),
        source,
    })
}

fn banner_url(banner: &str, base: &str) -> String {
    if banner.is_empty() || banner.starts_with("http://") || banner.starts_with("https://") {
        return banner.to_owned();
    }
    format!("{base}{ASSET_ROUTE}/{banner}")
}

/// "YYYY-MM-DD HH:MM:SS" at a fixed hour offset.
pub(crate) fn board_time(unix_s: i64, offset_hours: i8) -> String {
    let local = unix_s.saturating_add(i64::from(offset_hours) * 3600);
    let (days, secs) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    let (year, month, day) = civil_from_days(days);
    let (hour, minute, second) = (secs / 3600, secs % 3600 / 60, secs % 60);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

/// Howard Hinnant's `civil_from_days`: days since 1970-01-01 to a proleptic Gregorian date.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// One or more `[A-Za-z0-9_.-]+` segments, never `.` or `..`.
fn is_asset_path(path: &str) -> bool {
    let segment_ok = |segment: &str| {
        let allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-');
        !segment.is_empty() && segment != "." && segment != ".." && segment.bytes().all(allowed)
    };
    !path.is_empty() && path.split('/').all(segment_ok)
}

fn content_type(path: &str) -> Option<&'static str> {
    let (_, extension) = path.rsplit_once('.')?;
    let kind = match extension.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        _ => return None,
    };
    Some(kind)
}

/// `X-Forwarded-Proto` and `-Host` from a trusted proxy, else `http://` and `Host`.
fn base_url(http: &HttpConfig, peer: SocketAddr, headers: &HeaderMap) -> String {
    if http.trusts(peer.ip())
        && let Some(proto) = last_value(headers, "x-forwarded-proto")
        && matches!(proto, "http" | "https")
        && let Some(host) = last_value(headers, "x-forwarded-host").filter(|host| is_host(host))
    {
        return format!("{proto}://{host}");
    }
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok());
    match host.filter(|host| is_host(host)) {
        Some(host) => format!("http://{host}"),
        None => format!("http://{}", http.listen),
    }
}

/// An appending proxy writes its value after the client's, so only the last one is the proxy's.
fn last_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let line = headers.get_all(name).iter().next_back()?.to_str().ok()?;
    line.rsplit(',').next().map(str::trim)
}

/// A name, IPv4 or bracketed IPv6, with an optional port; nothing that bends the URL.
fn is_host(host: &str) -> bool {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"-._:[]".contains(&byte);
    !host.is_empty() && host.bytes().all(allowed)
}

#[derive(Default, Deserialize)]
pub(crate) struct BoardQuery {
    #[serde(default)]
    lang: String,
}

pub(crate) async fn ann_list(
    State(state): State<SdkState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    query: Result<Query<BoardQuery>, QueryRejection>,
) -> Api<Value> {
    let query = query.map(|Query(query)| query).unwrap_or_default();
    let base = base_url(&state.config.http, peer, &headers);
    let now_s = UnixMillis::now().as_secs().try_into().unwrap_or(i64::MAX);
    Api::ok(state.announcements.board(now_s, &query.lang, &base))
}

pub(crate) async fn ann_content(
    State(state): State<SdkState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    query: Result<Query<BoardQuery>, QueryRejection>,
) -> Api<Value> {
    let query = query.map(|Query(query)| query).unwrap_or_default();
    let base = base_url(&state.config.http, peer, &headers);
    let now_s = UnixMillis::now().as_secs().try_into().unwrap_or(i64::MAX);
    Api::ok(state.announcements.content(now_s, &query.lang, &base))
}

/// `GET PAGE_PATH`.
pub(crate) async fn page() -> Response {
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], PAGE).into_response()
}

/// `GET /announcement/assets/{*path}` from `<static_dir>/announcement/` only.
pub(crate) async fn asset(
    State(state): State<SdkState>,
    UrlPath(path): UrlPath<String>,
) -> Response {
    let (Some(dir), Some(kind)) = (&state.config.static_dir, content_type(&path)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !is_asset_path(&path) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let file: PathBuf = dir.join(ASSET_DIR).join(&path);
    match tokio::fs::read(&file).await {
        Ok(bytes) => ([(header::CONTENT_TYPE, kind)], bytes).into_response(),
        Err(error) => {
            debug!("announcement asset {path}: {error}");
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const BASE: &str = "http://127.0.0.1:8080";

    fn entry(id: u32, kind: AnnKind, start: i64, end: i64) -> EntryConfig {
        EntryConfig {
            id,
            kind,
            title: format!("title {id}"),
            subtitle: String::new(),
            banner: String::new(),
            content_file: None,
            content: format!("<p>{id}</p>"),
            tag_label: String::new(),
            start,
            end,
            lang: String::new(),
        }
    }

    fn board_of(entries: Vec<EntryConfig>) -> Announcements {
        let config = AnnouncementsConfig {
            timezone: 0,
            entry: entries,
        };
        Announcements::load(&config, None).unwrap()
    }

    fn ids(group: &Value) -> Vec<u64> {
        group["list"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["ann_id"].as_u64().unwrap())
            .collect()
    }

    #[test]
    fn board_time_formats_at_the_configured_offset() {
        assert_eq!(board_time(0, 0), "1970-01-01 00:00:00");
        assert_eq!(board_time(1_763_300_000, 0), "2025-11-16 13:33:20");
        assert_eq!(board_time(1_763_300_000, 8), "2025-11-16 21:33:20");
        assert_eq!(board_time(1_763_300_000, -14), "2025-11-15 23:33:20");
        assert_eq!(board_time(951_825_600, 0), "2000-02-29 12:00:00");
    }

    #[test]
    fn the_board_lists_only_entries_live_now_grouped_by_kind() {
        let board = board_of(vec![
            entry(1, AnnKind::System, 100, 200),
            entry(2, AnnKind::Activity, 100, 200),
            entry(3, AnnKind::Activity, 300, 400),
            entry(4, AnnKind::System, 50, 100),
        ]);
        let shown = board.board(150, "en-us", BASE);
        let groups = shown["list"].as_array().unwrap();
        let system = groups.iter().find(|group| group["type_id"] == 2).unwrap();
        let activity = groups.iter().find(|group| group["type_id"] == 1).unwrap();
        assert_eq!(ids(system), [1]);
        assert_eq!(ids(activity), [2]);
        assert_eq!(system["type_label"], "System");
        assert_eq!(shown["total"], 2);
        assert_eq!(shown["type_list"].as_array().unwrap().len(), 2);
        assert_eq!(
            shown["list"][0]["list"][0]["start_time"],
            "1970-01-01 00:01:40"
        );
    }

    #[test]
    fn entries_with_another_lang_are_left_out() {
        let mut japanese = entry(2, AnnKind::System, 0, 200);
        japanese.lang = "ja-jp".into();
        let board = board_of(vec![entry(1, AnnKind::System, 0, 200), japanese]);
        let english = board.board(100, "en-us", BASE);
        assert_eq!(english["total"], 1);
        assert_eq!(board.board(100, "ja-jp", BASE)["total"], 2);
    }

    #[test]
    fn a_banner_file_name_becomes_an_asset_url() {
        let mut file = entry(1, AnnKind::System, 0, 200);
        file.banner = "welcome.jpg".into();
        let mut url = entry(2, AnnKind::System, 0, 200);
        url.banner = "https://cdn.example.com/b.png".into();
        let board = board_of(vec![file, url]);
        let shown = board.board(100, "", BASE);
        let list = &shown["list"][0]["list"];
        assert_eq!(
            list[0]["banner"],
            "http://127.0.0.1:8080/announcement/assets/welcome.jpg"
        );
        assert_eq!(list[1]["banner"], "https://cdn.example.com/b.png");
    }

    #[test]
    fn the_content_body_carries_the_content_file() {
        let dir = std::env::temp_dir().join(format!("open-shen-ann-{}", std::process::id()));
        fs::create_dir_all(dir.join(ASSET_DIR)).unwrap();
        fs::write(dir.join(ASSET_DIR).join("welcome.html"), "<p>hello</p>").unwrap();
        let mut from_file = entry(7, AnnKind::System, 0, 200);
        from_file.content_file = Some("welcome.html".into());
        let config = AnnouncementsConfig {
            timezone: 0,
            entry: vec![from_file],
        };
        let board = Announcements::load(&config, Some(&dir)).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        let content = board.content(100, "", BASE);
        assert_eq!(content["list"][0]["ann_id"], 7);
        assert_eq!(content["list"][0]["content"], "<p>hello</p>");
        assert_eq!(content["total"], 1);
    }

    #[test]
    fn a_duplicate_id_fails_to_load() {
        let config = AnnouncementsConfig {
            timezone: 0,
            entry: vec![
                entry(1, AnnKind::System, 0, 1),
                entry(1, AnnKind::Activity, 0, 1),
            ],
        };
        let error = Announcements::load(&config, None).unwrap_err();
        assert!(matches!(error, AnnError::DuplicateId(1)));
        let backwards = AnnouncementsConfig {
            timezone: 0,
            entry: vec![entry(2, AnnKind::System, 5, 5)],
        };
        assert!(matches!(
            Announcements::load(&backwards, None),
            Err(AnnError::Window(2))
        ));
    }

    #[test]
    fn a_content_file_without_a_static_dir_fails_to_load() {
        let mut from_file = entry(1, AnnKind::System, 0, 1);
        from_file.content_file = Some("a.html".into());
        let config = AnnouncementsConfig {
            timezone: 0,
            entry: vec![from_file],
        };
        let error = Announcements::load(&config, None).unwrap_err();
        assert!(matches!(error, AnnError::NoStaticDir(1)));
    }

    #[test]
    fn the_asset_route_refuses_dot_dot_and_unknown_extensions() {
        assert!(is_asset_path("welcome.jpg"));
        assert!(is_asset_path("banners/2025/a-b_c.png"));
        assert!(!is_asset_path("../secret.png"));
        assert!(!is_asset_path("a/../b.png"));
        assert!(!is_asset_path("a//b.png"));
        assert!(!is_asset_path(""));
        assert!(!is_asset_path("a b.png"));
        assert_eq!(content_type("a.JPG"), Some("image/jpeg"));
        assert_eq!(content_type("a.html"), Some("text/html; charset=utf-8"));
        assert_eq!(content_type("a.exe"), None);
        assert_eq!(content_type("noext"), None);
    }
}
