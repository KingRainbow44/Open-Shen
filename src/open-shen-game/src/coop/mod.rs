//! Co-op: applying to and joining another player's world, leaving it, and its dissolve.

mod admit;
mod apply;
mod availability;
mod chat;
mod home;
#[cfg(all(feature = "world-home", feature = "feature-home"))]
mod home_apply;
#[cfg(all(feature = "world-home", feature = "feature-home"))]
pub(crate) mod home_entry;
#[cfg(all(feature = "world-home", feature = "feature-home"))]
pub(crate) mod home_save;
pub(crate) mod judge;
mod leave;
mod matchjoin;
mod search;
mod service;
#[cfg(test)]
pub(crate) mod testing;
mod world_chat;

use std::time::Duration;

use open_shen_ecs::prelude::{Event, PLUGIN_API, Plugin, Registrar, Resource};
use open_shen_proto::Packet;
use open_shen_transport::proto::{TransferTarget, transfer_target};
use open_shen_transport::tunnel::{ClientSeq, OutFrame, OutboundBatch};
use open_shen_types::Uid;
use tracing::debug;

pub(crate) use admit::{Admission, admit, arrived, arrived_home, has_pre_entered, rejoin};
pub(crate) use home::{announced_homes, on_conflicting_homes, on_home_save_event};
pub(crate) use leave::{dissolve, left};
pub use matchjoin::{pre_approve, set_world_mp_mode};
pub use service::{CoopService, start};

use crate::config::CoopSection;
use crate::runtime::WorldCx;

/// The tunnel's `TransferTarget` oneof, as the game passes it around.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A host's big world, or one's own when the uid is the player's.
    Player(Uid),
    Home(Uid),
}

impl Target {
    pub(crate) fn from_proto(target: &TransferTarget) -> Option<Self> {
        match target.target.as_ref()? {
            transfer_target::Target::PlayerUid(uid) => Some(Self::Player(Uid(*uid))),
            transfer_target::Target::HomeOwnerUid(owner) => Some(Self::Home(Uid(*owner))),
        }
    }

    pub(crate) fn to_proto(self) -> TransferTarget {
        let target = match self {
            Self::Player(uid) => transfer_target::Target::PlayerUid(uid.0),
            Self::Home(owner) => transfer_target::Target::HomeOwnerUid(owner.0),
        };
        TransferTarget {
            target: Some(target),
            ..TransferTarget::default()
        }
    }
}

/// `[game.coop]`, inserted into every world by the preset.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoopTimes {
    pub applying_window: Duration,
    pub apply_ttl: Duration,
    pub enter_ttl: Duration,
}

impl From<&CoopSection> for CoopTimes {
    fn from(section: &CoopSection) -> Self {
        Self {
            applying_window: Duration::from_millis(section.applying_window_ms),
            apply_ttl: Duration::from_millis(section.apply_ttl_ms),
            enter_ttl: Duration::from_millis(section.enter_ttl_ms),
        }
    }
}

impl Default for CoopTimes {
    fn default() -> Self {
        Self::from(&CoopSection::default())
    }
}

/// On the host's world, at every guest's world enter (its first `SceneInitFinishReq` there).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerJoinedWorld {
    pub host: Uid,
    pub uid: Uid,
}

impl Event for PlayerJoinedWorld {}

/// On the host's world, whenever a guest leaves it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerLeftWorld {
    pub host: Uid,
    pub uid: Uid,
}

impl Event for PlayerLeftWorld {}

/// The co-op handlers; after world-scene and player-core, before the seam.
pub fn plugin() -> Plugin {
    Plugin {
        name: "game-coop",
        api: PLUGIN_API,
        build,
    }
}

fn build(r: &mut Registrar) {
    r.add(open_shen_world_scene::PLUGIN);
    r.add(open_shen_player_core::PLUGIN);
    admit::register(r);
    apply::register(r);
    availability::register(r);
    leave::register(r);
    home::register(r);
    matchjoin::register(r);
    search::register(r);
    world_chat::register(r);
    crate::multi::mp::register(r);
}

/// Onto the player's session at once: the leave that follows detaches it before the next flush.
pub(crate) fn send_now(cx: &WorldCx<'_>, uid: Uid, packet: Packet) {
    let Some(session) = cx.session(uid) else {
        debug!(
            "{} for {uid}, who has no session, dropped",
            packet.kind().name()
        );
        return;
    };
    let mut batch = OutboundBatch::default();
    batch.frames(
        session.key.session,
        &[OutFrame::encode(&packet, ClientSeq::NONE)],
    );
    if let Err(error) = session.tunnel.send(batch) {
        debug!("{} for {uid} not sent: {error}", packet.kind().name());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_round_trips_through_the_tunnel_message() {
        for target in [Target::Player(Uid(20002)), Target::Home(Uid(30003))] {
            assert_eq!(Target::from_proto(&target.to_proto()), Some(target));
        }
        assert_eq!(Target::from_proto(&TransferTarget::default()), None);
    }

    #[test]
    fn the_coop_times_default_to_the_official_windows() {
        let times = CoopTimes::default();
        assert_eq!(times.applying_window, Duration::from_secs(10));
        assert_eq!(times.enter_ttl, Duration::from_secs(60));
    }
}
