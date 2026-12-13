//! Plugin routes on sdk's HTTP server: `http.route`, `http.respond` and the call per request.

use std::sync::Arc;
use std::time::Duration;

use open_shen_transport::ServiceKind;
use tokio::sync::oneshot;

use crate::host::PluginHost;
use crate::instance::state::InstanceState;
use crate::plugin::LoadedPlugin;
use crate::wit::http::{self, HttpReply, HttpRequest, HttpResponse};
use crate::wit::types::HostError;

pub(crate) const HTTP_ROUTE: &str = "http.route";
/// How long sdk waits for a plugin's answer before it answers 504 itself.
pub const HTTP_TIMEOUT: Duration = Duration::from_secs(30);
/// sdk answers 413 to a bigger request body without asking the plugin.
pub const MAX_REQUEST_BODY: usize = 1024 * 1024;
pub const MAX_RESPONSE_BODY: usize = 4 * 1024 * 1024;
const MAX_ROUTES: usize = 16;
const MAX_PREFIX_BYTES: usize = 128;

/// Why a request got no answer from its plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum HttpError {
    #[error("no plugin route serves this path")]
    NotFound,
    #[error("the plugin is stopped or faulted")]
    Unavailable,
    #[error("the plugin did not answer in time")]
    Timeout,
    #[error("the plugin's response body is too large")]
    TooLarge,
}

impl http::Host for InstanceState {
    fn route(&mut self, prefix: String) -> Result<(), HostError> {
        self.registering()?;
        self.require(HTTP_ROUTE)?;
        if self.plugin().identity().kind != ServiceKind::Sdk {
            return Err(HostError::Unavailable(
                "http routes, which only sdk serves".into(),
            ));
        }
        let prefix = route_prefix(&prefix)?;

        let mut registrations = self.code().registrations_mut();
        if registrations.routes().len() >= MAX_ROUTES {
            return Err(HostError::LimitReached("http routes".into()));
        }
        registrations.add_route(prefix);

        Ok(())
    }

    fn respond(&mut self, request_id: u64, response: HttpResponse) -> Result<(), HostError> {
        self.mutate()?;
        if response.body.len() > MAX_RESPONSE_BODY {
            return Err(HostError::LimitReached("http response body".into()));
        }
        let answer = self
            .plugin()
            .answer_http(request_id)
            .ok_or(HostError::NotFound)?;
        let _ = answer.send(response);

        Ok(())
    }
}

/// `prefix` without its slashes, refused when it could climb out of the plugin's path.
fn route_prefix(prefix: &str) -> Result<String, HostError> {
    let trimmed = prefix.trim_matches('/');
    let unsafe_segment = trimmed
        .split('/')
        .any(|segment| matches!(segment, "." | ".."));
    let bad_char = trimmed
        .chars()
        .any(|char| matches!(char, '?' | '#' | '%') || char.is_whitespace() || char.is_control());
    if prefix.len() > MAX_PREFIX_BYTES || unsafe_segment || bad_char {
        return Err(HostError::InvalidArgument(format!(
            "route prefix {prefix:?}: at most {MAX_PREFIX_BYTES} bytes of plain path segments"
        )));
    }

    Ok(trimmed.to_owned())
}

impl PluginHost {
    /// Hands `request` to plugin `plugin`'s service instance and waits up to `HTTP_TIMEOUT`.
    ///
    /// `request.path` is the path below `/plugins/<id>`; its `id` is set here.
    pub async fn http(
        &self,
        plugin: &str,
        request: HttpRequest,
    ) -> Result<HttpResponse, HttpError> {
        self.http_within(plugin, request, HTTP_TIMEOUT).await
    }

    pub(crate) async fn http_within(
        &self,
        plugin: &str,
        mut request: HttpRequest,
        wait: Duration,
    ) -> Result<HttpResponse, HttpError> {
        let plugin = self
            .plugins
            .iter()
            .find(|loaded| loaded.id().as_str() == plugin)
            .filter(|loaded| loaded.with_registrations(|routes| routes.serves(&request.path)))
            .ok_or(HttpError::NotFound)?;
        if plugin.is_disabled() {
            return Err(HttpError::Unavailable);
        }

        let (answer, answered) = oneshot::channel();
        let id = plugin.await_http(answer);
        request.id = id;
        let owner = Arc::clone(plugin);
        let queued = plugin.run_on_service(move |instance| {
            let replied = instance.on_http(&request);
            settle(&owner, id, replied.ok());
        });
        if queued.is_err() {
            plugin.answer_http(id);
            return Err(HttpError::Unavailable);
        }

        let response = match tokio::time::timeout(wait, answered).await {
            Ok(Ok(response)) => response,
            Ok(Err(_)) => return Err(HttpError::Unavailable),
            Err(_) => {
                plugin.answer_http(id);
                return Err(HttpError::Timeout);
            }
        };
        if response.body.len() > MAX_RESPONSE_BODY {
            return Err(HttpError::TooLarge);
        }

        Ok(response)
    }
}

