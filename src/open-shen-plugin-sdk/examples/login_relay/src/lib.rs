//! On the gate, tells every game of each login; the game greets the player with the gate's id.

use std::cell::RefCell;
use std::collections::HashMap;

use open_shen_plugin_sdk::host::LocalTarget;
use open_shen_plugin_sdk::prelude::*;

const SELF: &str = "login_relay";
const LOGIN: &str = "login";
const GREET: &str = "greet";

thread_local! {
    /// The game's own worlds by owner uid, kept by the service instance.
    static WORLDS: RefCell<HashMap<u32, u64>> = RefCell::new(HashMap::new());
}

struct LoginRelay;

impl Plugin for LoginRelay {
    fn init(cx: &Init) -> Result<(), String> {
        match cx.context().service {
            ServiceKind::Gate => cx.listen(EventKind::SessionLoggedIn, Mode::Deferred)?,
            _ => {
                cx.listen(EventKind::WorldStarted, Mode::Deferred)?;
                cx.listen(EventKind::WorldStopped, Mode::Deferred)?;
            }
        }
        Ok(())
    }

    fn on_event(event: Event) {
        match event {
            Event::SessionLoggedIn(login) => {
                let uid = login.uid.to_le_bytes();
                let sent = messages::send(SELF, Target::Every(ServiceKind::Game), LOGIN, &uid);
                if let Err(error) = sent {
                    host::log(
                        LogLevel::Warn,
                        &format!("login of {} not relayed: {error:?}", login.uid),
                    );
                }
            }
            Event::WorldStarted(started) => {
                WORLDS.with_borrow_mut(|worlds| worlds.insert(started.owner, started.world));
            }
            Event::WorldStopped(stopped) => {
                WORLDS.with_borrow_mut(|worlds| worlds.remove(&stopped.owner));
            }
            _ => {}
        }
    }

    fn on_message(message: Message) {
        let Some(uid) = word(&message.payload, 0) else {
            return;
        };

        match (message.channel.as_str(), word(&message.payload, 1)) {
            (LOGIN, _) => relay(uid, message.sender.server_id),
            (GREET, Some(gate)) => greet(uid, gate),
            _ => {}
        }
    }
}

/// Hands the login to the world the player owns here; other games hold no such world.
fn relay(uid: u32, gate: u32) {
    let Some(world) = WORLDS.with_borrow(|worlds| worlds.get(&uid).copied()) else {
        return;
    };

    let payload = [uid.to_le_bytes(), gate.to_le_bytes()].concat();
    if let Err(error) = host::post_local(LocalTarget::World(world), GREET, &payload) {
        host::log(LogLevel::Warn, &format!("no greeting for {uid}: {error:?}"));
    }
}

fn greet(uid: u32, gate: u32) {
    let line = format!("Logged in through gate {gate}.");
    if let Err(error) = game::send_system_message(uid, &line) {
        host::log(LogLevel::Warn, &format!("no greeting for {uid}: {error:?}"));
    }
}

/// The little-endian `u32` at word `index` of `payload`.
fn word(payload: &[u8], index: usize) -> Option<u32> {
    let bytes = payload.get(index * 4..(index + 1) * 4)?;

    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

export_plugin!(LoginRelay);
