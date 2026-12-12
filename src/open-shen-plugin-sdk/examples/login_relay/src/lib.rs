//! On the gate, tells every game of each login; the game greets the player with the gate's id.

use std::cell::RefCell;
use std::collections::BTreeSet;

use open_shen_plugin_sdk::host::LocalTarget;
use open_shen_plugin_sdk::prelude::*;

const SELF: &str = "login_relay";
const LOGIN: &str = "login";
const GREET: &str = "greet";

thread_local! {
    /// The game's worlds as `(owner uid, world)`: an owner's big world and home both count.
    static WORLDS: RefCell<BTreeSet<(u32, u64)>> = RefCell::new(BTreeSet::new());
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
                WORLDS.with_borrow_mut(|worlds| worlds.insert((started.owner, started.world)));
            }
            Event::WorldStopped(stopped) => {
                WORLDS.with_borrow_mut(|worlds| worlds.remove(&(stopped.owner, stopped.world)));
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

/// Hands the login to each world the player owns here; other games hold none.
fn relay(uid: u32, gate: u32) {
    let owned: Vec<u64> = WORLDS.with_borrow(|worlds| {
        let owned = worlds.range((uid, 0)..=(uid, u64::MAX));
        owned.map(|&(_, world)| world).collect()
    });

    let payload = [uid.to_le_bytes(), gate.to_le_bytes()].concat();
    for world in owned {
        if let Err(error) = host::post_local(LocalTarget::World(world), GREET, &payload) {
            host::log(LogLevel::Warn, &format!("no greeting for {uid}: {error:?}"));
        }
    }
}

/// Only the world the player is in greets them.
fn greet(uid: u32, gate: u32) {
    let line = format!("Logged in through gate {gate}.");
    match game::send_system_message(uid, &line) {
        Ok(()) | Err(HostError::NotFound) => {}
        Err(error) => host::log(LogLevel::Warn, &format!("no greeting for {uid}: {error:?}")),
    }
}

/// The little-endian `u32` at word `index` of `payload`.
fn word(payload: &[u8], index: usize) -> Option<u32> {
    let bytes = payload.get(index * 4..(index + 1) * 4)?;

    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

export_plugin!(LoginRelay);
