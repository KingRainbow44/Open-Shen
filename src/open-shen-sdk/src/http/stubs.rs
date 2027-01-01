use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::Arc;

use axum::routing::MethodFilter;
use serde_json::Value;
use tracing::warn;

use crate::config::{Registration, SdkConfig};

/// Filled per request with the caller's country.
pub(crate) const COUNTRY: &str = "{{country_code}}";
/// Filled once at load from `client_registration`.
const DISABLE_REGIST: &str = "{{disable_regist}}";
/// Filled once at start with `price_tier::tier_list`'s array.
const PRICE_TIERS: &str = "{{price_tiers}}";

const GET: MethodFilter = MethodFilter::GET;
const POST: MethodFilter = MethodFilter::POST;
const ANY: MethodFilter = MethodFilter::GET.or(MethodFilter::POST);

/// A canned body, `name` is its file under `static/stubs/` and an override's file name.
pub(crate) struct Stub {
    pub name: &'static str,
    pub body: &'static str,
    pub methods: MethodFilter,
    pub paths: &'static [&'static str],
    pub prefixed: bool,
}

macro_rules! stub {
    ($name:literal, $methods:expr, $prefixed:expr, [$($path:literal),+ $(,)?]) => {
        Stub {
            name: $name,
            body: include_str!(concat!("../../static/stubs/", $name, ".json")),
            methods: $methods,
            paths: &[$($path),+],
            prefixed: $prefixed,
        }
    };
}

pub(crate) const STUBS: &[Stub] = &[
    stub!(
        "passport_get_config",
        ANY,
        true,
        ["/account/ma-passport/api/getConfig"]
    ),
    stub!(
        "passport_logout",
        POST,
        true,
        ["/account/ma-passport/api/logout"]
    ),
    stub!(
        "passport_switch_status",
        GET,
        true,
        ["/account/ma-passport/api/getSwitchStatus"]
    ),
    stub!(
        "shield_load_config",
        ANY,
        true,
        ["/mdk/shield/api/loadConfig"]
    ),
    stub!(
        "granter_before_verify",
        ANY,
        true,
        ["/combo/granter/login/beforeVerify"]
    ),
    stub!(
        "granter_get_config",
        ANY,
        true,
        ["/combo/granter/api/getConfig"]
    ),
    stub!(
        "granter_compare_protocol",
        ANY,
        true,
        [
            "/combo/granter/api/compareProtocolVersion",
            "/combo/granter/api/getProtocol",
        ]
    ),
    stub!(
        "combo_box_sdk",
        GET,
        true,
        ["/combo/box/api/config/sdk/combo"]
    ),
    stub!(
        "combo_box_precache",
        GET,
        true,
        ["/combo/box/api/config/sw/precache"]
    ),
    stub!(
        "combo_box_sdk_cn",
        GET,
        true,
        ["/combo/box/api/config/porte-cn/porte"]
    ),
    stub!("guard_ping", ANY, true, ["/combo/guard/api/ping"]),
    stub!("guard_ping2", ANY, true, ["/combo/guard/api/ping2"]),
    stub!(
        "granter_get_font",
        GET,
        true,
        ["/combo/granter/api/getFont"]
    ),
    stub!("red_dot_list", POST, true, ["/combo/red_dot/list"]),
    stub!(
        "postman",
        POST,
        true,
        [
            "/combo/postman/device/setUserTags",
            "/combo/postman/device/setAlias",
        ]
    ),
    stub!(
        "agreement_infos",
        GET,
        true,
        ["/mdk/agreement/api/getAgreementInfos"]
    ),
    stub!(
        "agreement_operate",
        POST,
        true,
        ["/mdk/agreement/api/operateAgreement"]
    ),
    stub!(
        "price_tier",
        ANY,
        true,
        [
            "/mdk/shopwindow/shopwindow/listPriceTier",
            "/mdk/shopwindow/shopwindow/listPriceTierV2",
        ]
    ),
    stub!(
        "abtest_experiments",
        POST,
        false,
        ["/data_abtest_api/config/experiment/list"]
    ),
    stub!("device_ext_list", GET, false, ["/device-fp/api/getExtList"]),
    stub!("risky_check", POST, false, ["/account/risky/api/check"]),
    stub!(
        "alert_ann",
        GET,
        false,
        [
            "/common/hk4e_global/announcement/api/getAlertAnn",
            "/common/hk4e_cn/announcement/api/getAlertAnn",
            "/common/hk4eugc_global/announcement/api/getAlertAnn",
        ]
    ),
    stub!(
        "alert_pic",
        GET,
        false,
        [
            "/common/hk4e_global/announcement/api/getAlertPic",
            "/common/hk4e_cn/announcement/api/getAlertPic",
        ]
    ),
    stub!(
        "log_sink",
        POST,
        false,
        [
            "/log/sdk/upload",
            "/loginsdk/dataUpload",
            "/sdk/dataUpload",
            "/crash/dataUpload",
            "/apm/dataUpload",
            "/h5/upload",
            "/common/h5log/log/batch",
            "/log",
        ]
    ),
    stub!("perf_verify", GET, false, ["/perf/config/verify"]),
    stub!("status_server", ANY, true, ["/status/server"]),
    stub!(
        "device_newer",
        ANY,
        true,
        ["/account/device/api/listNewerDevices"]
    ),
];