/// An answer in `on-http` goes out now; a fault drops the slot, so the caller sees it stopped.
fn settle(plugin: &LoadedPlugin, id: u64, replied: Option<HttpReply>) {
    match replied {
        Some(HttpReply::Pending) => {}
        Some(HttpReply::Response(response)) => {
            if let Some(answer) = plugin.answer_http(id) {
                let _ = answer.send(response);
            }
        }
        None => {
            plugin.answer_http(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::{Identity, Scope, ServerId};

    use super::*;
    use crate::plugin::registrations::Registrations;
    use crate::testing::{TestPlugins, clock, plugin};

    const ID: &str = "http_routes";

    fn manifest(service: &str) -> String {
        format!(
            "id = \"{ID}\"\nversion = \"1.0.0\"\napi = \"0.1\"\nservices = [\"{service}\"]\n\
             requires = [\"{HTTP_ROUTE}\"]\n"
        )
    }

    fn sdk(test: &str) -> (TestPlugins, PluginHost) {
        let mut plugins = TestPlugins::new(test);
        plugins.add_with(ID, ID, &manifest("sdk"), HTTP_ROUTE);
        let server = ServerId::new(1).unwrap();
        let identity = Identity::new(Scope::Global, ServiceKind::Sdk, server).unwrap();
        let host = PluginHost::new(&plugins.config, &identity, clock(), &[]);
        assert!(host.failed().is_empty(), "{:?}", host.failed());

        (plugins, host)
    }

    fn get(path: &str) -> HttpRequest {
        HttpRequest {
            id: 0,
            method: "GET".into(),
            path: path.into(),
            query: String::new(),
            headers: Vec::new(),
            body: Vec::new(),
            address: "127.0.0.1".into(),
        }
    }

    #[tokio::test]
    async fn a_route_answers_at_once_or_later_through_respond() {
        let (_plugins, host) = sdk("http-answers");

        let now = host.http(ID, get("/hooks/now")).await.unwrap();
        let later = host.http(ID, get("/hooks/later")).await.unwrap();

        assert_eq!(now.status, 200);
        assert_eq!(now.body, b"GET /hooks/now");
        assert_eq!(later.body, b"later");
    }

    #[tokio::test]
    async fn a_request_nobody_answers_times_out_and_drops_its_slot() {
        let (_plugins, host) = sdk("http-timeout");
        let wait = Duration::from_millis(50);

        let answered = host.http_within(ID, get("/hooks/never"), wait).await;

        assert!(matches!(answered, Err(HttpError::Timeout)));
        assert!(plugin(&host, ID).answer_http(1).is_none());
    }

    #[tokio::test]
    async fn a_path_no_route_covers_is_not_found() {
        let (_plugins, host) = sdk("http-not-found");

        let elsewhere = host.http(ID, get("/other")).await;
        let nobody = host.http("absent", get("/hooks/now")).await;

        assert!(matches!(elsewhere, Err(HttpError::NotFound)));
        assert!(matches!(nobody, Err(HttpError::NotFound)));
    }

    #[test]
    fn a_route_off_sdk_fails_the_load() {
        let mut plugins = TestPlugins::new("http-off-sdk");
        plugins.add_with(ID, ID, &manifest("game"), HTTP_ROUTE);

        let host = plugins.host();

        assert_eq!(host.failed().len(), 1);
    }

    fn serving(prefixes: &[&str]) -> Registrations {
        let mut registrations = Registrations::default();
        for prefix in prefixes {
            registrations.add_route(route_prefix(prefix).unwrap());
        }

        registrations
    }

    #[test]
    fn a_route_serves_its_prefix_and_what_sits_below_it() {
        let routes = serving(&["/hooks/"]);

        assert!(routes.serves("/hooks"));
        assert!(routes.serves("/hooks/github"));
        assert!(!routes.serves("/hooksmith"));
        assert!(!routes.serves("/other"));
        assert!(serving(&["/"]).serves("/anything/at/all"));
    }

    #[test]
    fn a_prefix_that_could_leave_the_plugins_path_is_refused() {
        for bad in ["../admin", "a/./b", "a?b", "a b", "%2e%2e"] {
            assert!(route_prefix(bad).is_err(), "{bad}");
        }
        assert!(route_prefix(&"a".repeat(MAX_PREFIX_BYTES + 1)).is_err());
    }
}
