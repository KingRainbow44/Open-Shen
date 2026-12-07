//! The per-player save and ping check, every `check_interval` on a wall timer.

use std::time::Duration;

use open_shen_ecs::persist::needs_save;
use open_shen_ecs::prelude::{
    Clock, Component, Entity, Fired, LastPing, PlayerIndex, PlayerUid, Repeat, SaveNeed, TimerSpec,
    WallClock, World, schedule,
};
use open_shen_player_core::intent::RequestSave;
use open_shen_types::{CloseReason, Uid, UnixMillis};
use tracing::warn;

use super::{LeaveReason, before_save, leave_world, save_blocks, save_now};
use crate::login::ping::ping_timed_out;
use crate::runtime::{WorldCx, defer};

/// Runtime only: when the player was last saved, or entered.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastSave(pub UnixMillis);

/// Repeats until the player entity goes, and the timer then drops itself.
pub(crate) fn start(world: &mut World, player: Entity, every: Duration) {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: every,
        repeat: Repeat::Every(every),
        owner: player,
        callback: fired,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("save timer not scheduled: {error}");
    }
}

fn fired(world: &mut World, fired: Fired) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(fired.owner) else {
        return;
    };
    defer(world, move |cx| check(cx, uid));
}

/// The `RequestSave` executor: a save at once, whatever `save_interval` says.
pub(crate) fn request_save(world: &mut World, intent: RequestSave) {
    defer(world, move |cx| save_now(cx, intent.uid));
}

/// Saves a dirty player or its dirty blocks once `save_interval` has passed, then the ping check.
pub(crate) fn check(cx: &mut WorldCx<'_>, uid: Uid) {
    let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    let config = cx.env().login.config;
    let now = cx.world.resource::<WallClock>().now();
    let last_save = cx.world.get::<LastSave>(player).map(|last| last.0);
    let due = last_save.is_none_or(|at| now.saturating_since(at) >= config.save_interval());
    if due {
        before_save(cx, player);
        match needs_save(cx.world, cx.registry.persist(), player) {
            SaveNeed::Dirty => save_now(cx, uid),
            SaveNeed::Clean => save_blocks(cx, uid),
        }
    }

    let last_ping = cx.world.get::<LastPing>(player).copied();
    if cx.is_attached(uid) && ping_timed_out(last_ping, now, config.ping_timeout()) {
        cx.kick(uid, CloseReason::PingTimeout);
        leave_world(cx, uid, LeaveReason::Disconnect(CloseReason::PingTimeout));
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{Registrar, Registry, SignalQueue};
    use open_shen_transport::proto::{SavePlayerRsp, SaveResult};
    use open_shen_types::Retcode;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::runtime::WorldHandle;
    use crate::runtime::testing::{Harness, LEVEL, Level, login_registry, until};

    const UID: Uid = Uid(10001);

    async fn checked(world: &WorldHandle) {
        world.run(|cx| check(cx, UID)).await.unwrap();
    }

    /// The client talking, which dispatch stamps on any packet.
    async fn pinged(world: &WorldHandle) {
        world
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(UID).unwrap();
                let now = cx.world.resource::<WallClock>().now();
                cx.world.entity_mut(player).insert(LastPing(now));
            })
            .await
            .unwrap();
    }

    async fn saved(harness: &mut Harness) -> bool {
        let next = harness.dbgate.next_save();
        let Ok(request) = tokio::time::timeout(Duration::from_millis(100), next).await else {
            return false;
        };

        let reply = SavePlayerRsp {
            retcode: Retcode::SUCC.0,
            result: SaveResult::WRITTEN,
            stored_data_version: request.message.data_version,
            ..SavePlayerRsp::default()
        };

        request.reply(&reply).await.unwrap();
        until(|| harness.env.saves.pending() == 0).await;

        true
    }

    async fn logged_in() -> (Harness, WorldHandle) {
        logged_in_with(login_registry()).await
    }

    async fn logged_in_with(registry: Registry) -> (Harness, WorldHandle) {
        let config = LoginSaveConfig {
            check_interval_ms: 3_600_000,
            ..LoginSaveConfig::default()
        };

        let mut harness = Harness::new(registry, config).await;
        harness.log_in_new(7, UID.0).await;
        let world = harness.world(UID.0);

        (harness, world)
    }

    #[tokio::test(start_paused = true)]
    async fn a_clean_player_is_not_saved() {
        let (mut harness, world) = logged_in().await;
        tokio::time::sleep(Duration::from_secs(61)).await;
        checked(&world).await;
        assert!(
            saved(&mut harness).await,
            "a new player has never been saved"
        );
        pinged(&world).await;
        tokio::time::sleep(Duration::from_secs(61)).await;
        checked(&world).await;
        assert!(!saved(&mut harness).await);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_dirty_player_waits_for_the_save_interval() {
        let (mut harness, world) = logged_in().await;
        tokio::time::sleep(Duration::from_secs(61)).await;
        checked(&world).await;
        assert!(saved(&mut harness).await);
        world
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(UID).unwrap();
                cx.world.entity_mut(player).insert(Level(9));
            })
            .await
            .unwrap();
        checked(&world).await;
        assert!(!saved(&mut harness).await, "the last save is too recent");
        pinged(&world).await;
        tokio::time::sleep(Duration::from_secs(61)).await;
        checked(&world).await;
        assert!(saved(&mut harness).await);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn request_save_ignores_the_interval() {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.persist(LEVEL);
        registrar.on_intent(request_save);
        let (mut harness, world) = logged_in_with(registrar.finish().unwrap()).await;
        tokio::time::sleep(Duration::from_secs(61)).await;
        checked(&world).await;
        assert!(saved(&mut harness).await);
        world
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(UID).unwrap();
                cx.world.entity_mut(player).insert(Level(9));
                let intent = RequestSave { uid: UID };
                cx.world.resource_mut::<SignalQueue>().intent(intent);
            })
            .await
            .unwrap();
        assert!(
            saved(&mut harness).await,
            "saved before the interval passed"
        );
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_player_silent_past_the_ping_timeout_is_closed_with_ping_timeout() {
        let (mut harness, world) = logged_in().await;
        tokio::time::sleep(Duration::from_secs(121)).await;
        checked(&world).await;
        assert_eq!(harness.gate.closed(7).await, CloseReason::PingTimeout);
        let held = harness.env.login.locator.get(UID).unwrap();
        assert!(
            held.session.is_none(),
            "a ping timeout holds the player like any disconnect"
        );
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_player_without_a_last_ping_is_not_closed() {
        let (mut harness, world) = logged_in().await;
        world
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(UID).unwrap();
                cx.world.entity_mut(player).remove::<LastPing>();
            })
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(600)).await;
        checked(&world).await;
        saved(&mut harness).await;
        assert!(
            harness
                .env
                .login
                .locator
                .get(UID)
                .unwrap()
                .session
                .is_some()
        );
        harness.shutdown().await;
    }
}
