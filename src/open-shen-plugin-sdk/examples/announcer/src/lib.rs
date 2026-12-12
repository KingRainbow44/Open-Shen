//! Shows its config text as a server announcement to each player whose scene finished loading.

use std::sync::OnceLock;

use open_shen_plugin_sdk::prelude::*;

const ANNOUNCE: &str = "server_announce_notify";
const SHOWN_SECS: u32 = 60;
const ANNOUNCE_CONFIG_ID: u32 = 1;
const CENTER_SYSTEM_FREQUENCY: u32 = 1;
const MS_PER_SEC: u64 = 1000;

/// Keep in sync with `ServerAnnounceNotify` and `AnnounceData` in the base schema.
const ANNOUNCE_DATA_LIST: u32 = 1;
const CENTER_SYSTEM_TEXT_FIELD: u32 = 2;
const BEGIN_TIME_FIELD: u32 = 4;
const CENTER_SYSTEM_FREQUENCY_FIELD: u32 = 6;
const CONFIG_ID_FIELD: u32 = 8;
const END_TIME_FIELD: u32 = 9;

const VARINT: u32 = 0;
const LENGTH_DELIMITED: u32 = 2;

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

/// One `AnnounceData` in a `ServerAnnounceNotify`, encoded by hand.
fn announce_notify(text: &str, begin: u32, end: u32) -> Vec<u8> {
    let mut data = Vec::new();
    put_bytes(&mut data, CENTER_SYSTEM_TEXT_FIELD, text.as_bytes());
    put_varint_field(&mut data, BEGIN_TIME_FIELD, begin);
    put_varint_field(&mut data, CENTER_SYSTEM_FREQUENCY_FIELD, CENTER_SYSTEM_FREQUENCY);
    put_varint_field(&mut data, CONFIG_ID_FIELD, ANNOUNCE_CONFIG_ID);
    put_varint_field(&mut data, END_TIME_FIELD, end);

    let mut notify = Vec::new();
    put_bytes(&mut notify, ANNOUNCE_DATA_LIST, &data);

    notify
}

fn put_varint_field(out: &mut Vec<u8>, field: u32, value: u32) {
    put_varint(out, u64::from(field << 3 | VARINT));
    put_varint(out, u64::from(value));
}

fn put_bytes(out: &mut Vec<u8>, field: u32, bytes: &[u8]) {
    put_varint(out, u64::from(field << 3 | LENGTH_DELIMITED));
    put_varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }

    out.push(value as u8);
}

export_plugin!(Announcer);
