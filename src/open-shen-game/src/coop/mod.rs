//! Co-op: applying to and joining another player's world, leaving it, and its dissolve.

mod admit;
mod apply;
pub(crate) mod availability;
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
mod playstation;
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
use open_shen_world_scene::enter::{ArrivalFrom, TransferReason};
use tracing::debug;

pub(crate) use admit::{Admission, admit, arrived, arrived_home, has_pre_entered, rejoin};
pub(crate) use home::{announced_homes, on_conflicting_homes, on_home_save_event, reachable};
pub use leave::Dissolving;
pub(crate) use leave::{MP_BLOCK_USAGE, dissolve, kick_by_play, left, mp_block};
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
    /// One's own big world, leaving a home or kicked, with the own uid and the return's fields.
    Own(Return),
}

/// A return to the own world: its transfer reason, and whether it left the own home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Return {
    pub uid: Uid,
    pub reason: TransferReason,
    pub from: ArrivalFrom,
}

impl Target {
    pub(crate) fn from_proto(target: &TransferTarget) -> Option<Self> {
        match target.target.as_ref()? {
            transfer_target::Target::PlayerUid(uid) if target.enter_reason != 0 => {
                Some(Self::Own(Return::from_proto(Uid(*uid), target)))
            }
            transfer_target::Target::PlayerUid(uid) => Some(Self::Player(Uid(*uid))),
            transfer_target::Target::HomeOwnerUid(owner) => Some(Self::Home(Uid(*owner))),
        }
    }

    pub(crate) fn to_proto(self) -> TransferTarget {
        let (target, back) = match self {
            Self::Player(uid) => (transfer_target::Target::PlayerUid(uid.0), None),
            Self::Home(owner) => (transfer_target::Target::HomeOwnerUid(owner.0), None),
            Self::Own(back) => (transfer_target::Target::PlayerUid(back.uid.0), Some(back)),
        };
        TransferTarget {
            target: Some(target),
            enter_reason: back.map_or(0, |back| back.reason.code()),
            from_own_home: back.is_some_and(|back| back.from == ArrivalFrom::OwnHome),
            ..TransferTarget::default()
        }
    }
}

impl Return {
    /// An unknown reason, from a game on another build, comes back as `TeamBack`.
    fn from_proto(uid: Uid, target: &TransferTarget) -> Self {
        let reason = TransferReason::from_code(target.enter_reason);
        let from = if target.from_own_home {
            ArrivalFrom::OwnHome
        } else {
            ArrivalFrom::Elsewhere
        };

        Self {
            uid,
            reason: reason.unwrap_or(TransferReason::TeamBack),
            from,
        }
    }
}

/// `[game.coop]`, inserted into every world by the preset.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoopTimes {
    pub applying_window: Duration,
    pub apply_ttl: Duration,
    pub enter_ttl: Duration,
    pub refuse_home_apply_run_out: bool,
    pub refuse_quest_banned_apply: bool,
}

impl From<&CoopSection> for CoopTimes {
    fn from(section: &CoopSection) -> Self {
        Self {
            applying_window: Duration::from_millis(section.applying_window_ms),
            apply_ttl: Duration::from_millis(section.apply_ttl_ms),
            enter_ttl: Duration::from_millis(section.enter_ttl_ms),
            refuse_home_apply_run_out: section.refuse_home_apply_run_out,
            refuse_quest_banned_apply: section.refuse_quest_banned_apply,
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

/// The co-op handlers, after world-scene and player-core and before the seam.
pub fn plugin() -> Plugin {
    Plugin { name: "game-coop", api: PLUGIN_API, build }
}

fn build(r: &mut Registrar) {
    r.add(open_shen_world_scene::PLUGIN);
    r.add(open_shen_player_core::PLUGIN);
    admit::register(r);
    apply::register(r);
    availability::register(r);
    r.persist(judge::MP_BLOCK);
    leave::register(r);
    home::register(r);
    matchjoin::register(r);
    playstation::register(r);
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
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::PingReq;

    use super::*;

    #[test]
    fn a_target_round_trips_through_the_tunnel_message() {
        let own = Return {
            uid: Uid(20002),
            reason: TransferReason::TransPoint,
            from: ArrivalFrom::OwnHome,
        };

        let back = Return {
            reason: TransferReason::TeamBack,
            from: ArrivalFrom::Elsewhere,
            ..own
        };

        for target in [
            Target::Player(Uid(20002)),
            Target::Home(Uid(30003)),
            Target::Own(own),
            Target::Own(back),
        ] {
            assert_eq!(Target::from_proto(&target.to_proto()), Some(target));
        }

        assert_eq!(Target::from_proto(&TransferTarget::default()), None);
    }

    #[test]
    fn a_return_rides_on_the_own_player_uid_the_gate_reads() {
        let own = Return {
            uid: Uid(20002),
            reason: TransferReason::TransPoint,
            from: ArrivalFrom::OwnHome,
        };

        let wire = Target::Own(own).to_proto();
        let player = transfer_target::Target::PlayerUid(20002);
        assert_eq!(wire.target, Some(player));
        assert_eq!(wire.enter_reason, TransferReason::TransPoint.code());
        assert!(wire.from_own_home);
    }

    /// Ticks and timers fired over `secs` seconds.
    async fn pace(coop: &testing::Coop, secs: u64) -> (u64, u64) {
        let world = coop.world(testing::HOST);
        let stats = || world.run(|cx| cx.stats().clone());
        let before = stats().await.unwrap();
        coop.pass(secs).await;
        let after = stats().await.unwrap();

        (
            after.ticks - before.ticks,
            after.timers_fired - before.timers_fired,
        )
    }

    #[tokio::test(start_paused = true)]
    async fn a_joined_world_keeps_its_pace_after_a_clock_shift_and_reset() {
        const SHIFT_MS: i64 = 8 * 3_600_000;

        let mut coop = testing::Coop::joined().await;
        let clock = coop.harness.env.clock.clone();
        let (_, timers_before) = pace(&coop, 60).await;
        // The 120 s ping timeout would close both sessions over the 140 s this test passes.
        for session in [7, 9] {
            let ping = PingReq::default().into();
            coop.request(session, ping, MessageKind::PingRsp).await;
        }

        clock.set_offset_ms(SHIFT_MS);
        pace(&coop, 20).await;
        clock.set_offset_ms(0);
        let (ticks, timers) = pace(&coop, 60).await;
        let ping = PingReq::default().into();
        let answered = coop.request(9, ping, MessageKind::PingRsp).await;

        assert!(ticks >= 590, "{ticks} ticks in a minute");
        assert!(
            timers <= 2 * timers_before,
            "{timers} timers, {timers_before} before"
        );
        assert!(matches!(answered, Packet::PingRsp(_)));
        coop.shutdown().await;
    }

    #[test]
    fn the_coop_times_default_to_the_stock_windows() {
        let times = CoopTimes::default();
        assert_eq!(times.applying_window, Duration::from_secs(10));
        assert_eq!(times.enter_ttl, Duration::from_secs(60));
    }
}