#[derive(Debug, thiserror::Error)]
pub enum StubError {
    #[error("cannot read {path}: {source}")]
    Read { path: String, source: io::Error },
    #[error("{0} is not JSON once its placeholders are filled")]
    NotJson(String),
    #[error("{file} dropped the {placeholder} placeholder")]
    Placeholder {
        file: String,
        placeholder: &'static str,
    },
}

/// `sdk.registration`, but open whenever `frontend_url` takes the client's register link.
pub(crate) fn client_registration(config: &SdkConfig) -> Registration {
    let frontend_url = config
        .frontend
        .as_ref()
        .and_then(|frontend| frontend.frontend_url.as_ref());
    match frontend_url {
        Some(_) => Registration::Open,
        None => config.registration,
    }
}

/// Every stub body after the override pass, `{{disable_regist}}` and `{{price_tiers}}` filled.
#[derive(Debug)]
pub struct StubSet {
    bodies: HashMap<&'static str, Arc<str>>,
}

impl StubSet {
    /// A file `<static_dir>/<name>.json` replaces the compiled-in body of that name.
    pub fn load(
        static_dir: Option<&Path>,
        registration: Registration,
        price_tiers: &Value,
    ) -> Result<Self, StubError> {
        let price_tiers = price_tiers.to_string();
        let disable_regist = match registration {
            Registration::Closed => "true",
            Registration::Open => "false",
        };

        // A quote in the check value fails a quoted placeholder even when the real list is `[]`.
        let fills = [
            (COUNTRY, "US"),
            (DISABLE_REGIST, disable_regist),
            (PRICE_TIERS, r#"[""]"#),
        ];

        let mut bodies = HashMap::new();
        for stub in STUBS {
            let body = match static_dir {
                Some(dir) => read_override(dir, stub, &fills)?,
                None => None,
            };
            let body = body
                .as_deref()
                .unwrap_or(stub.body)
                .replace(DISABLE_REGIST, disable_regist)
                .replace(PRICE_TIERS, &price_tiers);
            bodies.insert(stub.name, Arc::from(body));
        }

        if let Some(dir) = static_dir {
            warn_unmatched(dir)?;
        }

        Ok(Self { bodies })
    }

    /// `name` is one of `STUBS`.
    pub(crate) fn body(&self, name: &str) -> Arc<str> {
        self.bodies
            .get(name)
            .cloned()
            .expect("every stub name has a body")
    }
}

/// The override for `stub`, checked to keep its placeholders and to parse once `fills` fill them.
fn read_override(
    dir: &Path,
    stub: &Stub,
    fills: &[(&'static str, &str)],
) -> Result<Option<String>, StubError> {
    let path = dir.join(format!("{}.json", stub.name));
    let file = path.display().to_string();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(StubError::Read { path: file, source }),
    };

    let mut filled = text.clone();
    for &(placeholder, value) in fills {
        if stub.body.contains(placeholder) && !text.contains(placeholder) {
            return Err(StubError::Placeholder { file, placeholder });
        }
        filled = filled.replace(placeholder, value);
    }

    if serde_json::from_str::<serde_json::Value>(&filled).is_err() {
        return Err(StubError::NotJson(file));
    }

    Ok(Some(text))
}

fn warn_unmatched(dir: &Path) -> Result<(), StubError> {
    let read_error = |source| StubError::Read { path: dir.display().to_string(), source };
    for entry in std::fs::read_dir(dir).map_err(read_error)? {
        let path = entry.map_err(read_error)?.path();
        let Some(stem) = path
            .extension()
            .filter(|extension| *extension == "json")
            .and_then(|_| path.file_stem())
        else {
            continue;
        };

        if !STUBS.iter().any(|stub| stem == stub.name) {
            warn!("{} matches no stub, so it is ignored", path.display());
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    struct ScratchDir(PathBuf);

    impl ScratchDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("open-shen-stubs-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, file: &str, text: &str) {
            fs::write(self.0.join(file), text).unwrap();
        }
    }

    impl Drop for ScratchDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn no_tiers() -> Value {
        Value::Array(Vec::new())
    }

    fn filled(body: &str) -> serde_json::Value {
        let body = body.replace(COUNTRY, "US");
        serde_json::from_str(&body).unwrap()
    }

    #[test]
    fn every_stub_body_is_valid_json_after_placeholder_replacement() {
        let set = StubSet::load(None, Registration::Closed, &no_tiers()).unwrap();
        for stub in STUBS {
            let body = filled(&set.body(stub.name));
            assert!(body.is_object(), "{}", stub.name);
        }
    }

    #[test]
    fn no_two_stubs_share_a_name() {
        let mut names: Vec<_> = STUBS.iter().map(|stub| stub.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), STUBS.len());
    }

    #[test]
    fn load_config_reflects_the_registration_switch() {
        let closed = StubSet::load(None, Registration::Closed, &no_tiers()).unwrap();
        let open = StubSet::load(None, Registration::Open, &no_tiers()).unwrap();
        let closed = filled(&closed.body("shield_load_config"));
        let open = filled(&open.body("shield_load_config"));
        assert_eq!(closed["data"]["disable_regist"], true);
        assert_eq!(open["data"]["disable_regist"], false);
    }

    #[test]
    fn the_login_panel_offers_google_x_and_facebook_but_not_apple() {
        let set = StubSet::load(None, Registration::Closed, &no_tiers()).unwrap();
        let switches = filled(&set.body("passport_switch_status"));
        let switches = &switches["data"]["switch_status_map"];
        for (switch, enabled) in [
            ("google_login", true),
            ("twitter_login", true),
            ("facebook_login", true),
            ("apple_login", false),
        ] {
            assert_eq!(switches[switch]["enabled"], enabled, "{switch}");
        }

        let shield = filled(&set.body("shield_load_config"));
        assert_eq!(
            shield["data"]["thirdparty"],
            serde_json::json!(["gl", "tw", "fb"])
        );
    }

    #[test]
    fn a_third_party_login_returns_to_title_on_its_session_token() {
        let set = StubSet::load(None, Registration::Closed, &no_tiers()).unwrap();
        let shield = filled(&set.body("shield_load_config"));
        let configs = &shield["data"]["thirdparty_login_configs"];
        for kind in ["gl", "tw", "fb", "dc"] {
            assert_eq!(configs[kind]["token_type"], "TK_GAME_TOKEN", "{kind}");
            assert_eq!(configs[kind]["game_token_expires_in"], 2_592_000, "{kind}");
        }
    }

    #[test]
    fn the_price_tier_body_carries_the_tiers_it_is_given() {
        let tiers = serde_json::json!([{ "tier_id": "Tier_5" }]);
        let set = StubSet::load(None, Registration::Closed, &tiers).unwrap();
        let body = filled(&set.body("price_tier"));
        assert_eq!(body["data"]["tiers"], tiers);
        assert_eq!(body["data"]["suggest_currency"], "USD");
    }

    #[test]
    fn an_override_file_replaces_its_stub() {
        let dir = ScratchDir::new("replace");
        dir.write(
            "guard_ping.json",
            r#"{"retcode":0,"message":"OK","data":{"stop":true}}"#,
        );
        let set = StubSet::load(Some(&dir.0), Registration::Closed, &no_tiers()).unwrap();
        assert_eq!(filled(&set.body("guard_ping"))["data"]["stop"], true);
        assert_eq!(filled(&set.body("guard_ping2"))["data"]["interval"], 300);
    }

    #[test]
    fn an_override_that_is_not_json_fails_to_load() {
        let dir = ScratchDir::new("not-json");
        dir.write("guard_ping.json", "{ nope");
        let error = StubSet::load(Some(&dir.0), Registration::Closed, &no_tiers()).unwrap_err();
        assert!(matches!(error, StubError::NotJson(file) if file.ends_with("guard_ping.json")));
    }

    #[test]
    fn an_override_quoting_the_price_tiers_fails_to_load() {
        let dir = ScratchDir::new("quoted-tiers");
        dir.write(
            "price_tier.json",
            r#"{"retcode":0,"data":{"tiers":"{{price_tiers}}"}}"#,
        );
        for tiers in [
            serde_json::json!([{ "tier_id": "Tier_5" }]),
            serde_json::json!([]),
        ] {
            let error = StubSet::load(Some(&dir.0), Registration::Closed, &tiers).unwrap_err();
            assert!(matches!(error, StubError::NotJson(file) if file.ends_with("price_tier.json")));
        }
    }

    #[test]
    fn an_override_missing_a_placeholder_fails_to_load() {
        let dir = ScratchDir::new("placeholder");
        dir.write(
            "shield_load_config.json",
            r#"{"retcode":0,"data":{"disable_regist":true}}"#,
        );
        let error = StubSet::load(Some(&dir.0), Registration::Closed, &no_tiers()).unwrap_err();
        assert!(matches!(
            error,
            StubError::Placeholder { placeholder: DISABLE_REGIST, .. }
        ));
    }

    #[test]
    fn an_override_file_matching_no_stub_is_ignored() {
        let dir = ScratchDir::new("ignored");
        dir.write("nothing_like_it.json", "not even json");
        dir.write("register.html", "<p>page</p>");
        assert!(StubSet::load(Some(&dir.0), Registration::Closed, &no_tiers()).is_ok());
    }

    #[test]
    fn a_missing_static_dir_fails_to_load() {
        let missing = Path::new("does/not/exist");
        let error = StubSet::load(Some(missing), Registration::Closed, &no_tiers()).unwrap_err();
        assert!(matches!(error, StubError::Read { .. }));
    }
}
