//! Shows its config text as a server announcement to each player whose scene finished loading.

use std::sync::OnceLock;

use open_shen_plugin_proto::Message as _;
use open_shen_plugin_proto::game::{AnnounceData, ServerAnnounceNotify};
use open_shen_plugin_sdk::prelude::*;

const ANNOUNCE: &str = "server_announce_notify";
const SHOWN_SECS: u32 = 60;
const ANNOUNCE_CONFIG_ID: u32 = 1;
const CENTER_SYSTEM_FREQUENCY: u32 = 1;
const MS_PER_SEC: u64 = 1000;

static TEXT: OnceLock<String> = OnceLock::new();

struct Announcer;

impl Plugin for Announcer {
    fn init(cx: &Init) -> Result<(), String> {
        let _ = TEXT.set(cx.config().trim().to_owned());
        cx.listen(EventKind::SceneEnterDone, Mode::Sync)?;
        Ok(())
    }

    fn on_event(event: Event) {
        if let Event::SceneEnterDone(scene) = event {
            announce(scene.uid);
        }
    }
}

fn announce(uid: u32) {
    let Some(kind) = packets::kind_of(ANNOUNCE) else {
        host::log(LogLevel::Warn, "this server has no announcement message");
        return;
    };

    let now = u32::try_from(host::now_ms() / MS_PER_SEC).unwrap_or(u32::MAX);
    let text = TEXT.get().map_or("", String::as_str);
    let body = announce_notify(text, now, now.saturating_add(SHOWN_SECS));
    if let Err(error) = packets::send_to_client(&PacketTarget::Player(uid), kind, &body) {
        host::log(
            LogLevel::Warn,
            &format!("no announcement for {uid}: {error:?}"),
        );
    }
}

fn announce_notify(text: &str, begin: u32, end: u32) -> Vec<u8> {
    let data = AnnounceData {
        center_system_text: text.to_owned(),
        begin_time: begin,
        center_system_frequency: CENTER_SYSTEM_FREQUENCY,
        config_id: ANNOUNCE_CONFIG_ID,
        end_time: end,
        ..AnnounceData::default()
    };
    let notify = ServerAnnounceNotify {
        announce_data_list: vec![data],
        ..ServerAnnounceNotify::default()
    };

    notify.encode_to_vec()
}

export_plugin!(Announcer);
