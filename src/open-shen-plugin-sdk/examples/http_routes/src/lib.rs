//! Serves `/plugins/<id>/hooks`: `now` at once, `later` from a timer, `never` not at all.

use open_shen_plugin_sdk::http::{self, HttpReply, HttpRequest, HttpResponse};
use open_shen_plugin_sdk::host::TimerRepeat;
use open_shen_plugin_sdk::prelude::*;

const OK: u16 = 200;
const LATER_MS: u64 = 1;

struct HttpRoutes;

impl Plugin for HttpRoutes {
    fn init(_cx: &Init) -> Result<(), String> {
        http::route("/hooks/").map_err(|error| format!("{error:?}"))
    }

    fn on_http(request: HttpRequest) -> HttpReply {
        match request.path.as_str() {
            "/hooks/later" => {
                let _ = host::set_timer(LATER_MS, TimerRepeat::Once, request.id);
                HttpReply::Pending
            }
            "/hooks/never" => HttpReply::Pending,
            _ => HttpReply::Response(answer(&format!("{} {}", request.method, request.path))),
        }
    }

    fn on_timer(_id: u64, request: u64) {
        let _ = http::respond(request, &answer("later"));
    }
}

fn answer(body: &str) -> HttpResponse {
    HttpResponse {
        status: OK,
        headers: vec![("content-type".into(), "text/plain".into())],
        body: body.as_bytes().to_vec(),
    }
}

export_plugin!(HttpRoutes);
